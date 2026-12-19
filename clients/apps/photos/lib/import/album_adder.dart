import 'dart:math';

import 'package:stube_core/upload.dart';

import 'album_guard.dart';
import 'import_planner.dart';
import 'import_queue.dart';
import 'remote_access.dart';
import 'step_failure.dart';

/// Why the server left an asset out of an album add (design D6).
enum AlbumSkip {
  /// Missing, trashed, hidden from the caller, or a clip its still withholds.
  notFound,

  /// Viewable but not in the caller's library.
  forbidden,

  /// Already in the album: that is an add.
  alreadyPresent,
}

/// What `POST /albums/{id}/assets` answered.
sealed class AlbumAddResponse {
  const AlbumAddResponse();
}

/// 200: which assets were added and which skipped, and why.
final class AlbumAdded extends AlbumAddResponse {
  /// The server added [added] and skipped [skipped].
  const AlbumAdded({this.added = const {}, this.skipped = const {}});

  /// The asset ids that joined the album.
  final Set<String> added;

  /// The asset ids it left out, with the reason.
  final Map<String, AlbumSkip> skipped;
}

/// Any other answer or fault: [failure] is the upload SDK's shape, as for the
/// link step.
final class AlbumAddRejected extends AlbumAddResponse {
  /// The request failed with [failure].
  const AlbumAddRejected(this.failure);

  /// What went wrong.
  final UploadFailure failure;
}

/// The album calls the add step makes: the add, and the live list the guard
/// reads before it.
abstract interface class AlbumAdds implements AlbumList {
  /// `POST /api/photos/v1/albums/{albumId}/assets` with [idempotencyKey] in
  /// `Idempotency-Key`. Never throws for an expected answer.
  Future<AlbumAddResponse> add(
    String albumId,
    List<String> assetIds, {
    required String idempotencyKey,
  });
}

/// What one run of the album step did for an item.
enum AlbumResult {
  /// The album holds the item; it is `done`.
  added,

  /// The asset does not exist yet; the step is due again at
  /// [AlbumOutcome.retryAt] (the wait is in the foreground and bounded).
  waiting,

  /// The asset has not appeared within [AlbumAdder.foregroundWait]: the item
  /// stays `waiting_asset` and is tried when the app opens or runs in the
  /// background, until [AlbumAdder.assetGiveUp].
  parked,

  /// The asset never appeared: the item stays a library file, `done`, "not added
  /// to the album".
  gaveUp,

  /// The step needs the person (a refused or hidden item, no access): `held`.
  held,

  /// The step waits for a time or a sign-in ([AlbumOutcome.reason]).
  retryLater,

  /// The batch may not run now.
  blocked,

  /// The item changed since the step began; nothing was written.
  stale,

  /// The item is not in the album step.
  notDue,
}

/// One engine run: the live album list is read once per batch for all of its
/// adds, not for each (design D7: before the first add of every run).
final class AlbumRun {
  final Map<String, AlbumVerdict> _verdicts = {};
}

/// The result of [AlbumAdder.step].
final class AlbumOutcome {
  /// An outcome of [result].
  const AlbumOutcome(this.result, {this.reason, this.retryAt});

  /// What happened.
  final AlbumResult result;

  /// The named cause, when waiting, held or ended.
  final String? reason;

  /// When a waiting step is due again; null for a wait with no time.
  final DateTime? retryAt;
}

/// Adds the library asset of a linked item to the batch's album, once the asset
/// exists (design D6).
///
/// The asset is found by hash with the lookup route; until it exists the item
/// stays `waiting_asset` and the step backs off 1, 2, 4, 8, 16, 32 s. After
/// [foregroundWait] it is parked, and tried again whenever the engine runs the
/// step (app open, background run) until [assetGiveUp], when the item stays a
/// library file. The add goes out under the item's `add_key`, one asset per
/// call, so a lost answer is replayed by the server and adds once.
final class AlbumAdder {
  /// An album step over [queue], [library] and [albums].
  AlbumAdder({
    required this.queue,
    required this.library,
    required this.albums,
    DateTime Function()? now,
    double Function()? jitter,
  }) : _now = now ?? DateTime.now,
       _jitter = jitter ?? Random().nextDouble;

  /// The queue.
  final ImportQueue queue;

  /// The asset lookup.
  final LibraryLookup library;

  /// The album routes.
  final AlbumAdds albums;

  final DateTime Function() _now;
  final double Function() _jitter;
  late final AlbumGuard _guardOf = AlbumGuard(albums);

  /// How long the app keeps polling for the asset before it parks the item.
  static const foregroundWait = Duration(minutes: 5);

  /// How long a parked item is retried before it stays a library file.
  static const assetGiveUp = Duration(hours: 24);

  /// The wait after the [attempts]th look that found no asset: 1 s, doubling,
  /// at most 32 s.
  static Duration assetBackoff(int attempts) =>
      Duration(seconds: min(32, 1 << min(attempts, 5)));

  /// Runs the album step of [itemId]. Without a [run] the live album list is
  /// read for this call alone, so every retry re-checks the album.
  Future<AlbumOutcome> step(String itemId, {AlbumRun? run}) async {
    final item = await queue.item(itemId);
    if (item == null ||
        !const ['waiting_asset', 'adding_to_album'].contains(item.state)) {
      return const AlbumOutcome(AlbumResult.notDue);
    }
    final identity = AlbumIdentity.of(item, await queue.batch(item.batchId));
    var claim = await _claim(itemId, identity);
    if (claim.kind != SendClaimKind.go) return _refused(claim);
    var row = claim.item!;
    if (row.state == 'waiting_asset') {
      final found = await _lookup(row, identity, claim.waitingSince!);
      if (found is AlbumOutcome) return found;
      final applied = await queue.recordAsset(
        itemId,
        identity: identity,
        assetId: found as String,
      );
      if (applied != PlanWrite.applied) return _lost(applied);
      claim = await _claim(itemId, identity);
      if (claim.kind != SendClaimKind.go) return _refused(claim);
      row = claim.item!;
    }
    final held = await _guard(row, identity, run);
    if (held != null) return held;
    return _add(row, identity);
  }

  // The album as the live list shows it: the add goes only when it is as the
  // person confirmed. Otherwise the item is held, the file and asset stay.
  Future<AlbumOutcome?> _guard(
    ImportItemRow row,
    AlbumIdentity identity,
    AlbumRun? run,
  ) async {
    final owner = await queue.batch(row.batchId);
    if (owner == null) return const AlbumOutcome(AlbumResult.stale);
    final verdict = run?._verdicts[owner.id] ?? await _guardOf.check(owner);
    run?._verdicts[owner.id] = verdict;
    switch (verdict) {
      case AlbumVerdict.ok:
        return null;
      case AlbumVerdict.unavailable:
        return _retry(row, identity, verdict.reason!);
      default:
        return _hold(row, identity, verdict.reason!);
    }
  }

  Future<AlbumClaim> _claim(String itemId, AlbumIdentity identity) =>
      queue.claimAlbumStep(itemId, identity: identity, now: _now());

  AlbumOutcome _refused(AlbumClaim claim) => switch (claim.kind) {
    SendClaimKind.stale => const AlbumOutcome(AlbumResult.stale),
    SendClaimKind.blocked => AlbumOutcome(
      AlbumResult.blocked,
      reason: claim.reason,
    ),
    SendClaimKind.waiting => AlbumOutcome(
      AlbumResult.retryLater,
      reason: claim.reason,
      retryAt: claim.retryAt,
    ),
    _ => const AlbumOutcome(AlbumResult.notDue),
  };

  AlbumOutcome _lost(PlanWrite write) => write == PlanWrite.stale
      ? const AlbumOutcome(AlbumResult.stale)
      : const AlbumOutcome(AlbumResult.notDue);

  // The asset id, or the outcome of a look that found none.
  Future<Object> _lookup(
    ImportItemRow row,
    AlbumIdentity identity,
    DateTime since,
  ) async {
    final hash = row.blake3;
    if (hash == null) return _hold(row, identity, 'asset_unknown');
    final Map<String, String> found;
    try {
      found = await library.lookup([hash]);
    } on RemoteAccessDenied {
      return _hold(row, identity, 'access');
    } on RemoteFailure {
      return _retry(row, identity, 'unavailable');
    }
    final asset = found[hash];
    if (asset != null) return asset;
    final waited = _now().difference(since);
    if (waited >= assetGiveUp) {
      return _finish(
        queue.endAlbumStep(
          row.id,
          identity: identity,
          state: 'done',
          reason: 'not_added_to_album',
        ),
        AlbumResult.gaveUp,
        'not_added_to_album',
      );
    }
    if (waited >= foregroundWait) {
      return _finish(
        queue.parkAlbumStep(
          row.id,
          identity: identity,
          reason: 'asset_parked',
          retryAt: null,
        ),
        AlbumResult.parked,
        'asset_parked',
      );
    }
    final at = _now().add(assetBackoff(row.attempts));
    return _finish(
      queue.parkAlbumStep(
        row.id,
        identity: identity,
        reason: 'waiting_asset',
        retryAt: at,
      ),
      AlbumResult.waiting,
      'waiting_asset',
      retryAt: at,
    );
  }

  Future<AlbumOutcome> _add(ImportItemRow row, AlbumIdentity identity) async {
    final response = await albums.add(identity.albumId!, [
      row.assetId!,
    ], idempotencyKey: identity.addKey);
    switch (response) {
      case AlbumAdded(:final added, :final skipped):
        final skip = skipped[row.assetId];
        if (skip == null && added.contains(row.assetId) ||
            skip == AlbumSkip.alreadyPresent) {
          return _finish(
            queue.recordAlbumAdded(row.id, identity: identity),
            AlbumResult.added,
            null,
          );
        }
        return _hold(row, identity, switch (skip) {
          AlbumSkip.notFound => 'asset_hidden',
          AlbumSkip.forbidden => 'asset_not_in_library',
          _ => 'unconfirmed',
        });
      case AlbumAddRejected(:final failure):
        return _rejected(row, identity, failure);
    }
  }

  Future<AlbumOutcome> _rejected(
    ImportItemRow row,
    AlbumIdentity identity,
    UploadFailure failure,
  ) {
    if (failure is UploadServerFailure) {
      switch (failure.status) {
        case 403 || 404:
          return _hold(row, identity, 'album_refused');
        case 409:
          return _hold(row, identity, 'album_full');
        case 422:
          // The key was reused for another body: never rotated blindly.
          return _hold(row, identity, 'unconfirmed');
      }
    }
    final action = actionFor(failure, attempts: row.attempts, jitter: _jitter);
    switch (action) {
      case StepRetry(:final reason, :final after):
        return _retry(row, identity, reason, after: after);
      case StepWaitForSignIn():
        return _finish(
          queue.parkAlbumStep(
            row.id,
            identity: identity,
            reason: ImportQueue.signInWait,
            retryAt: null,
          ),
          AlbumResult.retryLater,
          ImportQueue.signInWait,
        );
      case StepHold(:final reason):
        return _hold(row, identity, reason);
      case StepSkip(:final reason):
        return _hold(row, identity, reason);
    }
  }

  Future<AlbumOutcome> _retry(
    ImportItemRow row,
    AlbumIdentity identity,
    String reason, {
    Duration? after,
  }) {
    final wait = after ?? backoff(row.attempts, jitter: _jitter);
    final at = _now().add(wait);
    return _finish(
      queue.parkAlbumStep(
        row.id,
        identity: identity,
        reason: reason,
        retryAt: at,
      ),
      AlbumResult.retryLater,
      reason,
      retryAt: at,
    );
  }

  Future<AlbumOutcome> _hold(
    ImportItemRow row,
    AlbumIdentity identity,
    String reason,
  ) => _finish(
    queue.endAlbumStep(
      row.id,
      identity: identity,
      state: 'held',
      reason: reason,
    ),
    AlbumResult.held,
    reason,
  );

  Future<AlbumOutcome> _finish(
    Future<PlanWrite> write,
    AlbumResult result,
    String? reason, {
    DateTime? retryAt,
  }) async {
    final applied = await write;
    if (applied != PlanWrite.applied) return _lost(applied);
    return AlbumOutcome(result, reason: reason, retryAt: retryAt);
  }
}

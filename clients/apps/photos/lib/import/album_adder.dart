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

/// The add's deadline had passed when the request was about to leave: nothing was sent.
/// The step ends as it does for any add found past its deadline.
final class AlbumAddPastDeadline extends AlbumAddResponse {
  /// Nothing was sent.
  const AlbumAddPastDeadline();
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
  ///
  /// [pastDeadline] belongs to this call alone: the last thing before the request
  /// leaves, with no await after it, it is asked, and past it nothing is sent and the
  /// answer is [AlbumAddPastDeadline]. It never gates a request that was sent, nor its
  /// answer. Absent, the add has no deadline of its own.
  Future<AlbumAddResponse> add(
    String albumId,
    List<String> assetIds, {
    required String idempotencyKey,
    bool Function()? pastDeadline,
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
  /// stays `waiting_asset` and is tried again only when the engine wakes it
  /// (the app opens, a background run), until [AlbumAdder.assetGiveUp]. A run
  /// that parks returns; a foreground loop does not look again.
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

/// One engine run: the live album list is read once for the first adds of a
/// batch that show the same consent (design D7: before the first add of every
/// run). A verdict is kept for exactly the consent it was made for: another
/// server, account, album, role or acknowledgement reads the list again, and so
/// does every retry of an item. It is never what lets an add go: that is the
/// claim right before the request.
final class AlbumRun {
  final Map<AlbumConsent, AlbumVerdict> _verdicts = {};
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
/// [foregroundWait] it is parked, and tried again only when the engine wakes
/// it (`step(wake: true)`: app open, background run) until [assetGiveUp], when
/// the item stays a library file. The deadline is enforced before every
/// request and on every delayed return, failures included: nothing is looked up
/// or added past it. The add goes out under the item's `add_key`, one asset per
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

  /// The reason of an album hold that is not a known refusal: the answer was
  /// not understood, or the add could not be confirmed. Never a file create.
  static const albumUnconfirmed = 'album_unconfirmed';

  /// The wait after the [attempts]th look that found no asset: 1 s, doubling,
  /// at most 32 s.
  static Duration assetBackoff(int attempts) =>
      Duration(seconds: min(32, 1 << min(attempts, 5)));

  /// Runs the album step of [itemId]. Without a [run] the live album list is
  /// read for this call alone, so every retry re-checks the album. An item
  /// parked for its asset is looked for again only with [wake], the engine's
  /// own run; without it the step returns `parked` and asks nothing.
  ///
  /// [epoch] and [isCurrent] bind the step to its caller's generation, for this
  /// call alone: every claim and result is written only while the account is
  /// still on [epoch] (an older run's write is refused with
  /// [ImportStaleGeneration]), and [isCurrent] is asked right before each
  /// request (the lookup, the list, the add): once it says no, nothing more is
  /// sent and the step ends `stale`. Absent, the step is bound to the handle's
  /// own epoch only.
  Future<AlbumOutcome> step(
    String itemId, {
    AlbumRun? run,
    bool wake = false,
    int? epoch,
    bool Function()? isCurrent,
  }) async {
    final item = await queue.item(itemId);
    if (item == null ||
        !const ['waiting_asset', 'adding_to_album'].contains(item.state)) {
      return const AlbumOutcome(AlbumResult.notDue);
    }
    final identity = AlbumIdentity.of(
      item,
      await queue.batch(item.batchId),
    ).bound(epoch: epoch, isCurrent: isCurrent);
    if (!_current(identity)) return const AlbumOutcome(AlbumResult.stale);
    var claim = await _claim(itemId, identity, wake: wake);
    if (claim.kind != SendClaimKind.go) return _refused(claim);
    var row = claim.item!;
    // Whether the item was tried or parked before this call: the asset's arrival clears its
    // attempts and reason, but the list is read again for it all the same.
    final retried = row.attempts > 0 || row.reason != null;
    // Past the deadline nothing is asked and nothing is added.
    if (_expired(row)) return _end(row, identity);
    if (row.state == 'waiting_asset') {
      final found = await _lookup(row, identity, claim.waitingSince!);
      if (found is AlbumOutcome) return found;
      final applied = await queue.recordAsset(
        itemId,
        identity: identity,
        at: AlbumSnapshot.of(row),
        assetId: found as String,
      );
      if (applied != PlanWrite.applied) return _lost(applied);
      claim = await _claim(itemId, identity, wake: wake);
      if (claim.kind != SendClaimKind.go) return _refused(claim);
      row = claim.item!;
    }
    final guarded = await _guard(row, identity, run, retried: retried);
    if (guarded.outcome != null) return guarded.outcome!;
    // The list was read some time ago: the album, the consent, the item, its
    // keys, its asset, its waits and the holds are decided again, in one
    // transaction, by the claim that sends.
    final send = await queue.claimAlbumAdd(
      itemId,
      identity: identity,
      consent: guarded.consent,
      at: AlbumSnapshot.of(row),
      assetId: row.assetId!,
      now: _now(),
    );
    if (send.kind != SendClaimKind.go) return _refused(send);
    // Nothing awaits between this check and the request of [_add].
    if (!_current(identity)) return const AlbumOutcome(AlbumResult.stale);
    return _add(send.item!, identity);
  }

  // The album as the live list shows it: the add goes only when it is as the
  // person confirmed. Otherwise the item is held, the file and asset stay.
  Future<({AlbumOutcome? outcome, AlbumConsent consent})> _guard(
    ImportItemRow row,
    AlbumIdentity identity,
    AlbumRun? run, {
    required bool retried,
  }) async {
    final owner = await queue.batch(row.batchId);
    if (owner == null) {
      return (
        outcome: const AlbumOutcome(AlbumResult.stale),
        consent: AlbumConsent(
          server: '',
          account: '',
          batchId: row.batchId,
          householdId: '',
          albumId: null,
          albumRole: null,
          ack: null,
        ),
      );
    }
    final consent = AlbumConsent.of(owner);
    // A retry of an item reads the list again: rights may have changed while it waited, after a
    // refusal for pace (which is no failed attempt) or for its asset included. Only first adds of
    // a run share one verdict.
    final kept = retried ? null : run?._verdicts[consent];
    if (kept == null && !_current(identity)) {
      return (outcome: const AlbumOutcome(AlbumResult.stale), consent: consent);
    }
    final verdict = kept ?? await _guardOf.check(owner, now: _now());
    // A list that could not be read is asked again, never kept.
    if (verdict != AlbumVerdict.unavailable) run?._verdicts[consent] = verdict;
    switch (verdict) {
      case AlbumVerdict.ok:
        return (outcome: null, consent: consent);
      case AlbumVerdict.unavailable:
        return (
          outcome: await _retry(row, identity, verdict.reason!),
          consent: consent,
        );
      default:
        return (
          outcome: await _hold(row, identity, verdict.reason!),
          consent: consent,
        );
    }
  }

  // Whether the caller's run is still the live one (always, for a step with no
  // binding of its own).
  bool _current(AlbumIdentity identity) => identity.isCurrent?.call() ?? true;

  Future<AlbumClaim> _claim(
    String itemId,
    AlbumIdentity identity, {
    bool wake = false,
  }) =>
      queue.claimAlbumStep(itemId, identity: identity, now: _now(), wake: wake);

  AlbumOutcome _refused(AlbumClaim claim) => switch (claim.kind) {
    SendClaimKind.stale => const AlbumOutcome(AlbumResult.stale),
    SendClaimKind.blocked => AlbumOutcome(
      AlbumResult.blocked,
      reason: claim.reason,
    ),
    SendClaimKind.waiting when claim.reason == ImportQueue.assetParked =>
      const AlbumOutcome(AlbumResult.parked, reason: ImportQueue.assetParked),
    SendClaimKind.waiting => AlbumOutcome(
      AlbumResult.retryLater,
      reason: claim.reason,
      retryAt: claim.retryAt,
    ),
    _ => const AlbumOutcome(AlbumResult.notDue),
  };

  // Whether the wait for the asset, which began when the step was first
  // claimed, has run out: from then on the item stays a library file.
  bool _expired(ImportItemRow row) {
    final since = row.assetWaitSince;
    if (since == null) return false;
    final began = DateTime.fromMillisecondsSinceEpoch(since, isUtc: true);
    return _now().difference(began) >= assetGiveUp;
  }

  Future<AlbumOutcome> _end(ImportItemRow row, AlbumIdentity identity) =>
      _finish(
        queue.endAlbumStep(
          row.id,
          identity: identity,
          at: AlbumSnapshot.of(row),
          state: 'done',
          reason: 'not_added_to_album',
        ),
        AlbumResult.gaveUp,
        'not_added_to_album',
      );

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
    if (!_current(identity)) return const AlbumOutcome(AlbumResult.stale);
    try {
      found = await library.lookup([hash]);
    } on RemoteAccessDenied {
      return _hold(row, identity, 'access');
    } on RemoteFailure catch (failure) {
      return failure.kind == RemoteFailureKind.rateLimited
          ? _retry(
              row,
              identity,
              ImportQueue.rateLimited,
              after: failure.retryAfter ?? const Duration(seconds: 1),
            )
          : _retry(row, identity, 'unavailable');
    }
    // The answer comes after the time the request took: an asset that shows up
    // past the deadline is not added.
    if (_expired(row)) return _end(row, identity);
    final asset = found[hash];
    if (asset != null) return asset;
    final waited = _now().difference(since);
    if (waited >= foregroundWait) {
      return _finish(
        queue.parkAlbumStep(
          row.id,
          identity: identity,
          at: AlbumSnapshot.of(row),
          reason: ImportQueue.assetParked,
          retryAt: null,
        ),
        AlbumResult.parked,
        ImportQueue.assetParked,
      );
    }
    final at = _now().add(assetBackoff(row.attempts));
    return _finish(
      queue.parkAlbumStep(
        row.id,
        identity: identity,
        at: AlbumSnapshot.of(row),
        reason: 'waiting_asset',
        retryAt: at,
      ),
      AlbumResult.waiting,
      'waiting_asset',
      retryAt: at,
    );
  }

  // The check here is the first of two: the awaits between it and the transport (the
  // guard reads the body and takes a turn) can outlast the wait, so the deadline also
  // travels with the request and is asked again as the last thing before it leaves. A
  // request sent in time is another matter: its answer, late or not, is recorded, since
  // the server may have added the asset.
  Future<AlbumOutcome> _add(ImportItemRow row, AlbumIdentity identity) async {
    if (_expired(row)) return _end(row, identity);
    final response = await albums.add(
      identity.albumId!,
      [row.assetId!],
      idempotencyKey: identity.addKey,
      pastDeadline: () => _expired(row),
    );
    switch (response) {
      case AlbumAddPastDeadline():
        return _end(row, identity);
      case AlbumAdded(:final added, :final skipped):
        final skip = skipped[row.assetId];
        if (skip == null && added.contains(row.assetId) ||
            skip == AlbumSkip.alreadyPresent) {
          return _finish(
            queue.recordAlbumAdded(
              row.id,
              identity: identity,
              at: AlbumSnapshot.of(row),
            ),
            AlbumResult.added,
            null,
          );
        }
        return _hold(row, identity, switch (skip) {
          AlbumSkip.notFound => 'asset_hidden',
          AlbumSkip.forbidden => 'asset_not_in_library',
          _ => albumUnconfirmed,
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
          final type = failure.problemType;
          // The album is at its limit: the person's decision.
          if (type.endsWith('photos:album-limit')) {
            return _hold(row, identity, 'album_full');
          }
          // The same key is still being served: wait, and ask again with the
          // same key (the server replays it once it finished).
          if (type.endsWith(':conflict')) {
            return _retry(row, identity, 'in_flight');
          }
          // Any other conflict is not known to mean a full album.
          return _hold(row, identity, albumUnconfirmed);
        case 422:
          // The key was reused for another body: never rotated blindly, and
          // never sent through the file step's retry.
          return _hold(row, identity, albumUnconfirmed);
      }
    }
    final action = actionFor(failure, attempts: row.attempts, jitter: _jitter);
    switch (action) {
      case StepRetry(:final reason, :final after):
        return _retry(row, identity, reason, after: after);
      case StepWaitForSignIn():
        if (_expired(row)) return _end(row, identity);
        return _finish(
          queue.parkAlbumStep(
            row.id,
            identity: identity,
            at: AlbumSnapshot.of(row),
            reason: ImportQueue.signInWait,
            retryAt: null,
          ),
          AlbumResult.retryLater,
          ImportQueue.signInWait,
        );
      case StepHold(:final reason):
        return _hold(row, identity, _albumReason(reason));
      case StepSkip(:final reason):
        return _hold(row, identity, _albumReason(reason));
    }
  }

  Future<AlbumOutcome> _retry(
    ImportItemRow row,
    AlbumIdentity identity,
    String reason, {
    Duration? after,
  }) {
    // A delayed return, a failure included, is never past the deadline.
    if (_expired(row)) return _end(row, identity);
    final wait = after ?? backoff(row.attempts, jitter: _jitter);
    final at = _now().add(wait);
    return _finish(
      queue.parkAlbumStep(
        row.id,
        identity: identity,
        at: AlbumSnapshot.of(row),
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
      at: AlbumSnapshot.of(row),
      state: 'held',
      reason: reason,
    ),
    AlbumResult.held,
    reason,
  );

  // The file step's reason for a create it could not confirm names a file
  // that may not exist; an album hold has its own, which only the album's own
  // retry reads.
  static String _albumReason(String reason) =>
      reason == 'unconfirmed' ? albumUnconfirmed : reason;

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

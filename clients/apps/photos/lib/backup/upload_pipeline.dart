import 'dart:async';
import 'dart:io';

import 'package:stube_core/upload.dart';

import 'backup_ledger.dart';
import 'backup_problem.dart';
import 'ledger_upload_state_store.dart';
import 'staged_copies.dart';

/// What a backup asks of the Files side to turn uploaded content into a file (mobile-apps D6,
/// step 5; the Files adapter is 13.3).
abstract interface class BackupLinker {
  /// Creates, or finds, the Files entry for [request]. Must be safe to call again for the same
  /// request: a lost answer is asked twice.
  Future<LinkResult> link(LinkRequest request);
}

/// One file to create from content the server holds.
final class LinkRequest {
  /// A request to link [key]'s content under [name].
  const LinkRequest({
    required this.key,
    required this.name,
    required this.blake3,
    required this.size,
    required this.modifiedAt,
    this.claimExpiresAt,
  });

  /// The ledger row.
  final AssetKey key;

  /// The file name to create (the resource's own, or the dated edited name).
  final String name;

  /// The content's BLAKE3, 64 lowercase hex digits.
  final String blake3;

  /// The content's size in bytes.
  final int size;

  /// When the library item was last modified.
  final DateTime modifiedAt;

  /// When the account's claim on the content lapses, when this run learned it.
  final DateTime? claimExpiresAt;
}

/// What the Files side answered.
sealed class LinkResult {
  const LinkResult();
}

/// The file exists: [fileId] under [fileName] (which may differ from the one asked for).
final class Linked extends LinkResult {
  /// A finished link.
  const Linked({required this.fileId, required this.fileName});

  /// The Files entry's global id.
  final String fileId;

  /// Its name.
  final String fileName;
}

/// Not now (a lost connection, a busy server); nothing is wrong with the item.
final class LinkLater extends LinkResult {
  /// Try again, after [wait] when the server said how long.
  const LinkLater({this.wait, this.unreachable = false});

  /// Whether the server gave no answer at all.
  final bool unreachable;

  /// How long, when known.
  final Duration? wait;
}

/// The server has no room (`507`): [scope] says which storage is full. Nothing is wrong
/// with the item; the run looks again after [recheckAfter].
final class LinkStorageFull extends LinkResult {
  /// A full store of [scope].
  const LinkStorageFull(this.scope, {this.recheckAfter = storageRecheckAfter});

  /// Which quota level is exhausted.
  final StorageScope scope;

  /// When to look again.
  final Duration recheckAfter;
}

/// The backup cannot go on until the person acts (the device folder was deleted, access was
/// withdrawn). [reason] is a fixed code.
final class LinkPaused extends LinkResult {
  /// A pause for [reason].
  const LinkPaused(this.reason);

  /// A problem code such as `folder-deleted` or `access-denied`.
  final String reason;
}

/// The server no longer holds the content the file was to be made from (the account's claim
/// on it lapsed), with the folder still there. The content has to be sent again from the
/// staged copy; the pipeline counts it as an attempt and gives up after the third.
final class LinkClaimLost extends LinkResult {
  /// A lapsed claim.
  const LinkClaimLost();
}

/// How one item's turn through the pipeline ended. Nothing here is thrown: the caller decides
/// what to do next.
sealed class ItemOutcome {
  const ItemOutcome();
}

/// The file exists and the row is `done`; the staged copy is removed.
final class ItemBackedUp extends ItemOutcome {
  /// Done as [fileId].
  const ItemBackedUp(this.fileId);

  /// The Files entry's global id.
  final String fileId;
}

/// Nothing is wrong with the item: try it again after [wait]. The row, the copy and the stored
/// upload are kept; nothing counts against the item.
final class ItemWaiting extends ItemOutcome {
  /// Wait [wait]; [askedByServer] is true when it is the server's own `Retry-After`, which is
  /// never shortened, and false for the backoff.
  const ItemWaiting(
    this.wait, {
    this.askedByServer = false,
    this.unreachable = false,
  });

  /// Whether the server gave no answer at all.
  final bool unreachable;

  /// How long.
  final Duration wait;

  /// Whether the server asked for exactly this.
  final bool askedByServer;
}

/// The next append of the upload is with the system's background session now. Nothing is
/// written: the row stays `uploading` with its copy and stored upload, nothing waits and nothing
/// counts against the item. It is not backed up until a later turn sees the server complete the
/// upload and links it.
final class ItemHandedOver extends ItemOutcome {
  /// A chunk that went to the system; [full] says the system takes no more for now, so the run
  /// stages and starts nothing further, and [stop] is a fixed code that ends the run's work.
  const ItemHandedOver({this.full = false, this.stop});

  /// Whether the system holds as much as it takes.
  final bool full;

  /// Why the run ends now, if it does.
  final String? stop;
}

/// The server's storage is full (a 507): the whole backup pauses and looks again after
/// [recheckAfter]. The row and its copy are kept.
final class ItemStorageFull extends ItemOutcome {
  /// The [scope] that is exhausted.
  const ItemStorageFull(this.scope, this.recheckAfter);

  /// Which quota.
  final StorageScope scope;

  /// When to look again without being asked.
  final Duration recheckAfter;
}

/// The server will never take this item (a 413): the row is `skipped` and its copy removed.
final class ItemSkipped extends ItemOutcome {
  /// Skipped; [limit] is the server's size limit in bytes when it said.
  const ItemSkipped({this.limit});

  /// The largest upload the server takes, if known.
  final int? limit;
}

/// The account is signed out: nothing more is sent until the person signs in. The row, its
/// copy and the stored upload are kept.
final class ItemSignInRequired extends ItemOutcome {
  /// A sign-in is needed.
  const ItemSignInRequired();
}

/// The server refused the account for good (a 403). The row, its copy and the stored upload
/// are kept.
final class ItemAccessDenied extends ItemOutcome {
  /// Access was refused.
  const ItemAccessDenied();
}

/// The backup cannot go on until something changes, for [reason], a fixed code: an answer
/// outside the protocol (`upload-refused`), a staging directory or copy that is not what the
/// uploader put there (`staging-unsafe`), or a pause the Files side asked for such as
/// `folder-deleted`. The row, its copy and the stored upload are kept.
final class ItemPaused extends ItemOutcome {
  /// A pause with [reason].
  const ItemPaused(this.reason);

  /// Why.
  final String reason;
}

/// The item counted one failed attempt and is back to `pending` for a new read (or `failed`
/// after the third); its copy is removed.
final class ItemFailed extends ItemOutcome {
  /// Failed with [problem]; [row] is the ledger row afterwards.
  const ItemFailed(this.problem, this.row);

  /// The problem code kept on the row.
  final String problem;

  /// The row as it stands.
  final AssetRow row;
}

/// The caller cancelled; nothing further was sent or written, and the row, the copy and the
/// stored upload are kept (a link already made is still recorded).
final class ItemCancelled extends ItemOutcome {
  /// A cancelled turn.
  const ItemCancelled();
}

/// The staged copy is gone or not the size the row hashed, so the row is `pending` again and
/// the next scan-and-stage pass reads it anew. No attempt is counted.
final class ItemRestage extends ItemOutcome {
  /// A row released for staging.
  const ItemRestage();
}

/// The row changed under the turn (the library item was edited and scanned, or the row was
/// released and staged again), so this turn's result belongs to nobody. Nothing was written to
/// the replacement and its copy was not touched.
final class ItemStale extends ItemOutcome {
  /// A turn whose row was replaced.
  const ItemStale();
}

/// The key is not one the pipeline takes: [reason] is the row's status, `unknown` for no row,
/// or `wrong-device` for a key of another device (refused before anything is read).
final class ItemNotReady extends ItemOutcome {
  /// A row that is not ready, for [reason].
  const ItemNotReady(this.reason);

  /// What was wrong.
  final String reason;
}

/// What a batched presence check came to (see [UploadPipeline.checkPresence]).
sealed class PresenceOutcome {
  const PresenceOutcome();
}

/// The server answered for every hash asked.
final class PresenceKnown extends PresenceOutcome {
  /// The server's [answer].
  const PresenceKnown(this.answer);

  /// Which hashes the account holds and which it does not.
  final PresenceChecked answer;
}

/// The check ended in an outcome that holds for every item it was asked for: a signed-out
/// account, a refusal, the server's own `Retry-After` or a cancel (as [ItemSignInRequired],
/// [ItemAccessDenied], [ItemWaiting] with `askedByServer` and [ItemCancelled]).
final class PresenceBlocked extends PresenceOutcome {
  /// Blocked by [outcome].
  const PresenceBlocked(this.outcome);

  /// What ended the check.
  final ItemOutcome outcome;
}

/// The check got no answer and nothing that holds for every item (the connection, a server
/// error, an answer that did not fit): each item asks for itself, as without a batch.
final class PresenceUnknown extends PresenceOutcome {
  /// Nothing known.
  const PresenceUnknown({this.unreachable = false});

  /// Whether the server gave no answer at all.
  final bool unreachable;
}

/// Builds the SDK uploader over [store], the pipeline's generation-bound state store.
typedef UploaderFor = ResumableUploader Function(UploadStateStore store);

/// The uploader's turn on one item: from a staged copy the receiver holds to a `done` row
/// (mobile-apps D6, steps 3 to 6).
///
/// [upload] takes the row `uploading` (what `stageBackup` leaves), finds its copy and its upload
/// name through [StagedCopies] (both survive a restart; the ledger keeps neither), and lets the
/// [ResumableUploader] check, create, append and resume, its state kept in the ledger by a
/// `LedgerUploadStateStore`. The row goes `linking` once the server holds the content (also
/// when it already did and nothing was sent), the [BackupLinker] makes the file, `markDone`
/// records it and only then the copy is removed. A row found `linking` goes straight to the
/// link: the bytes are not needed again, the copy and name are still there.
///
/// Every ledger write that ends a step carries the row's generation, so a turn that outlived an
/// edit (the item scanned again, the row released and staged anew) is refused with
/// [ItemStale] and never moves, finishes or takes the copy of the replacement.
///
/// Cancellation is looked at before anything is read, between the upload and the link, and
/// before a digest retry; the uploader stops its own request. A link that was already made is
/// recorded whatever the cancel says.
///
/// Waiting is returned, never done here: the run decides when to ask again, and how many items
/// go at once. Failures are told apart by the answer: the server's `Retry-After`, a full store
/// and a 413 through [classifyUploadFailure], a signed-out account, a refusal and the rest as
/// their own outcomes.
final class UploadPipeline {
  /// A pipeline for [deviceId]'s rows in [ledger]. [uploaderFor] builds the SDK uploader over
  /// the store it is given, which is bound to the scan of the row the turn works on, so a
  /// late save or clear of a replaced row cannot touch its replacement; [copies] must be that
  /// device's.
  UploadPipeline({
    required this.ledger,
    required this.deviceId,
    required this.uploaderFor,
    required this.linker,
    required this.copies,
    this.backoff = const BackupBackoff(),
    double Function()? jitter,
    this.pinnedFolder,
  }) : _jitter = jitter ?? (() => 0.5) {
    if (copies.deviceId != deviceId) {
      throw ArgumentError('the copies belong to another device');
    }
  }

  /// The device's ledger.
  final BackupLedger ledger;

  /// The device whose rows these are.
  final String deviceId;

  /// Builds the resumable uploader of the SDK over a state store.
  final UploaderFor uploaderFor;

  /// The Files side.
  final BackupLinker linker;

  /// Where the staged copies are.
  final StagedCopies copies;

  /// For a continued run: the folder a link may be recorded for. A file made for it is recorded
  /// `done` only while the device still has it as its folder (checked in the same transaction);
  /// otherwise the row stays `linking` and the turn is [ItemPaused] `folder-changed`.
  final String? pinnedFolder;

  /// The retry schedule.
  final BackupBackoff backoff;
  final double Function() _jitter;

  /// Takes the item [key] as far as it will go. [attempt] counts the retries of this item's
  /// requests so far, for the backoff. A key of another device is refused first, before the
  /// ledger, the disk or the network is touched.
  ///
  /// With [ifGeneration] the turn is only for that generation of the row: a row that was
  /// replaced since (an edit scanned, a restage) is [ItemStale] before anything else is
  /// looked at, so a caller that queued an item long ago never works on, or sends early, what
  /// replaced it.
  ///
  /// A [presence] answer from [checkPresence] that covers the row's content replaces the
  /// uploader's own check for it; one for other content (the row was replaced) is ignored.
  ///
  /// [onProgress] hears the offsets the server confirmed of this item's content, as the uploader
  /// reports them.
  ///
  /// Completing [cancel] stops the request in flight and returns [ItemCancelled].
  Future<ItemOutcome> upload(
    AssetKey key, {
    int attempt = 0,
    Future<void>? cancel,
    AssetGeneration? ifGeneration,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  }) async {
    if (key.deviceId != deviceId) return const ItemNotReady('wrong-device');
    final signal = _Cancel(cancel);
    // A cancel that is already complete is seen only after a turn of the event loop.
    if (cancel != null) await Future<void>.delayed(Duration.zero);
    if (signal.cancelled) return const ItemCancelled();

    final row = await ledger.asset(key);
    if (row == null) return const ItemNotReady('unknown');
    final generation = row.generation;
    if (ifGeneration != null && generation != ifGeneration) {
      return const ItemStale();
    }
    if (row.status != 'uploading' && row.status != 'linking') {
      return ItemNotReady(row.status);
    }
    if (generation == null) return ItemNotReady(row.status);

    final StagedCopy? copy;
    try {
      copy = await copies.find(row);
    } on StagedCopiesUnsafe {
      return const ItemPaused('staging-unsafe');
    }
    if (copy == null) return _lostCopy(key, generation);
    if (row.status == 'linking') {
      return _link(key, row, copy, generation, attempt, signal, null);
    }

    final uploader = uploaderFor(
      LedgerUploadStateStore(ledger, deviceId, generation: generation),
    );
    var mismatches = 0;
    while (true) {
      // The ledger and the disk were asked first: a cancel that came meanwhile stops here,
      // before any request, and again before each retry.
      if (signal.cancelled) return const ItemCancelled();
      final result = await uploader.upload(
        itemKey: ItemKeyCodec.encode(key.localId, key.resource),
        blake3: generation.blake3,
        size: generation.size,
        source: copy.resource.asUploadSource(),
        cancel: cancel,
        presence: presence,
        onProgress: onProgress,
      );
      switch (result) {
        case UploadCompleted(:final completion):
          return _link(
            key,
            row,
            copy,
            generation,
            attempt,
            signal,
            completion.claimExpiresAt,
          );
        case UploadAlreadyPresent(:final claimExpiresAt):
          return _link(
            key,
            row,
            copy,
            generation,
            attempt,
            signal,
            claimExpiresAt,
          );
        case UploadFailure():
          if (result.kind != UploadFailureKind.cancelled &&
              await _replaced(key, generation)) {
            return const ItemStale();
          }
          if (result.kind == UploadFailureKind.digestMismatch &&
              ++mismatches < 2 &&
              !signal.cancelled) {
            continue;
          }
          return _failed(key, generation, result, attempt, signal);
      }
    }
  }

  /// Asks the server in one request which of [hashes] (distinct, at most
  /// [maxPresenceHashes]) the account holds, for items that are about to go.
  ///
  /// Only what holds for every item is returned as such: a signed-out account, a refusal, the
  /// server's own `Retry-After` and a cancel. Anything else (the connection, a server error, an
  /// answer that did not fit) is [PresenceUnknown], so the items ask for themselves and each
  /// gets its own failure. The check keeps nothing in the ledger.
  Future<PresenceOutcome> checkPresence(
    Iterable<String> hashes, {
    int attempt = 0,
    Future<void>? cancel,
  }) async {
    final signal = _Cancel(cancel);
    if (cancel != null) await Future<void>.delayed(Duration.zero);
    if (signal.cancelled) return const PresenceBlocked(ItemCancelled());
    final result = await uploaderFor(const _NoUploadState())
        .checkPresence(hashes, cancel: cancel);
    switch (result) {
      case PresenceChecked():
        return PresenceKnown(result);
      case PresenceFailed(:final failure):
        if (failure.kind == UploadFailureKind.cancelled || signal.cancelled) {
          return const PresenceBlocked(ItemCancelled());
        }
        switch (failure.kind) {
          case UploadFailureKind.signInRequired:
            return const PresenceBlocked(ItemSignInRequired());
          case UploadFailureKind.forbidden:
            return const PresenceBlocked(ItemAccessDenied());
          default:
            break;
        }
        final problem = classifyUploadFailure(
          failure,
          attempt: attempt,
          backoff: backoff,
          jitter: _jitter,
        );
        if (problem is WaitFor && problem.askedByServer) {
          return PresenceBlocked(
            ItemWaiting(problem.wait, askedByServer: true),
          );
        }
        return PresenceUnknown(unreachable: _unanswered(failure));
    }
  }

  static bool _unanswered(UploadFailure failure) => switch (failure) {
    UploadServerFailure() => isServerAway(
      status: failure.status,
      problemType: failure.problemType,
      retryAfter: failure.retryAfter,
    ),
    _ =>
      failure.kind == UploadFailureKind.network ||
          failure.kind == UploadFailureKind.timedOut ||
          failure.kind == UploadFailureKind.sessionUnavailable,
  };

  /// Whether the row is no longer the generation this turn works on.
  Future<bool> _replaced(AssetKey key, AssetGeneration generation) async =>
      (await ledger.asset(key))?.generation != generation;

  /// The claim lapsed: the row goes back to `uploading` with its copy, to send the content
  /// again, or is given up after the attempts. Only a copy that is gone sends the row to be
  /// staged again, and that is the next turn's `copies.find`.
  Future<ItemOutcome> _claimLost(
    AssetKey key,
    AssetGeneration generation,
    int attempt,
  ) async {
    final String status;
    try {
      status = await ledger.returnToUpload(
        key,
        problem: 'claim-lost',
        ifGeneration: generation,
      );
    } on LedgerRowReplaced {
      return const ItemStale();
    }
    if (status == 'failed') {
      await _dropCopy(key, generation);
      return ItemFailed('claim-lost', (await ledger.asset(key))!);
    }
    return ItemWaiting(backoff.delay(attempt, jitter: _jitter));
  }

  /// Removes the copy of a row whose outcome is already in the ledger. A copy that cannot be
  /// removed is not an outcome: what was committed is reported as it is, and the copy is
  /// left for a later cleanup.
  Future<void> _dropCopy(AssetKey key, AssetGeneration generation) async {
    try {
      await copies.discard(key, generation.blake3);
    } on FileSystemException {
      // Committed already; the leftover copy is no outcome.
    } on StagedCopiesUnsafe {
      // Same.
    }
  }

  // The date of the file in Files, and of the photo in Stube where the content names none. An
  // iPhone gives many shared items no modification date (0 here), or the day they were shared.
  static DateTime _fileTime(AssetRow row, AssetGeneration generation) {
    final modified = generation.modifiedAt;
    return DateTime.fromMillisecondsSinceEpoch(
      row.sharedAlbumIds != null || modified == 0
          ? row.takenAt ?? modified
          : modified,
      isUtc: true,
    );
  }

  Future<ItemOutcome> _lostCopy(
    AssetKey key,
    AssetGeneration generation,
  ) async {
    try {
      await ledger.releaseHash(key, ifGeneration: generation);
    } on LedgerRowReplaced {
      return const ItemStale();
    }
    return const ItemRestage();
  }

  Future<ItemOutcome> _link(
    AssetKey key,
    AssetRow row,
    StagedCopy copy,
    AssetGeneration generation,
    int attempt,
    _Cancel signal,
    DateTime? claimExpiresAt,
  ) async {
    // The bytes are on the server, but nothing is linked yet: a cancel stops here.
    if (signal.cancelled) return const ItemCancelled();
    try {
      if (row.status == 'uploading') {
        await ledger.markLinking(key, ifGeneration: generation);
      } else {
        // A row found linking was not written to just now, so look again before linking.
        final now = await ledger.asset(key);
        if (now?.status != 'linking' || now?.generation != generation) {
          return const ItemStale();
        }
      }
    } on LedgerRowReplaced {
      return const ItemStale();
    }
    // The ledger was written or read just now: a cancel that came meanwhile makes no link.
    // The row stays `linking`, so the next turn goes straight to the link.
    if (signal.cancelled) return const ItemCancelled();
    final result = await linker.link(
      LinkRequest(
        key: key,
        name: copy.uploadName,
        blake3: generation.blake3,
        size: generation.size,
        modifiedAt: _fileTime(row, generation),
        claimExpiresAt: claimExpiresAt,
      ),
    );
    switch (result) {
      case Linked(:final fileId, :final fileName):
        try {
          await ledger.markDone(
            key,
            fileId: fileId,
            fileName: fileName,
            ifGeneration: generation,
            ifFolder: pinnedFolder,
          );
        } on LedgerRowReplaced {
          return const ItemStale();
        } on LedgerFolderChanged {
          return const ItemPaused('folder-changed');
        }
        await _dropCopy(key, generation);
        return ItemBackedUp(fileId);
      case LinkLater(:final wait, :final unreachable):
        if (await _replaced(key, generation)) return const ItemStale();
        return ItemWaiting(
          wait ?? backoff.delay(attempt, jitter: _jitter),
          askedByServer: wait != null,
          unreachable: unreachable,
        );
      case LinkStorageFull(:final scope, :final recheckAfter):
        if (await _replaced(key, generation)) return const ItemStale();
        return ItemStorageFull(scope, recheckAfter);
      case LinkPaused(:final reason):
        if (await _replaced(key, generation)) return const ItemStale();
        return ItemPaused(reason);
      case LinkClaimLost():
        return _claimLost(key, generation, attempt);
    }
  }

  Future<ItemOutcome> _failed(
    AssetKey key,
    AssetGeneration generation,
    UploadFailure failure,
    int attempt,
    _Cancel signal,
  ) async {
    if (failure.kind == UploadFailureKind.cancelled || signal.cancelled) {
      return const ItemCancelled();
    }
    if (failure.kind == UploadFailureKind.handedOver) {
      return failure is UploadFailed
          ? ItemHandedOver(full: failure.handoffFull, stop: failure.handoffStop)
          : const ItemHandedOver();
    }
    // The client has refreshed the token: the one resend goes now, not after a backoff.
    if (failure.kind == UploadFailureKind.authRetry) {
      return const ItemWaiting(Duration.zero);
    }
    try {
      switch (classifyUploadFailure(
        failure,
        attempt: attempt,
        backoff: backoff,
        jitter: _jitter,
      )) {
        case PauseForStorage(:final scope, :final recheckAfter):
          return ItemStorageFull(scope, recheckAfter);
        case SkipTooLarge(:final limit):
          await ledger.markSkipped(
            key,
            problem: 'payload-too-large',
            ifGeneration: generation,
          );
          await _dropCopy(key, generation);
          return ItemSkipped(limit: limit);
        case WaitFor(:final wait, :final askedByServer):
          return ItemWaiting(
            wait,
            askedByServer: askedByServer,
            unreachable: _unanswered(failure),
          );
        case null:
          break;
      }
      switch (failure.kind) {
        case UploadFailureKind.digestMismatch:
          return await _countedFailure(key, generation, 'digest-mismatch');
        case UploadFailureKind.sourceChanged:
          return await _countedFailure(key, generation, 'source-changed');
        case UploadFailureKind.sourceUnreadable:
          return await _countedFailure(key, generation, 'read-failed');
        case UploadFailureKind.stalled:
          return await _countedFailure(key, generation, 'upload-stalled');
        case UploadFailureKind.signInRequired:
          return const ItemSignInRequired();
        case UploadFailureKind.forbidden:
          return const ItemAccessDenied();
        default:
          return failure.retryable
              ? ItemWaiting(
                  backoff.delay(attempt, jitter: _jitter),
                  unreachable: _unanswered(failure),
                )
              : const ItemPaused('upload-refused');
      }
    } on LedgerRowReplaced {
      return const ItemStale();
    }
  }

  Future<ItemOutcome> _countedFailure(
    AssetKey key,
    AssetGeneration generation,
    String problem,
  ) async {
    await ledger.recordFailure(key, problem: problem, ifGeneration: generation);
    await _dropCopy(key, generation);
    return ItemFailed(problem, (await ledger.asset(key))!);
  }
}

/// Whether the caller cancelled, with one listener on its future for the whole turn.
final class _Cancel {
  _Cancel(Future<void>? cancel) {
    cancel?.then(
      (_) => cancelled = true,
      onError: (Object _) => cancelled = true,
    );
  }

  var cancelled = false;
}

/// The state store of a call that keeps no upload: a presence check.
final class _NoUploadState implements UploadStateStore {
  const _NoUploadState();

  @override
  Future<UploadState?> load(String itemKey) async => null;

  @override
  Future<void> save(String itemKey, UploadState state) async {}

  @override
  Future<void> clear(String itemKey) async {}
}

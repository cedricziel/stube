import 'dart:async';
import 'dart:io';

import 'backup_ledger.dart';
import 'library_scan.dart';
import 'library_source.dart';
import 'media_store_content.dart';
import 'resource_staging.dart';
import 'upload_plan.dart';

/// A resource copied into a temp file and hashed, ready for the upload step (mobile-apps D6,
/// steps 2 and 3). The ledger row is `hashing` with this hash and size; nothing has been
/// uploaded or linked.
final class StagedBackupItem {
  /// A staged resource of [key] to be created on the server as [uploadName].
  const StagedBackupItem({
    required this.key,
    required this.uploadName,
    required this.staged,
  });

  /// The ledger row.
  final AssetKey key;

  /// The Files name to create: the resource's own name, or the dated edited name when the
  /// content changed after it was backed up.
  final String uploadName;

  /// The copy and its BLAKE3. The receiver owns it and calls `StagedResource.discard`.
  final StagedResource staged;
}

/// What a pass counted.
final class StageCounts {
  /// A tally of one pass.
  const StageCounts({
    this.staged = 0,
    this.alreadyBackedUp = 0,
    this.skippedStale = 0,
    this.waitingForOriginal = 0,
    this.failed = 0,
  });

  /// Resources copied, hashed and handed over for upload.
  final int staged;

  /// Resources whose fresh hash equals the content their Files link already holds: the link
  /// is kept, the copy removed and nothing is sent.
  final int alreadyBackedUp;

  /// Resources whose volume changed version, or went away, while the pass ran: left as they
  /// were for the next scan to find again.
  final int skippedStale;

  /// Images the platform would only give with their location removed: left for when the
  /// location permission is granted. Not a failure.
  final int waitingForOriginal;

  /// Resources whose read failed; each counts one attempt in the ledger.
  final int failed;

  /// This tally with the named counts replaced.
  StageCounts copy({
    int? staged,
    int? alreadyBackedUp,
    int? skippedStale,
    int? waitingForOriginal,
    int? failed,
  }) => StageCounts(
    staged: staged ?? this.staged,
    alreadyBackedUp: alreadyBackedUp ?? this.alreadyBackedUp,
    skippedStale: skippedStale ?? this.skippedStale,
    waitingForOriginal: waitingForOriginal ?? this.waitingForOriginal,
    failed: failed ?? this.failed,
  );
}

/// How a pass ended.
sealed class StagePassOutcome {
  const StagePassOutcome();
}

/// The library is not readable: nothing was enumerated, written or opened.
final class StageNoAccess extends StagePassOutcome {
  /// Access was [access].
  const StageNoAccess(this.access);

  /// Denied, restricted or not determined.
  final LibraryAccess access;
}

/// Every resource that needed it was handled (or left waiting, see [StageCounts]).
final class StageFinished extends StagePassOutcome {
  /// A complete pass.
  const StageFinished(this.counts);

  /// What happened.
  final StageCounts counts;
}

/// Why a pass stopped before the end.
enum StageStopReason {
  /// Free space fell below the reserve: the item waits, the next pass resumes.
  waitingForSpace,

  /// The caller cancelled.
  cancelled,

  /// The source cannot read content (mobile-apps 12.2 is not wired for it).
  cannotOpen,
}

/// A pass that stopped early; what it had done stays done.
final class StageStopped extends StagePassOutcome {
  /// A pass stopped for [reason] after [counts].
  const StageStopped(this.reason, this.counts);

  /// Why.
  final StageStopReason reason;

  /// What had happened by then.
  final StageCounts counts;
}

/// Scans [source] into [ledger], then copies each resource that is still `pending` (or was
/// interrupted while `hashing`) into a temp file in [directory] while hashing it, newest
/// first, and records its hash and size (mobile-apps D6, steps 1 and 2).
///
/// Only originals are read: a resource that cannot be read unredacted waits. Partial access
/// shows only what the person selected, and rows of items no longer shown are left alone. A
/// resource with a Files link whose fresh hash equals the linked content keeps its link and
/// is removed ([StageCounts.alreadyBackedUp]); any other staged resource stays `hashing` with
/// its hash and is passed to [onStaged], which owns the copy. The pass marks nothing
/// uploading, linking or done, sends nothing and starts no queue; rows `hashing` with a hash
/// belong to whoever received them and are not touched again.
///
/// Free space is checked by [freeBytes] before and while each copy ([stageResource]); when it
/// falls short the pass stops with [StageStopReason.waitingForSpace]. Completing [cancel]
/// stops the copy under way and the pass; the interrupted resource is picked up next time. A
/// read failure counts one ledger attempt for that resource and the pass goes on. A throwing
/// [onStaged] removes the copy and rethrows. Source failures become [LibraryScanFailed];
/// ledger refusals pass through. Nothing here prompts for access.
Future<StagePassOutcome> stageBackup({
  required LibrarySource source,
  required BackupLedger ledger,
  required String deviceId,
  required Directory directory,
  required Future<int> Function() freeBytes,
  required Future<void> Function(StagedBackupItem item) onStaged,
  Future<void>? cancel,
}) async {
  final scan = await scanLibrary(source, ledger, deviceId);
  if (scan is ScanNoAccess) return StageNoAccess(scan.access);

  var cancelled = false;
  if (cancel != null) {
    unawaited(cancel.then((_) => cancelled = true, onError: (_) {}));
  }
  var counts = const StageCounts();
  StagePassOutcome stopped(StageStopReason reason) =>
      StageStopped(reason, counts);

  try {
    await for (final asset in source.assets()) {
      for (final resource in resourcesOf(asset)) {
        if (cancelled) return stopped(StageStopReason.cancelled);
        final key = AssetKey(
          deviceId: deviceId,
          localId: asset.localId,
          resource: resource.resource,
        );
        final row = await ledger.asset(key);
        if (row == null) continue;
        final interrupted = row.status == 'hashing' && row.blake3 == null;
        if (row.status != 'pending' && !interrupted) continue;
        if (row.status == 'pending') await ledger.markHashing(key);

        final StageResult result;
        try {
          result = await stageResource(
            open: () => source.open(asset.localId, resource.resource),
            directory: directory,
            freeBytes: freeBytes,
            cancel: cancel,
          );
        } on LibraryOpenUnsupported {
          return stopped(StageStopReason.cannotOpen);
        } on LibraryIdentityNotCurrent {
          counts = counts.copy(skippedStale: counts.skippedStale + 1);
          continue;
        } on LibraryOriginalUnavailable {
          counts = counts.copy(
            waitingForOriginal: counts.waitingForOriginal + 1,
          );
          continue;
        } on LedgerException {
          rethrow;
        } on Object {
          // A read that fails is this resource's, not the pass's: one attempt, then on.
          await ledger.recordFailure(key, problem: 'read-failed');
          counts = counts.copy(failed: counts.failed + 1);
          continue;
        }

        switch (result) {
          case NotEnoughSpace():
            return stopped(StageStopReason.waitingForSpace);
          case StageCancelled():
            return stopped(StageStopReason.cancelled);
          case Staged(resource: final staged):
            try {
              await ledger.recordHash(
                key,
                blake3: staged.blake3,
                size: staged.size,
              );
              final fresh = (await ledger.asset(key))!;
              switch (uploadPlanFor(fresh, resource)) {
                case AlreadyBackedUp():
                  await ledger.keepLinkedFile(key);
                  await staged.discard();
                  counts = counts.copy(
                    alreadyBackedUp: counts.alreadyBackedUp + 1,
                  );
                case UploadAs(:final name):
                  try {
                    await onStaged(
                      StagedBackupItem(
                        key: key,
                        uploadName: name,
                        staged: staged,
                      ),
                    );
                  } on Object catch (cause, stack) {
                    throw _HandoverFailed(cause, stack);
                  }
                  counts = counts.copy(staged: counts.staged + 1);
                case NotDecidable():
                  // recordHash just ran, so this cannot be reached; never keep a copy
                  // nobody can plan.
                  await staged.discard();
              }
            } on Object {
              await staged.discard();
              rethrow;
            }
        }
      }
    }
    return StageFinished(counts);
  } on _HandoverFailed catch (failure) {
    Error.throwWithStackTrace(failure.cause, failure.stack);
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(
      LibraryScanFailed(
        cause is LibraryPlatformFailed
            ? cause.causeType
            : cause.runtimeType.toString(),
      ),
      stack,
    );
  }
}

/// A failure of the receiver of a staged copy, carried out of the loop untouched.
final class _HandoverFailed implements Exception {
  const _HandoverFailed(this.cause, this.stack);

  final Object cause;
  final StackTrace stack;
}

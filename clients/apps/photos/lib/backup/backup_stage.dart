import 'dart:async';
import 'dart:io';

import 'backup_ledger.dart';
import 'content_time.dart';
import 'continue_reconciliation.dart' show ContinueRefusal, ContinueRefused;
import 'continued_folder.dart';
import 'library_scan.dart';
import 'library_source.dart';
import 'media_store_content.dart';
import 'resource_staging.dart';
import 'staging_space.dart' show StagingSpaceFailure;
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
    this.adopted = 0,
    this.skippedStale = 0,
    this.waitingForOriginal = 0,
    this.waitingForLocation = 0,
    this.waitingForShared = 0,
    this.failed = 0,
  });

  /// Resources copied, hashed and handed over for upload.
  final int staged;

  /// Resources whose fresh hash equals the content their Files link already holds: the link
  /// is kept, the copy removed and nothing is sent.
  final int alreadyBackedUp;

  /// Resources whose content the continued folder holds: linked to its file and `done`, the
  /// copy removed, nothing sent.
  final int adopted;

  /// Resources whose volume changed version, or went away, while the pass ran: left as they
  /// were for the next scan to find again.
  final int skippedStale;

  /// Images the platform would only give with their location removed: left for when the
  /// location permission is granted. Not a failure.
  final int waitingForOriginal;

  /// How many of [waitingForOriginal] wait only for the location permission.
  final int waitingForLocation;

  /// How many of [waitingForOriginal] are shared-album items that could not be read from iCloud.
  final int waitingForShared;

  /// Resources whose read failed; each counts one attempt in the ledger.
  final int failed;

  /// This tally with the named counts replaced.
  StageCounts copy({
    int? staged,
    int? alreadyBackedUp,
    int? adopted,
    int? skippedStale,
    int? waitingForOriginal,
    int? waitingForLocation,
    int? waitingForShared,
    int? failed,
  }) => StageCounts(
    staged: staged ?? this.staged,
    alreadyBackedUp: alreadyBackedUp ?? this.alreadyBackedUp,
    adopted: adopted ?? this.adopted,
    skippedStale: skippedStale ?? this.skippedStale,
    waitingForOriginal: waitingForOriginal ?? this.waitingForOriginal,
    waitingForLocation: waitingForLocation ?? this.waitingForLocation,
    waitingForShared: waitingForShared ?? this.waitingForShared,
    failed: failed ?? this.failed,
  );
}

// How long an edit that did not arrive is left alone.
const _editRetry = Duration(days: 1);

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
/// is removed ([StageCounts.alreadyBackedUp]). Any other staged resource is passed to
/// [onStaged].
///
/// **Handover.** [onStaged] owns the copy and must return only once it holds it durably (its
/// own record of the file, which the ledger does not keep) and idempotently by
/// [StagedBackupItem.key]: a later pass hands the same key over again when this one could not
/// finish the job. After it returns, the row becomes `uploading` (hash and size kept, no
/// upload state): that is the durable mark that the uploader owns the resource, and a pass
/// never touches such a row again. Until then the row is `hashing` with its hash, and nobody
/// owns the copy: when [onStaged] throws, the copy is removed, the row is released
/// ([BackupLedger.releaseHash], no attempt counted) and the error is rethrown. If the run died
/// instead, or the ledger refused the last step, the next pass finds the row `hashing` with a
/// hash, releases it the same way and stages it again, because passes of one device never
/// overlap. Nothing is marked linking or done, sent or scheduled. Rows `uploading` or later
/// belong to the uploader; it recovers them.
///
/// [onUploading] is told the key of each resource once its row is `uploading`, the moment the
/// uploader can take it. It must not throw: an error from it ends the pass like any failure of the
/// source.
///
/// [onCounted] is told, once the library was listed and before anything is read, which resources
/// this pass will take a turn on. [onPassed] is told of each one the pass is done with and did not
/// hand over (read in vain, already backed up, adopted, left waiting), with the tally so far.
/// [onFailed] comes before it for one whose last attempt that was. None may throw.
///
/// **Continuing a folder.** With [continued] (mobile-apps 17.2) the device's folder must be
/// [ContinuedFolder.folderId] ([ContinueRefused] before anything is read otherwise), and a
/// resource whose fresh hash the folder holds is not handed over: its row becomes `done`,
/// linked to the folder's file with that hash and size as the evidence, in one guarded ledger
/// write ([BackupLedger.adoptHashedFile]), and its copy is removed ([StageCounts.adopted]). Every
/// resource is still read and hashed once, matched or not. A resource that has a Files link of
/// its own is never asked about (an edit keeps its link and goes the ordinary way), and one whose
/// row changed meanwhile (scanned again, released, rehashed) is left to the writer that holds it
/// ([StageCounts.skippedStale]) with nothing sent. A device that no longer has the folder ends the
/// pass with [ContinueRefused]: the copy is removed, the row released and nothing is sent. A
/// write that fails is thrown with the copy removed and the row `hashing`, which the next pass
/// releases and stages again.
///
/// Free space is checked by [freeBytes] before and while each copy ([stageResource]); when it
/// falls short the pass stops with [StageStopReason.waitingForSpace]. Completing [cancel]
/// is seen before the scan starts, between assets while it reads the library, and between and
/// during copies: the copy under way is removed, the pass stops and the interrupted resource
/// is picked up next time. [cancel] gets one listener per pass, never one per resource; a
/// failing [cancel] counts as a cancellation. A read failure counts one ledger attempt for
/// that resource and the pass goes on. Source failures become [LibraryScanFailed]; ledger
/// refusals pass through. Nothing here prompts for access.
///
/// A read that says nothing for [readTimeout], or a video's for [videoReadTimeout], is given up
/// and waits as an original that was not handed out. What was not sent and is no longer listed
/// is forgotten at the end of a whole pass with full access, where [covers] says that the
/// listing would have had it. A continued backup forgets nothing: it finishes only when every
/// item is settled.
///
/// A shared item whose bytes another shared item taken at another time has is only taken when
/// the time in the content is nearer to its own (mobile-apps A43). Otherwise it waits. When it is
/// the backed-up one that is wrong, that one is read again by the next pass; [onReadAgain] is
/// told before.
Future<StagePassOutcome> stageBackup({
  required LibrarySource source,
  required BackupLedger ledger,
  required String deviceId,
  required Directory directory,
  required Future<int> Function() freeBytes,
  required Future<void> Function(StagedBackupItem item) onStaged,
  Future<void> Function(AssetKey key)? onUploading,
  void Function(List<AssetKey> due)? onCounted,
  void Function(AssetKey key, StageCounts counts)? onPassed,
  void Function(AssetKey key)? onFailed,
  Future<void>? cancel,
  ContinuedFolder? continued,
  Future<Set<String>?> Function()? sharedStillThere,
  bool retrySharedNow = false,
  DateTime Function() clock = DateTime.now,
  Duration readTimeout = const Duration(minutes: 2),
  Duration videoReadTimeout = const Duration(minutes: 15),
  bool Function(AssetRow row)? covers,
  Future<void> Function(Set<String> localIds)? onReadAgain,
}) async {
  final signal = _CancelSignal(cancel);
  var counts = const StageCounts();
  StagePassOutcome stopped(StageStopReason reason) =>
      StageStopped(reason, counts);

  // A cancel that is already complete is seen only after a turn of the event loop.
  if (cancel != null) await Future<void>.delayed(Duration.zero);
  if (signal.cancelled) return stopped(StageStopReason.cancelled);
  if (continued != null) {
    await _requireContinuedFolder(ledger, deviceId, continued.folderId);
  }
  final scan = await scanLibrary(
    source,
    ledger,
    deviceId,
    cancelled: () => signal.cancelled,
  );
  if (scan is ScanNoAccess) return StageNoAccess(scan.access);
  if (scan is ScanCancelled) return stopped(StageStopReason.cancelled);
  if (sharedStillThere != null && await ledger.hasSharedWaiting(deviceId)) {
    final there = await sharedStillThere();
    if (there != null) {
      await ledger.dropSharedWaiting(deviceId, keep: there.contains);
    }
  }

  if (scan is ScanCompleted) onCounted?.call(scan.summary.due);

  // The resource whose turn it is, until it is handed over or passed.
  AssetKey? turn;
  void passed() {
    final key = turn;
    turn = null;
    if (key != null) onPassed?.call(key, counts);
  }

  StageCounts waitingShared(StageCounts counts) => counts.copy(
    waitingForOriginal: counts.waitingForOriginal + 1,
    waitingForShared: counts.waitingForShared + 1,
  );
  Future<void> hold(AssetKey key, {bool mixedUp = false}) async {
    await ledger.holdShared(key, now: clock(), mixedUp: mixedUp);
    counts = waitingShared(counts);
  }

  Future<void> waitForOriginal(
    AssetKey key,
    LibraryOriginalUnavailable waiting,
  ) async {
    final reason = waiting.reason;
    await ledger.noteWaiting(key, waiting.problem);
    counts = counts.copy(
      waitingForOriginal: counts.waitingForOriginal + 1,
      waitingForLocation:
          counts.waitingForLocation + (reason == OriginalWait.location ? 1 : 0),
    );
  }

  final listed = <({String localId, String resource})>{};

  try {
    await for (final asset in source.listing()) {
      // Named once, and only for a resource that needs work: on an iPhone a name is two reads of
      // the asset's resources, and a library that is up to date needs none.
      Future<LibraryAsset?>? named;
      for (final kind in asset.resources) {
        passed();
        listed.add((localId: asset.localId, resource: kind));
        if (signal.cancelled) return stopped(StageStopReason.cancelled);
        final key = AssetKey(
          deviceId: deviceId,
          localId: asset.localId,
          resource: kind,
        );
        final row = await ledger.asset(key);
        if (row == null) continue;
        // Backed up without its edit: the edit is tried again, and until it can be read the
        // row stays as it is.
        final missingEdit = row.status == 'done' && (row.originalOnly ?? false);
        if (!missingEdit &&
            row.status != 'pending' &&
            row.status != 'hashing') {
          continue;
        }
        if (!missingEdit) turn = key;
        final notBefore = row.retryNotBefore;
        // An edit that did not arrive is downloaded at most once a day, and when asked.
        if (missingEdit &&
            !retrySharedNow &&
            notBefore != null &&
            notBefore > clock().millisecondsSinceEpoch) {
          continue;
        }
        if (asset.shared &&
            !retrySharedNow &&
            BackupLedger.isSharedWait(row.lastProblem) &&
            notBefore != null &&
            notBefore > clock().millisecondsSinceEpoch) {
          counts = waitingShared(counts);
          continue;
        }

        named ??= asset.shared
            // A shared item that cannot be named waits; it does not end the pass.
            ? source
                  .namedAsset(asset)
                  .then<LibraryAsset?>(
                    (value) => value,
                    onError: (Object _) => null,
                  )
            : source.namedAsset(asset);
        final resource = _resourceOf(await named, kind);
        if (resource == null) {
          if (missingEdit) continue;
          if (asset.shared) {
            await hold(key);
            continue;
          }
          // The platform lists it and says nothing more about it. Named as waiting: skipped
          // without a word it would wait forever while every run ends well.
          if (row.status == 'pending') await ledger.markHashing(key);
          await waitForOriginal(key, const LibraryOriginalUnavailable());
          continue;
        }
        if (row.status == 'hashing' && row.blake3 != null) {
          // Hashed, but nobody took the copy: the pass that made it is over.
          await ledger.releaseHash(key);
          await ledger.markHashing(key);
        } else if (row.status == 'pending') {
          await ledger.markHashing(key);
        }

        Future<StageResult> read(String name) => stageResource(
          open: () {
            final bytes = source.open(asset.localId, name);
            // A download reports as it goes, but that is not proven for every item,
            // and without it a video is one long silence.
            return _givingUp(
              bytes,
              kind == 'video' || kind == 'paired_video'
                  ? videoReadTimeout
                  : readTimeout,
            );
          },
          directory: directory,
          freeBytes: freeBytes,
          cancel: signal.forResource(),
        );

        var originalOnly = false;
        StageResult result;
        try {
          if (missingEdit) {
            try {
              result = await read(resource.resource);
            } on LedgerException {
              rethrow;
            } on StagingSpaceFailure {
              return stopped(StageStopReason.waitingForSpace);
            } on LibraryOriginalUnavailable catch (waiting) {
              // Only what was fetched is put off: not what was never asked of iCloud.
              if (!waiting.noRender &&
                  waiting.reason != OriginalWait.notAllowed &&
                  waiting.reason != OriginalWait.offline) {
                await ledger.deferEdit(key, clock().add(_editRetry));
              }
              continue;
            } on Object {
              continue;
            }
          } else if (BackupLedger.isOriginalChosen(row.lastProblem)) {
            originalOnly = true;
            result = await read('$uneditedResource${resource.resource}');
          } else {
            try {
              result = await read(resource.resource);
            } on LibraryOriginalUnavailable catch (waiting) {
              // Only where there is no edited version at all. A shared item and a Live
              // Photo's video have no untouched resource to ask for.
              if (!waiting.noRender ||
                  asset.shared ||
                  (kind != 'photo' && kind != 'video')) {
                rethrow;
              }
              originalOnly = true;
              result = await read('$uneditedResource${resource.resource}');
            }
          }
        } on LibraryOpenUnsupported {
          return stopped(StageStopReason.cannotOpen);
        } on LibraryIdentityNotCurrent {
          if (asset.shared) {
            await hold(key);
            continue;
          }
          counts = counts.copy(skippedStale: counts.skippedStale + 1);
          continue;
        } on LibraryOriginalUnavailable catch (waiting) {
          // One the network rule holds back was not tried, so it gets no longer wait.
          if (asset.shared && waiting.reason != OriginalWait.notAllowed) {
            await hold(key);
            continue;
          }
          await waitForOriginal(key, waiting);
          continue;
        } on LedgerException {
          rethrow;
        } on StagingSpaceFailure {
          // Free space that cannot be read is neither "plenty" nor a failed item: the pass
          // waits, like for too little room, and the row is picked up next time.
          return stopped(StageStopReason.waitingForSpace);
        } on Object {
          if (asset.shared) {
            await hold(key);
            continue;
          }
          // A read that fails is this resource's, not the pass's: one attempt, then on.
          await ledger.recordFailure(key, problem: 'read-failed');
          if ((await ledger.asset(key))?.status == 'failed') {
            onFailed?.call(key);
          }
          counts = counts.copy(failed: counts.failed + 1);
          continue;
        }

        switch (result) {
          case NotEnoughSpace():
            return stopped(StageStopReason.waitingForSpace);
          case StageCancelled():
            return stopped(StageStopReason.cancelled);
          case Staged(resource: final staged):
            if (asset.shared) {
              final verdict = await _whose(ledger, key, row, staged);
              if (!verdict.own) {
                await staged.discard();
                if (row.fileBlake3 == staged.blake3) {
                  await ledger.dropWrongLink(key);
                }
                await hold(key, mixedUp: true);
                continue;
              }
              if (verdict.wrong.isNotEmpty) {
                await onReadAgain?.call(verdict.wrong);
                await ledger.readSharedAgain(deviceId, verdict.wrong);
              }
              final linked = row.fileBlake3;
              if (linked != null &&
                  linked != staged.blake3 &&
                  (await ledger.sharedWithSameBytes(key, linked)).isNotEmpty) {
                await ledger.dropWrongLink(key);
              }
            }
            final AssetRow fresh;
            final UploadPlan plan;
            // An original that is not what is linked would go up as a newer edit.
            if (originalOnly &&
                row.fileId != null &&
                staged.blake3 != row.fileBlake3) {
              await staged.discard();
              await waitForOriginal(
                key,
                const LibraryOriginalUnavailable(OriginalWait.edit),
              );
              continue;
            }
            if (missingEdit) {
              if (staged.blake3 == row.fileBlake3) {
                await staged.discard();
                await ledger.editIncluded(key);
                continue;
              }
              await ledger.reopenForEdit(key);
              turn = key;
            }
            try {
              await ledger.recordHash(
                key,
                blake3: staged.blake3,
                size: staged.size,
                originalOnly: originalOnly,
              );
              fresh = (await ledger.asset(key))!;
              plan = uploadPlanFor(fresh, resource);
            } on Object {
              await staged.discard();
              rethrow;
            }
            switch (plan) {
              case AlreadyBackedUp():
                try {
                  await ledger.keepLinkedFile(key);
                } finally {
                  await staged.discard();
                }
                counts = counts.copy(
                  alreadyBackedUp: counts.alreadyBackedUp + 1,
                );
              case UploadAs(:final name):
                if (asset.shared &&
                    await ledger.adoptSharedSentBefore(
                      key,
                      ifGeneration: fresh.generation!,
                      name: name,
                    )) {
                  await staged.discard();
                  counts = counts.copy(adopted: counts.adopted + 1);
                  break;
                }
                if (continued != null && fresh.fileId == null) {
                  final known = await _askFolder(
                    ledger,
                    continued,
                    key,
                    fresh,
                    staged,
                    name,
                    cancelled: () => signal.cancelled,
                    onSkipped: () => counts = counts.copy(
                      skippedStale: counts.skippedStale + 1,
                    ),
                    onAdopted: () =>
                        counts = counts.copy(adopted: counts.adopted + 1),
                  );
                  if (known == _Asked.cancelled) {
                    return stopped(StageStopReason.cancelled);
                  }
                  if (known == _Asked.dealtWith) break;
                }
                try {
                  await onStaged(
                    StagedBackupItem(
                      key: key,
                      uploadName: name,
                      staged: staged,
                    ),
                  );
                } on Object catch (cause, stack) {
                  await staged.discard();
                  await _releaseQuietly(ledger, key, fresh.generation!);
                  throw _HandoverFailed(cause, stack);
                }
                // The receiver has it: from here the copy is not ours to discard. A row that
                // was replaced while it was held is not this pass's to mark: it is left as the
                // new writer has it and is not announced.
                try {
                  await ledger.markUploading(
                    key,
                    ifGeneration: fresh.generation,
                    ifFolder: continued?.folderId,
                  );
                } on LedgerRowReplaced {
                  counts = counts.copy(skippedStale: counts.skippedStale + 1);
                  break;
                } on LedgerFolderChanged {
                  // The device was rebound while the handover was held: nothing is announced,
                  // the row goes back to `pending` (only while it is still this pass's), and
                  // the copy stays with the receiver, which replaces or sweeps it.
                  await _releaseQuietly(ledger, key, fresh.generation!);
                  throw const ContinueRefused(ContinueRefusal.folderNotBound);
                }
                counts = counts.copy(staged: counts.staged + 1);
                turn = null;
                await onUploading?.call(key);
              case NotDecidable():
                // recordHash just ran, so this cannot be reached; never keep a copy
                // nobody can plan.
                await staged.discard();
                await _releaseQuietly(ledger, key, fresh.generation!);
            }
        }
      }
    }
    passed();
    if (scan case ScanCompleted(access: LibraryAccess.full)
        when continued == null && covers != null) {
      await ledger.noteListedLeftOut(
        deviceId,
        listed: (row) =>
            listed.contains((localId: row.localId, resource: row.resource)),
      );
      await ledger.noteListedWithoutEdit(
        deviceId,
        listed: (row) =>
            listed.contains((localId: row.localId, resource: row.resource)),
      );
      await ledger.dropUnlisted(
        deviceId,
        gone: (row) =>
            covers(row) &&
            !listed.contains((localId: row.localId, resource: row.resource)),
      );
    }
    return StageFinished(counts);
  } on _HandoverFailed catch (failure) {
    Error.throwWithStackTrace(failure.cause, failure.stack);
  } on LedgerException {
    rethrow;
  } on ContinueRefused {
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

// Whether [staged] is the content of the shared item of [row], and which backed-up shared items
// have it wrongly. Without a time in the content, or a second item that has it, there is no
// sign against it.
Future<({bool own, Set<String> wrong})> _whose(
  BackupLedger ledger,
  AssetKey key,
  AssetRow row,
  StagedResource staged,
) async {
  final others = await ledger.sharedWithSameBytes(key, staged.blake3);
  final takenAt = row.takenAt;
  if (others.isEmpty || takenAt == null) {
    return (own: true, wrong: const <String>{});
  }
  final made = await contentTimeOf(staged.file);
  if (made == null) return (own: true, wrong: const <String>{});
  int away(int time) => (made.millisecondsSinceEpoch - time).abs();
  if (others.any((other) => away(other.takenAt!) <= away(takenAt))) {
    return (own: false, wrong: const <String>{});
  }
  return (
    own: true,
    wrong: {
      for (final other in others)
        if (other.status == 'done') other.localId,
    },
  );
}

Future<void> _requireContinuedFolder(
  BackupLedger ledger,
  String deviceId,
  String folderId,
) async {
  final device = (await ledger.devices())
      .where((d) => d.id == deviceId)
      .firstOrNull;
  if (device == null) {
    throw const ContinueRefused(ContinueRefusal.unknownDevice);
  }
  if (device.rootFolderId != folderId) {
    throw const ContinueRefused(ContinueRefusal.folderNotBound);
  }
}

/// What came of asking the continued folder about a resource.
enum _Asked {
  /// The folder does not hold it and it is still this pass's: hand it over as ever.
  handOver,

  /// Adopted, or left to the writer that holds the row now; the copy is removed.
  dealtWith,

  /// The caller cancelled while the folder was asked; the copy is removed.
  cancelled,
}

/// Asks the continued folder about the freshly hashed [staged] and, when it holds the content,
/// writes the row `done` and removes the copy ([_Asked.dealtWith]). A miss is handed over only
/// if, after the wait, the row is still this pass's (`hashing`, no link, the generation it
/// recorded), the device still has the folder and nobody cancelled; otherwise the copy is
/// removed and nothing is handed over. Whatever is released is released only while the row is
/// still `hashing` with that generation, so a newer writer's row is never touched.
Future<_Asked> _askFolder(
  BackupLedger ledger,
  ContinuedFolder continued,
  AssetKey key,
  AssetRow fresh,
  StagedResource staged,
  String ownName, {
  required bool Function() cancelled,
  required void Function() onAdopted,
  required void Function() onSkipped,
}) async {
  final generation = fresh.generation!;
  final KnownFile? known;
  try {
    known = await continued.knownFile(staged.blake3);
  } on Object catch (cause, stack) {
    await staged.discard();
    await _releaseQuietly(ledger, key, generation);
    throw _HandoverFailed(cause, stack);
  }
  if (known == null) {
    return _stillOurs(
      ledger,
      continued,
      key,
      generation,
      staged,
      cancelled: cancelled,
      onSkipped: onSkipped,
    );
  }
  final AdoptOutcome outcome;
  try {
    outcome = await ledger.adoptHashedFile(
      key,
      folderId: continued.folderId,
      ifGeneration: generation,
      fileId: known.fileId,
      fileName: known.name ?? ownName,
    );
  } on Object {
    // The row stays `hashing` with its hash: the next pass releases it and stages it again.
    await staged.discard();
    rethrow;
  }
  await staged.discard();
  switch (outcome) {
    case AdoptOutcome.adopted:
      onAdopted();
    case AdoptOutcome.kept:
      onSkipped();
    case AdoptOutcome.folderNotBound:
      await _releaseQuietly(ledger, key, generation);
      throw const ContinueRefused(ContinueRefusal.folderNotBound);
  }
  return _Asked.dealtWith;
}

Future<_Asked> _stillOurs(
  BackupLedger ledger,
  ContinuedFolder continued,
  AssetKey key,
  AssetGeneration generation,
  StagedResource staged, {
  required bool Function() cancelled,
  required void Function() onSkipped,
}) async {
  final AssetRow? row;
  try {
    row = await ledger.asset(key);
    if (row != null &&
        row.status == 'hashing' &&
        row.fileId == null &&
        row.generation == generation) {
      await _requireContinuedFolder(ledger, key.deviceId, continued.folderId);
      if (!cancelled()) return _Asked.handOver;
      await staged.discard();
      await _releaseQuietly(ledger, key, generation);
      return _Asked.cancelled;
    }
  } on ContinueRefused {
    await staged.discard();
    await _releaseQuietly(ledger, key, generation);
    rethrow;
  } on Object {
    await staged.discard();
    rethrow;
  }
  // Another writer holds the row now: it is theirs, and so is what they do with it.
  await staged.discard();
  onSkipped();
  return _Asked.dealtWith;
}

/// Releases a hashed row nobody holds, only while it is still `hashing` with [generation];
/// when even that fails the next pass does it.
Future<void> _releaseQuietly(
  BackupLedger ledger,
  AssetKey key,
  AssetGeneration generation,
) async {
  try {
    await ledger.releaseIfHashing(key, ifGeneration: generation);
  } on Object {
    // The next pass finds the row hashed and releases it then.
  }
}

/// Tells a pass whether it was cancelled, with one listener on the caller's future however
/// many resources the pass copies.
final class _CancelSignal {
  _CancelSignal(Future<void>? cancel) {
    cancel?.then((_) => _set(), onError: (Object _) => _set());
  }

  var cancelled = false;
  Completer<void>? _current;

  void _set() {
    cancelled = true;
    final current = _current;
    if (current != null && !current.isCompleted) current.complete();
  }

  /// A future for the copy about to start; it completes when the pass is cancelled and is
  /// dropped with that copy.
  Future<void> forResource() {
    final current = _current = Completer<void>();
    if (cancelled) current.complete();
    return current.future;
  }
}

/// A failure of the receiver of a staged copy, carried out of the loop untouched.
final class _HandoverFailed implements Exception {
  const _HandoverFailed(this.cause, this.stack);

  final Object cause;
  final StackTrace stack;
}

LibraryResource? _resourceOf(LibraryAsset? named, String kind) {
  if (named == null) return null;
  for (final r in resourcesOf(named)) {
    if (r.resource == kind) return r;
  }
  return null;
}

// [bytes], ended with an error once nothing has arrived for [idle]. The source is cancelled
// without being waited for: one that hangs would hang the cancel too.
Stream<List<int>> _givingUp(Stream<List<int>> bytes, Duration idle) {
  late final StreamController<List<int>> out;
  StreamSubscription<List<int>>? source;
  Timer? timer;
  void watch() {
    timer?.cancel();
    timer = Timer(idle, () {
      out.addError(const LibraryOriginalUnavailable());
      unawaited(source?.cancel());
      unawaited(out.close());
    });
  }

  out = StreamController<List<int>>(
    onListen: () {
      watch();
      source = bytes.listen(
        (data) {
          watch();
          out.add(data);
        },
        onError: out.addError,
        onDone: () {
          timer?.cancel();
          unawaited(out.close());
        },
      );
    },
    onPause: () {
      timer?.cancel();
      source?.pause();
    },
    onResume: () {
      watch();
      source?.resume();
    },
    onCancel: () {
      timer?.cancel();
      unawaited(source?.cancel());
    },
  );
  return out.stream;
}

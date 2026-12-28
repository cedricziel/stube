import 'dart:io';

import 'backup_ledger.dart';
import 'backup_policy.dart';
import 'backup_registration.dart';
import 'existing_device_folders.dart';
import 'foreground_run.dart';
import 'since_library_source.dart';

/// Why a pending Continue was left pending after its run (mobile-apps 17.2). Every one of them
/// leaves the record exactly as it was, so the same run can be tried again.
enum ContinueKeptReason {
  /// The run did not end under this start: another run held the lock, or it threw.
  notRun,

  /// The run stopped before it took everything (cancelled, offline, a folder reason, ...).
  stopped,

  /// An item counted a failed attempt.
  itemsFailed,

  /// The run left an item waiting for a later retry.
  retryWaiting,

  /// The policy takes videos and this run's scan did not (the network did not take them).
  videosNotRead,

  /// The ledger's row of the run is not this run's, closed and clean.
  runNotRecorded,

  /// The ledger no longer holds exactly the device and folder the record names.
  rebound,

  /// The household of the server is not the record's.
  householdChanged,

  /// A resource inside the range and the policy is not settled.
  workLeft,

  /// The chosen folder is no longer that folder: gone, renamed, moved out of `Photos` or
  /// replaced, found when the record was about to be finished.
  folderChanged,

  /// The chosen folder, `Photos` or the home above them is shared or has a public link now.
  folderShared,

  /// Files answered in a way that does not hold up, so the folder could not be told apart from
  /// another: nothing is assumed.
  folderUnverified,

  /// Files could not be reached; trying the same run again may work.
  folderUnavailable,

  /// The setup record on disk is not the pending record the run was started from.
  recordChanged,

  /// The session ended.
  sessionEnded,

  /// The run was cancelled, or the account switched, while the record was being judged.
  cancelled,

  /// The finished record could not be written.
  notWritten,
}

/// What became of a pending Continue after one run.
sealed class ContinueCompletion {
  const ContinueCompletion();
}

/// The record was replaced by the same record, finished: this run, started from it under the
/// account's lock, is the proof.
final class ContinueCompleted extends ContinueCompletion {
  /// Finished.
  const ContinueCompleted();
}

/// The record stays pending, for [reason].
final class ContinueKept extends ContinueCompletion {
  /// Left pending for [reason].
  const ContinueKept(this.reason);

  /// Why.
  final ContinueKeptReason reason;
}

/// Holds the outcome of the one run a [continueLockSteps] belongs to.
final class ContinueCompletionRecorder {
  /// What became of the record; [ContinueKeptReason.notRun] until the run's end was judged.
  ContinueCompletion outcome = const ContinueKept(ContinueKeptReason.notRun);
}

final class _Ended implements Exception {
  const _Ended();
}

final class _Cancelled implements Exception {
  const _Cancelled();
}

/// The steps a continued run takes inside its lock (see [RunLockSteps]): the captured pending
/// record is compared with the disk before any work, and, after a run that ended, the record is
/// finished only when everything agrees. Nothing here takes a lock; the run owns it.
///
/// The run's evidence is the run itself: the result it returned and the ledger row of exactly
/// that run, never the latest run and never an id handed in. A finished record needs, in this
/// order:
/// - the result ended without a stop reason, without a failed item and without an item left
///   waiting;
/// - the policy's videos in the scan, when the policy takes videos;
/// - the ledger row of that run closed, clean and with the counts the result reported;
/// - the ledger holding exactly the captured device, household and folder, and the server
///   naming the captured household;
/// - no unsettled resource inside the start day and the policy (a video the policy leaves out
///   and an item dated before the start day are not this backup's);
/// - the chosen folder still the same private folder of the account, by id and name, looked at
///   once ([confirmFolder]; no listing, no hash);
/// - the session live, the run not cancelled and the record on disk still the captured one.
///
/// **The commit boundary.** The checks above each ask the session and the run's cancel again
/// after every await. The last of them, inside [finishContinueSetup], comes immediately before
/// the atomic rename of the record. A cancel or a lost session that arrives after the rename has
/// begun cannot undo it: the record is finished, and that is what is reported. Nothing is
/// rolled back and no further lock is taken; before it, any of them keeps the record pending.
///
/// The outcome is recorded on [recorder]; the step never throws, so a run's result is returned
/// as it is whatever happens to the record.
RunLockSteps continueLockSteps({
  required AccountScope scope,
  required Directory durable,
  required BackupSetup captured,
  required BackupLedger ledger,
  required Future<String?> Function() currentHousehold,
  required Future<DeviceFolderConfirmation> Function(ExistingDeviceFolder)
  confirmFolder,
  required bool Function() active,
  required ContinueCompletionRecorder recorder,
  required Future<void> Function() before,
  String Function()? temporaryToken,
  Future<Set<String>> Function(Set<String> albums)? assetsOfAlbums,
  Future<Set<String>> Function(Set<String> albums)? assetsOfSharedAlbums,
}) {
  // The caller's stop of the run, live; `after` sets it, and it is asked at every step of the
  // judgement because the result's own stop reason was fixed before the judgement began.
  var cancelled = () => false;

  void requireActive() {
    if (!active()) throw const _Ended();
    if (cancelled()) throw const _Cancelled();
  }

  ContinueKeptReason? stopOf(RunEnded ended, bool withVideos) {
    if (ended.stopReason != null) return ContinueKeptReason.stopped;
    if (ended.failed != 0) return ContinueKeptReason.itemsFailed;
    if (ended.retryNotBefore != null || ended.storageFull != null) {
      return ContinueKeptReason.retryWaiting;
    }
    if (captured.policy.includeVideos && !withVideos) {
      return ContinueKeptReason.videosNotRead;
    }
    return null;
  }

  Future<ContinueCompletion> judge(
    RunEnded ended, {
    required bool withVideos,
    required bool Function() stopped,
  }) async {
    cancelled = stopped;
    requireActive();
    final early = stopOf(ended, withVideos);
    if (early != null) return ContinueKept(early);

    final row = await ledger.run(ended.runId);
    requireActive();
    if (row == null ||
        row.endedAt == null ||
        row.stopReason != null ||
        row.failed != ended.failed ||
        row.uploaded != ended.uploaded ||
        row.skipped != ended.skipped ||
        row.bytes != ended.bytes) {
      return const ContinueKept(ContinueKeptReason.runNotRecorded);
    }

    final folder = captured.continueFolder!;
    final devices = await ledger.devices();
    requireActive();
    if (devices.length != 1) {
      return const ContinueKept(ContinueKeptReason.rebound);
    }
    final device = devices.single;
    if (device.id != captured.deviceId ||
        device.name != captured.deviceName ||
        device.rootFolderId != folder.id ||
        device.household != captured.household) {
      return const ContinueKept(ContinueKeptReason.rebound);
    }

    final String? served;
    try {
      served = await currentHousehold();
    } on Exception {
      requireActive();
      return const ContinueKept(ContinueKeptReason.householdChanged);
    }
    requireActive();
    if (served != captured.household) {
      return const ContinueKept(ContinueKeptReason.householdChanged);
    }

    final left = await ledger.unfinishedRows(captured.deviceId);
    requireActive();
    // With picked albums, what is outside them is not this backup's. Unless they can be read,
    // everything left counts.
    Set<String>? picked;
    final albums = captured.albums;
    if (albums != null && left.isNotEmpty && assetsOfAlbums != null) {
      final shared = captured.sharedAlbums;
      try {
        picked = {
          if (albums.isNotEmpty) ...await assetsOfAlbums(albums),
          if (shared != null) ...await assetsOfSharedAlbums!(shared),
        };
      } on Exception {
        picked = null;
      }
      requireActive();
    }
    for (final item in left) {
      if (picked != null && !picked.contains(item.localId)) continue;
      final dated = item.takenAt ?? item.modifiedAt;
      if (!isOnOrAfter(captured.since, dated)) continue;
      if (!captured.policy.includeVideos && isVideoResource(item.resource)) {
        continue;
      }
      return const ContinueKept(ContinueKeptReason.workLeft);
    }

    // The folder was read and held to its id and name at the start of the run; it is looked at
    // once more now, by its id and name only (no file is listed, no hash read), because
    // anything may have happened to it during a long run.
    final confirmation = await confirmFolder(folder);
    requireActive();
    switch (confirmation) {
      case DeviceFolderConfirmed():
        break;
      case DeviceFolderUnconfirmed(:final problem):
        return ContinueKept(switch (problem) {
          DeviceFoldersProblem.changed => ContinueKeptReason.folderChanged,
          DeviceFoldersProblem.shared => ContinueKeptReason.folderShared,
          DeviceFoldersProblem.unverified =>
            ContinueKeptReason.folderUnverified,
          DeviceFoldersProblem.unavailable =>
            ContinueKeptReason.folderUnavailable,
          DeviceFoldersProblem.sessionChanged =>
            ContinueKeptReason.sessionEnded,
        });
    }

    try {
      await finishContinueSetup(
        durable,
        scope,
        captured,
        requireActive: requireActive,
        temporaryToken: temporaryToken,
      );
    } on _Ended {
      return const ContinueKept(ContinueKeptReason.sessionEnded);
    } on _Cancelled {
      return const ContinueKept(ContinueKeptReason.cancelled);
    } on BackupSetupChanged {
      return const ContinueKept(ContinueKeptReason.recordChanged);
    } on Object {
      return const ContinueKept(ContinueKeptReason.notWritten);
    }
    return const ContinueCompleted();
  }

  return RunLockSteps(
    before: before,
    after: (ended, {required withVideos, required stopped}) async {
      ContinueCompletion outcome;
      try {
        outcome = await judge(ended, withVideos: withVideos, stopped: stopped);
      } on _Ended {
        outcome = const ContinueKept(ContinueKeptReason.sessionEnded);
      } on _Cancelled {
        outcome = const ContinueKept(ContinueKeptReason.cancelled);
      } on Object {
        outcome = const ContinueKept(ContinueKeptReason.notWritten);
      }
      recorder.outcome = outcome;
    },
  );
}

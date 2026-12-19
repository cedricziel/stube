import 'package:flutter/foundation.dart';

import 'backup/backup_ledger.dart';
import 'backup/backup_status_reader.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_screen.dart' show photosBackupListLimit;

/// Reads one device's backup status from its ledger and carries out "Retry failed" (mobile-apps
/// 18.1b).
///
/// It belongs to one session: one [BackupLedger] (so one account on one server) and one device
/// of it. Signing out or switching accounts means [dispose] and a new controller on the new
/// ledger; whatever the old one still had in flight is dropped when it ends, so it cannot
/// change what the new session shows, and a retry asked after [dispose] writes nothing. The
/// controller never closes the ledger; its owner does.
///
/// It reports what the ledger holds and no more: there are no server counts here, nothing says a
/// run is going, and a ledger that has not seen a whole scan is [PhotosBackupPhase.unknown],
/// not up to date.
class PhotosBackupStatusController {
  /// A controller for [deviceId] on [ledger]. [listLimit] bounds both item lists; the counts
  /// are of everything. [describe] names an item for a list row; the default is its kind and
  /// the day it was taken, since the ledger does not keep file names for items not yet sent.
  PhotosBackupStatusController({
    required this._ledger,
    required this._deviceId,
    this.listLimit = photosBackupListLimit,
    String Function(AssetRow row)? describe,
  }) : _describe = describe ?? photosBackupItemName;

  final BackupLedger _ledger;
  final String _deviceId;
  final String Function(AssetRow row) _describe;

  /// How many rows each list holds at most.
  final int listLimit;

  final ValueNotifier<PhotosBackupStatus?> _status = ValueNotifier(null);
  var _retrying = false;
  var _disposed = false;

  /// The state to show; null until the first [refresh] ends.
  ValueListenable<PhotosBackupStatus?> get status => _status;

  /// Reads the ledger again. A read that ends after [dispose] is dropped.
  Future<void> refresh() async {
    if (_disposed) return;
    PhotosBackupStatus next;
    try {
      final snapshot = await _ledger.readStatus(
        _deviceId,
        listLimit: listLimit,
      );
      next = _statusOf(snapshot);
    } on Object {
      next = PhotosBackupStatus(phase: PhotosBackupPhase.unreadable);
    }
    if (_disposed) return;
    _status.value = next;
  }

  /// Puts the failed items of this device back in the queue, once at a time, then reads again.
  /// A call while one is under way, or after [dispose], does nothing. If the ledger refuses,
  /// the status says so.
  Future<void> retryFailed() async {
    final current = _status.value;
    if (_disposed || _retrying || current == null) return;
    _retrying = true;
    _status.value = current.withRetryState(retrying: true);
    var failed = false;
    try {
      await _ledger.retryFailed(_deviceId);
    } on Object {
      failed = true;
    }
    _retrying = false;
    if (_disposed) return;
    await refresh();
    final latest = _status.value;
    if (failed && !_disposed && latest != null) {
      _status.value = latest.withRetryState(retrying: false, error: true);
    }
  }

  /// Ends the session: later results are dropped. Does not close the ledger.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _status.dispose();
  }

  PhotosBackupStatus _statusOf(LedgerStatusSnapshot snapshot) {
    final open = snapshot.failed > 0 || snapshot.notBackedUp > 0;
    return PhotosBackupStatus(
      phase: open || snapshot.lastRunCompleted
          ? PhotosBackupPhase.idle
          : PhotosBackupPhase.unknown,
      lastRun: snapshot.lastCompletedRun,
      failedCount: snapshot.failed,
      failed: [
        for (final row in snapshot.failedRows)
          PhotosBackupFailedItem(
            id: _idOf(row),
            name: _describe(row),
            reason: photosBackupFailureReason(row.lastProblem),
          ),
      ],
      waitingCount: snapshot.notBackedUp,
      waiting: [
        for (final row in snapshot.openRows)
          PhotosBackupWaitingItem(
            id: _idOf(row),
            name: _describe(row),
            hold: _holdOf(row),
          ),
      ],
    );
  }
}

String _idOf(AssetRow row) => '${row.localId}|${row.resource}';

PhotosBackupHold _holdOf(AssetRow row) {
  if (row.status == 'skipped') {
    return row.lastProblem == PhotosBackupHold.tooLarge.code
        ? PhotosBackupHold.tooLarge
        : PhotosBackupHold.leftOut;
  }
  return row.status == 'pending' && row.lastProblem != null
      ? PhotosBackupHold.retrying
      : PhotosBackupHold.queued;
}

/// What a list row calls [row]: its kind and the day it was taken (else last changed), because
/// the ledger holds no file name for an item that was not sent yet.
String photosBackupItemName(AssetRow row) {
  final kind = switch (row.resource) {
    'photo' => 'Photo',
    'video' => 'Video',
    'paired_video' => 'Live photo video',
    _ => 'Other version',
  };
  final day = DateTime.fromMillisecondsSinceEpoch(
    row.takenAt ?? row.modifiedAt,
  );
  String two(int n) => n.toString().padLeft(2, '0');
  return '$kind, ${day.year}-${two(day.month)}-${two(day.day)}';
}

/// The words for a failed item's problem [code]. Only a fixed set of codes has words; any other
/// code, and no code, gets a plain sentence, so a row never shows raw text.
String photosBackupFailureReason(String? code) => switch (code) {
  'read-failed' => 'This phone could not read the photo',
  'source-changed' => 'The photo changed while it was being sent',
  'digest-mismatch' => 'The photo arrived changed and was refused',
  'claim-lost' => 'The server could not finish filing the photo',
  _ => 'The backup of this item did not work',
};

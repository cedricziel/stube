import 'dart:io';

import 'package:stube_core/stube_core.dart';

import 'backup_policy.dart';

/// The one backup run of a device, held as a lock file that excludes every isolate and
/// process of the app (mobile-apps D6, "Only one backup run at a time").
///
/// A run that finds the lock held does not wait and does not touch the ledger: it exits.
final class BackupRun {
  BackupRun._(this._lock);

  final LockFile _lock;
  var _finished = false;

  /// Starts the run, or returns `null` when another run holds [lockFile] (a periodic run during
  /// a "Back up now" run). A lock whose owner is proven dead is removed first, so a killed run
  /// does not block the next one for good; a live one is never touched.
  ///
  /// Throws [LockFileIOError] when the lock cannot be used at all: that is a fault to report,
  /// not another run.
  static Future<BackupRun?> tryStart(File lockFile) async {
    await LockFile.recover(lockFile);
    try {
      return BackupRun._(
        await LockFile.acquire(lockFile, timeout: Duration.zero),
      );
    } on LockFileTimeout {
      return null;
    }
  }

  /// Ends the run and releases the lock. Calling it again does nothing.
  Future<void> finish() async {
    if (_finished) {
      return;
    }
    _finished = true;
    await _lock.release();
  }
}

/// How many uploads may run at once on [network]: 2 on Wi-Fi, 1 on anything that counts as
/// cellular (mobile data, a metered Wi-Fi, Low Data Mode), none without a network
/// (mobile-apps D6).
int maxConcurrentTransfers(NetworkState network) {
  if (network.link == NetworkLink.none) {
    return 0;
  }
  return network.countsAsCellular ? 1 : 2;
}

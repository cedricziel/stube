import 'dart:io';

import 'backup_ledger.dart';
import 'backup_registration.dart';
import 'backup_run.dart';
import 'foreground_backup.dart' show backupLockFile;

/// Saves which [albums] the phone backs up (`null`: all photos) and drops what earlier runs left
/// unfinished outside them (mobile-apps A36). Nothing on the server or the phone's library is
/// touched.
///
/// The record is written first, so a run that is going sees the new choice before its next item
/// and ends. Rows are dropped only under the account's backup lock, which is waited for up to
/// [wait]; [discard] removes a dropped row's staged copy. False when the rows stay, because the
/// lock stayed held or the albums could not be read: the choice is saved all the same, and runs
/// never send what is outside it.
///
/// The system's held uploads of dropped items are the caller's to stop, by applying the settings
/// (`AutomaticBackupControl.apply`) after this.
Future<bool> saveAlbumChoice({
  required Directory durable,
  required AccountScope scope,
  required Set<String>? albums,
  required BackupLedger ledger,
  required Future<Set<String>> Function(Set<String> albums) assetsOfAlbums,
  required Future<void> Function(AssetRow row) discard,
  Duration wait = const Duration(seconds: 30),
}) async {
  final setup = await writeAlbumChoice(durable, scope, albums);
  if (albums == null) return true;
  final run = await _lock(backupLockFile(durable), wait);
  if (run == null) return false;
  try {
    final Set<String> kept;
    try {
      kept = await assetsOfAlbums(albums);
    } on Exception {
      return false;
    }
    final dropped = await ledger.dropUnfinished(
      setup.deviceId,
      keep: kept.contains,
    );
    for (final row in dropped) {
      await discard(row);
    }
    return true;
  } finally {
    await run.finish();
  }
}

Future<BackupRun?> _lock(File file, Duration wait) async {
  const step = Duration(milliseconds: 500);
  for (var waited = Duration.zero; ; waited += step) {
    final run = await BackupRun.tryStart(file);
    if (run != null || waited >= wait) return run;
    await Future<void>.delayed(step);
  }
}

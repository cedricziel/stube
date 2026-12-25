import 'dart:io';

import 'backup_ledger.dart';
import 'backup_registration.dart';
import 'backup_run.dart';
import 'foreground_backup.dart' show backupLockFile;

/// Saves which [albums] the phone backs up (`null`: all photos) and which [sharedAlbums] are
/// ticked, and drops what earlier runs left unfinished outside them (mobile-apps A36, A37).
/// Nothing on the server or the phone's library is touched.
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
  Set<String>? sharedAlbums,
  required BackupLedger ledger,
  required Future<Set<String>> Function(Set<String> albums) assetsOfAlbums,
  Future<Set<String>> Function(Set<String> albums)? assetsOfSharedAlbums,
  required Future<void> Function(AssetRow row) discard,
  Duration wait = const Duration(seconds: 30),
}) async {
  final before = (await readBackupSetup(durable, scope))?.sharedAlbums;
  final setup = await writeAlbumChoice(
    durable,
    scope,
    albums,
    sharedAlbums: sharedAlbums,
  );
  final shared = setup.sharedAlbums ?? const {};
  // With all photos, only an unticked shared album leaves anything outside.
  final unticked = before?.difference(shared) ?? const <String>{};
  if (albums == null && unticked.isEmpty) return true;
  final run = await _lock(backupLockFile(durable), wait);
  if (run == null) return false;
  try {
    final bool Function(String) keep;
    try {
      Future<Set<String>> sharedAssets(Set<String> ids) async =>
          ids.isEmpty ? const {} : await assetsOfSharedAlbums!(ids);
      if (albums == null) {
        final gone = await sharedAssets(unticked);
        final still = await sharedAssets(shared);
        keep = (id) => !gone.contains(id) || still.contains(id);
      } else {
        final kept = {
          if (albums.isNotEmpty) ...await assetsOfAlbums(albums),
          ...await sharedAssets(shared),
        };
        keep = kept.contains;
      }
    } on Exception {
      return false;
    }
    final dropped = await ledger.dropUnfinished(setup.deviceId, keep: keep);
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

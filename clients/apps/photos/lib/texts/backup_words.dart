import '../photos_backup_status.dart';

/// The Backup screen's words in one language. English is what [PhotosBackupHold] itself
/// holds, so it answers null.
class BackupWords {
  /// English.
  const BackupWords();

  /// What [hold] says, or null for [hold]'s own English words. [device] is what the person
  /// calls their device, [android] whether it is one without iCloud, [automatic] whether the
  /// phone also backs up by itself, and [short] asks for a row's short label.
  String? hold(
    PhotosBackupHold hold, {
    required String device,
    required bool android,
    required bool automatic,
    required bool short,
  }) => null;
}

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

/// The method channel the iOS Runner answers on.
const appStorageChannelName = 'dev.stube.photos/storage';

/// The Runner method that sets the folder's backup-exclusion flag.
const excludeFromBackupMethod = 'excludeFromBackup';

/// The channel to the Runner.
const appStorageChannel = MethodChannel(appStorageChannelName);

/// Whether the app's folder is kept out of device backups.
enum BackupExclusion {
  /// The Runner set the exclusion flag on the folder (iOS).
  excluded,

  /// The manifest's backup rules exclude the folder; nothing is called (Android).
  rules,

  /// The flag could not be set. The folder is still usable: it holds no
  /// secret, only the server list and the accounts' non-secret records.
  failed,
}

/// The app-private folder every non-secret file of the app lives in: the server
/// list and, under [base], the accounts' records and folders.
///
/// Secrets never go here; refresh tokens are in the keystore (design D3). The
/// folder is kept out of backups before [open] returns, so nothing is ever
/// written to it before that.
class AppStorage {
  const AppStorage._(this.base, this.exclusion, this.diagnostic);

  /// The folder's name inside the platform's application support directory.
  static const directoryName = 'stube';

  /// The folder to hand to the account sessions and the server storage.
  final Directory base;

  /// Whether the folder is excluded from backups.
  final BackupExclusion exclusion;

  /// A short, non-secret reason when [exclusion] is [BackupExclusion.failed].
  final String? diagnostic;

  /// Where the server list is kept.
  File get serversFile => File('${base.path}/servers.json');

  /// Creates the folder and excludes it from backups, in that order, and only
  /// then returns it. Call it once at startup, before any account or server
  /// storage is built.
  ///
  /// A failure to exclude does not stop the app: the folder holds no secret, and
  /// refusing to sign in over a backup flag would lock the person out of their
  /// own photos. It is reported through [report] (a diagnostic with a code, never
  /// a path) and as [BackupExclusion.failed], so it is never mistaken for success.
  /// A folder that cannot be created throws.
  static Future<AppStorage> open({
    Future<Directory> Function()? supportDirectory,
    MethodChannel channel = appStorageChannel,
    void Function(String message)? report,
  }) async {
    final support =
        await (supportDirectory ?? getApplicationSupportDirectory)();
    final base = await Directory('${support.path}/$directoryName')
        .create(recursive: true);
    if (defaultTargetPlatform != TargetPlatform.iOS) {
      return AppStorage._(base, BackupExclusion.rules, null);
    }
    String? problem;
    try {
      final done = await channel.invokeMethod<bool>(excludeFromBackupMethod, {
        'path': base.path,
      });
      if (done != true) {
        problem = 'the app did not confirm it';
      }
    } on PlatformException catch (error) {
      problem = error.code;
    } on MissingPluginException {
      problem = 'no native handler';
    }
    if (problem == null) {
      return AppStorage._(base, BackupExclusion.excluded, null);
    }
    final message = "Couldn't exclude the app's folder from backups: $problem";
    (report ?? debugPrint)(message);
    return AppStorage._(base, BackupExclusion.failed, message);
  }
}

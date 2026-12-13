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

/// How far the app's folder is known to be kept out of device backups.
enum BackupExclusion {
  /// The Runner confirmed it set the exclusion flag on the folder (iOS).
  excluded,

  /// The manifest's backup rules exclude the folder (Android). Nothing is
  /// called; the declared rules are the verification, accepted on Android only.
  rules,

  /// The exclusion could not be set or confirmed: the Runner failed, did not
  /// answer, answered anything but an explicit yes, or threw.
  failed,

  /// A platform the app does not ship on, where nothing excludes the folder.
  unsupported,
}

/// Whether the accounts' folder may be used.
sealed class AccountFolder {
  const AccountFolder();
}

/// The exclusion is verified: [base] is the folder to give `AccountSessions`.
final class AccountFolderGranted extends AccountFolder {
  /// Creates the grant.
  const AccountFolderGranted(this.base);

  /// The folder account records and locks live in.
  final Directory base;
}

/// The exclusion is not verified, so nothing account-related may be created or
/// written.
final class AccountFolderRefused extends AccountFolder {
  /// Creates the refusal with a short, non-secret, path-free [reason] code.
  const AccountFolderRefused(this.reason);

  /// For example `exclude_failed`, `not_confirmed`, `no_native_handler`,
  /// `unexpected_error` or `unsupported_platform`.
  final String reason;
}

/// The app-private folder the app keeps its own files in, under the platform's
/// application support directory.
///
/// Refresh tokens are never here; they are in the keystore (design D3). The
/// accounts' records are: issuer, subject, household and the identity session
/// id (sid). They are not secrets, but they are private and must not leave the
/// device, so the account folder is handed out only when the exclusion from
/// device backups is verified ([accounts]); the server list ([serversFile]) is
/// always usable.
///
/// The folder is created and excluded before [open] returns, so nothing is
/// written to it earlier. A caller that builds anything account-related must
/// use [accounts], call [open] or [retry] first, and on a refusal show a
/// retryable unavailable state without creating `AccountSessions`, writing
/// anything or using a session id from an older run.
class AppStorage {
  const AppStorage._(
    this._root,
    this.exclusion,
    this.accounts,
    this.diagnostic,
    this._supportDirectory,
    this._channel,
    this._report,
  );

  /// The folder's name inside the platform's application support directory.
  static const directoryName = 'stube';

  /// The accounts' folder inside it.
  static const accountsDirectoryName = 'accounts-root';

  final Directory _root;
  final Future<Directory> Function()? _supportDirectory;
  final MethodChannel _channel;
  final void Function(String message)? _report;

  /// How far the folder is known to be excluded from backups.
  final BackupExclusion exclusion;

  /// The account folder when the exclusion is verified, otherwise the reason it
  /// is not available.
  final AccountFolder accounts;

  /// A short, non-secret, path-free message when the exclusion is not verified.
  final String? diagnostic;

  /// Where the server list is kept. The list holds no account data, so it is
  /// usable whatever the exclusion did.
  File get serversFile => File('${_root.path}/servers.json');

  /// Creates the folder and excludes it from backups, in that order, and only
  /// then returns. Call it once at startup, before any account storage is
  /// built, and again ([retry]) when [accounts] was refused.
  ///
  /// A failure to exclude never throws and is never taken for success: the
  /// result is [BackupExclusion.failed] with an [AccountFolderRefused] code, and
  /// the same code, never a path, goes to [report] (default `debugPrint`). A
  /// folder that cannot be created throws.
  static Future<AppStorage> open({
    Future<Directory> Function()? supportDirectory,
    MethodChannel channel = appStorageChannel,
    void Function(String message)? report,
  }) async {
    final support =
        await (supportDirectory ?? getApplicationSupportDirectory)();
    final root = await Directory('${support.path}/$directoryName')
        .create(recursive: true);
    final String? problem;
    final BackupExclusion exclusion;
    switch (defaultTargetPlatform) {
      case TargetPlatform.android:
        exclusion = BackupExclusion.rules;
        problem = null;
      case TargetPlatform.iOS:
        problem = await _exclude(channel, root);
        exclusion = problem == null
            ? BackupExclusion.excluded
            : BackupExclusion.failed;
      case TargetPlatform.fuchsia ||
          TargetPlatform.linux ||
          TargetPlatform.macOS ||
          TargetPlatform.windows:
        exclusion = BackupExclusion.unsupported;
        problem = 'unsupported_platform';
    }
    if (problem == null) {
      final base = await Directory('${root.path}/$accountsDirectoryName')
          .create(recursive: true);
      return AppStorage._(
        root,
        exclusion,
        AccountFolderGranted(base),
        null,
        supportDirectory,
        channel,
        report,
      );
    }
    final message = "Couldn't keep the app's folder out of backups: $problem";
    (report ?? debugPrint)(message);
    return AppStorage._(
      root,
      exclusion,
      AccountFolderRefused(problem),
      message,
      supportDirectory,
      channel,
      report,
    );
  }

  /// Applies the exclusion again, for a start that was refused or a retry the
  /// person asked for. The result replaces this one; this one is unchanged.
  Future<AppStorage> retry() => open(
    supportDirectory: _supportDirectory,
    channel: _channel,
    report: _report,
  );

  /// Asks the Runner to exclude [root]; null on an explicit yes, otherwise a
  /// short code.
  static Future<String?> _exclude(MethodChannel channel, Directory root) async {
    try {
      final done = await channel.invokeMethod<bool>(excludeFromBackupMethod, {
        'path': root.path,
      });
      return done == true ? null : 'not_confirmed';
    } on PlatformException catch (error) {
      // A code is a short word from the Runner; anything else could carry a path.
      return RegExp(r'^[a-z][a-z_]{0,39}$').hasMatch(error.code)
          ? error.code
          : 'unknown_error';
    } on MissingPluginException {
      return 'no_native_handler';
    } on Object {
      return 'unexpected_error';
    }
  }
}

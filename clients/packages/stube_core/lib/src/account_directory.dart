import 'dart:io';

import 'account_record.dart';

/// The app-private folders accounts keep their non-secret files in, one per
/// account on one server, under a base directory the app passes in.
///
/// The base must already be app-private storage (the application support
/// directory); the folders are also made owner-only where the OS has such
/// permissions. Nothing secret is ever put in them: refresh tokens live in the
/// keystore and access tokens in memory.
class AccountDirectories {
  /// Creates the folders under [base].
  const AccountDirectories(this.base);

  /// The app-private directory everything lives under.
  final Directory base;

  /// The folder of [accountId] on [server], without creating it.
  Directory directoryFor(Uri server, String accountId) =>
      Directory('${base.path}/accounts/${accountKeyFor(server, accountId)}');

  /// Creates the folder of [accountId] on [server], owner-only.
  Future<Directory> create(Uri server, String accountId) async {
    final directory = directoryFor(server, accountId);
    await directory.create(recursive: true);
    await _ownerOnly(directory.parent);
    await _ownerOnly(directory);
    return directory;
  }

  /// Deletes the folder of [accountId] on [server] and everything in it.
  Future<void> delete(Uri server, String accountId) async {
    final directory = directoryFor(server, accountId);
    if (await directory.exists()) {
      await directory.delete(recursive: true);
    }
  }

  /// `chmod 700` where the OS has it; iOS has no process to run it with, and
  /// its app sandbox is already private to the app.
  static Future<void> _ownerOnly(Directory directory) async {
    if (!(Platform.isLinux || Platform.isMacOS || Platform.isAndroid)) {
      return;
    }
    try {
      await Process.run('chmod', ['700', directory.path]);
    } on ProcessException {
      // Keep the platform default; the base is app-private either way.
    }
  }
}

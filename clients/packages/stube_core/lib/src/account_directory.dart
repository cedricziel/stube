import 'dart:io';

import 'account_record.dart';

/// The app-private folders accounts keep their non-secret files in, one per
/// account on one server, under a base directory the app passes in.
///
/// The base must already be app-private storage (the application support
/// directory); the folders are also made owner-only where the OS has such
/// permissions. Nothing secret is ever put in them: refresh tokens live in the
/// keystore and access tokens in memory.
///
/// Each account's folder holds two kinds of data. `session-cache/` exists only
/// for one signed-in session and is all a sign-out deletes. `durable/` (the
/// backup ledger, the device name) and any file this package does not know
/// outlive a sign-out, so signing in again finds them; nothing here deletes
/// them.
class AccountDirectories {
  /// Creates the folders under [base]. [deleteTree] removes a folder and
  /// everything in it; it is a seam for a platform or a test that needs to
  /// fail it.
  const AccountDirectories(this.base, {this.deleteTree = _deleteRecursively});

  /// How a folder is removed with everything in it.
  final Future<void> Function(Directory directory) deleteTree;

  static Future<void> _deleteRecursively(Directory directory) =>
      directory.delete(recursive: true);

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

  /// What a sign-out deletes: caches that exist only for one signed-in
  /// session, under the account's folder.
  Directory sessionCacheFor(Uri server, String accountId) =>
      Directory('${directoryFor(server, accountId).path}/$sessionCacheName');

  /// What outlives a sign-out: the backup ledger, the device name and anything
  /// else a person would lose by signing out and in again. Nothing in this
  /// package deletes it.
  Directory durableFor(Uri server, String accountId) =>
      Directory('${directoryFor(server, accountId).path}/$durableName');

  /// Deletes the session caches of [accountId] on [server] and nothing else:
  /// not the account's folder, its durable data or any file this package does
  /// not know.
  Future<void> deleteSessionCache(Uri server, String accountId) async {
    final directory = sessionCacheFor(server, accountId);
    if (await directory.exists()) {
      await deleteTree(directory);
    }
  }

  /// The folder name of the session caches.
  static const sessionCacheName = 'session-cache';

  /// The folder name of the durable data.
  static const durableName = 'durable';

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

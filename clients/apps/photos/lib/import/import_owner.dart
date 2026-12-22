import 'dart:io';

import 'package:sqlite3/sqlite3.dart';

// The import folder's name as `importQueueFolderName` spells it (a test holds the two together);
// this file stays free of Flutter so a plain Dart process can hold an ownership.
const _importFolderName = 'import';

/// The folder of an account's owner database: `<durable>/import-owner`, beside the import folder
/// and never inside it, so nothing the import's teardown removes can take the owner with it.
const importOwnerFolderName = 'import-owner';

/// The owner database inside [importOwnerFolderName]. It holds no data: only its lock matters.
const importOwnerFileName = 'owner.sqlite';

/// The right to write one account's import (its queue, its staging, its sign-out cleanup).
///
/// An ownership is cheap to hold and must be [release]d; the same isolate takes it any number of
/// times (the session and the sign-out pass it runs are one owner), and the lock is given up with
/// the last release.
final class ImportOwnership {
  ImportOwnership._(this._path);

  /// Owns nothing: an account with no import and no owner on disk.
  ImportOwnership._none() : _path = null;

  final String? _path;
  bool _released = false;

  /// Whether this ownership was given up.
  bool get isReleased => _released;

  /// Whether this owns nothing because the account has neither an import nor an owner on disk.
  /// Nothing may be written, fenced or deleted under it: an import another engine starts a moment
  /// later is not this one's to touch, and the pass has no lock against it.
  bool get isNone => _path == null;

  /// Gives this ownership up; the account is free for another isolate or process once every
  /// ownership of this isolate is. Calling it again does nothing.
  void release() {
    if (_released) return;
    _released = true;
    final path = _path;
    if (path != null) ImportOwner._release(path);
  }
}

class _Held {
  _Held(this.database);

  final Database database;
  int users = 1;
}

/// One owner per account import folder, across isolates and processes.
///
/// The owner is a dedicated SQLite database kept in an exclusive transaction for as long as the
/// ownership lasts. SQLite arbitrates between connections of one process (two Flutter engines
/// share one app process) as well as between processes, which a POSIX file lock does not (it is
/// tied to the process, and closing any handle to the file drops it). A second owner is refused
/// at once and never waits long: the answer is null, the caller touches nothing and asks again.
///
/// An owner that dies without closing (its process is killed, or its isolate is shut down and the
/// connection with it) gives the lock up: SQLite rolls the transaction back and the file lock goes
/// with the connection or the process. A holder that is stuck in code that cannot be interrupted
/// keeps the account until it returns, and every other owner stays refused meanwhile: refused is
/// the safe side.
abstract final class ImportOwner {
  static final Map<String, _Held> _held = {};

  /// Takes the ownership of the account whose durable folder is [durable]: a new one, or a share
  /// of the one this isolate already holds. Null when another isolate or process owns it (after
  /// waiting [wait], the only wait there is). Throws when the owner cannot be opened at all
  /// (storage failure, an unusable file); every caller treats that as refused too.
  ///
  /// An account whose owner database exists is always contended for, import folder or not: the
  /// owner takes the account before it makes anything. With [onlyIfImportExists] (a cleanup pass,
  /// the gate) an account with neither an owner nor an import folder needs no owner and none is
  /// made: the result is [ImportOwnership.isNone] and its holder must not write, fence or delete.
  /// A writer always makes the owner.
  static ImportOwnership? tryAcquire(
    Directory durable, {
    bool onlyIfImportExists = false,
    Duration wait = const Duration(milliseconds: 100),
  }) {
    final folder = '${durable.path}/$importOwnerFolderName';
    final held = _held[folder];
    if (held != null) {
      held.users++;
      return ImportOwnership._(folder);
    }
    if (onlyIfImportExists &&
        !_exists('$folder/$importOwnerFileName') &&
        !_exists('${durable.path}/$_importFolderName')) {
      return ImportOwnership._none();
    }
    Directory(folder).createSync(recursive: true);
    final database = sqlite3.open('$folder/$importOwnerFileName');
    try {
      database.execute('PRAGMA busy_timeout = ${wait.inMilliseconds}');
      database.execute('BEGIN EXCLUSIVE');
    } on SqliteException catch (e) {
      database.close();
      if (e.resultCode == 5 || e.resultCode == 6) return null;
      rethrow;
    } on Object {
      database.close();
      rethrow;
    }
    _held[folder] = _Held(database);
    return ImportOwnership._(folder);
  }

  static bool _exists(String path) =>
      FileSystemEntity.typeSync(path, followLinks: false) !=
      FileSystemEntityType.notFound;

  /// Runs [body] under the ownership of [durable]'s account (taken as [tryAcquire] does with
  /// `onlyIfImportExists`) and gives it up afterwards. When another owner holds the account, or
  /// the owner cannot be opened, [body] does not run and the answer is [refused]: a cleanup pass
  /// touches nothing then. [body] is told whether it owns nothing ([ImportOwnership.isNone]).
  static Future<T> guarded<T>(
    Directory durable, {
    required T refused,
    required Future<T> Function(ImportOwnership owned) body,
  }) async {
    final ImportOwnership? owned;
    try {
      owned = tryAcquire(durable, onlyIfImportExists: true);
    } on Object {
      return refused;
    }
    if (owned == null) return refused;
    try {
      return await body(owned);
    } finally {
      owned.release();
    }
  }

  static void _release(String folder) {
    final held = _held[folder];
    if (held == null || --held.users > 0) return;
    _held.remove(folder);
    try {
      held.database.execute('ROLLBACK');
    } on Object {
      // Closing the connection ends the transaction as well.
    }
    held.database.close();
  }
}

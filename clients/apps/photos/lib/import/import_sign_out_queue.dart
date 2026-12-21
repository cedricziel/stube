import 'dart:io';

import 'package:drift/native.dart';
import 'package:sqlite3/sqlite3.dart';

import 'import_database.dart' show importSchemaVersion;
import 'import_queue.dart';

/// Opens the import queue that already exists at [file] for [scope] to WRITE: the handle a
/// sign-out fences and tears down through. It never makes a queue.
///
/// **Existing-only.** The entry is looked at without following links and opened with SQLite's
/// read-write flag but without the create flag, so an absent path is null and nothing appears
/// (no file, folder, journal or `-wal`); a file that vanishes between the look and the open is
/// null too. A file with no schema yet (user version 0) is null as well and is closed
/// untouched: there is no queue in it to fence, and none is made. A newer
/// schema is [ImportSchemaTooNew], an older one [ImportReadFailed] (it is never migrated), and
/// an entry that is not a plain file, or a database that cannot be opened, is
/// [ImportReadFailed]; those leave the file as it was, so the caller can say the cleanup is
/// owed. A schema with no pinned scope is [ImportReadFailed] (`Unpinned`), and a file pinned to another account is [ImportScopeMismatch], found by a read BEFORE
/// [ImportQueue.open] is called: `ImportQueue.open` pins the scope (an `INSERT OR IGNORE`, a
/// write) and only then checks it, so it is never handed a file this has not shown to be this
/// account's.
Future<ImportQueue?> openExistingImportQueueForSignOut(
  File file,
  AccountScope scope, {
  Duration busyTimeout = const Duration(seconds: 2),
}) async {
  switch (await FileSystemEntity.type(file.path, followLinks: false)) {
    case FileSystemEntityType.notFound:
      return null;
    case FileSystemEntityType.file:
      break;
    default:
      throw const ImportReadFailed(causeType: 'NotRegularFile');
  }
  final Database raw;
  try {
    raw = sqlite3.open(file.path, mode: OpenMode.readWrite);
  } on SqliteException {
    if (await FileSystemEntity.type(file.path, followLinks: false) ==
        FileSystemEntityType.notFound) {
      return null;
    }
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
  try {
    raw.execute('PRAGMA busy_timeout = ${busyTimeout.inMilliseconds}');
    final version = _version(raw);
    if (version == 0) {
      raw.close();
      return null;
    }
    if (version > importSchemaVersion) {
      throw ImportSchemaTooNew(found: version, supported: importSchemaVersion);
    }
    // Never migrated: an older file is refused here, before the queue's drift database could
    // run a migration on it.
    if (version != importSchemaVersion) {
      throw const ImportReadFailed(causeType: 'SchemaVersion');
    }
    // The scope is validated BEFORE `ImportQueue.open`, which pins one (a write) and checks it
    // after. A file with a schema but no pinned scope is refused untouched (never claimed):
    // what it is cannot be proven, so the caller keeps everything and stays blocked.
    final pinned = _pinnedScope(raw);
    if (pinned == null) throw const ImportReadFailed(causeType: 'Unpinned');
    if (pinned != scope) throw const ImportScopeMismatch();
    return await ImportQueue.open(NativeDatabase.opened(raw), scope);
  } on Object {
    try {
      raw.close();
    } on Object {
      // The original failure is the one to report.
    }
    rethrow;
  }
}

AccountScope? _pinnedScope(Database raw) {
  try {
    final rows = raw.select('SELECT server, account FROM import_scope');
    if (rows.isEmpty) return null;
    return AccountScope(
      server: rows.single['server'] as String,
      account: rows.single['account'] as String,
    );
  } on SqliteException {
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
}

int _version(Database raw) {
  try {
    return raw.select('PRAGMA user_version').single.values.first! as int;
  } on SqliteException {
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
}

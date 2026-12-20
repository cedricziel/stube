import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;
import 'package:sqlite3/sqlite3.dart';

import 'import_database.dart' show importSchemaVersion;
import 'import_queue.dart';

/// The import queue's folder inside an account's durable folder
/// (`AccountDirectories.durableFor`).
const importQueueFolderName = 'import';

/// The import queue's file name inside [importQueueFolderName].
const importQueueFileName = 'queue.sqlite';

/// The import queue file of the account whose durable folder is [durable]:
/// `<durable>/import/queue.sqlite`, the one place the app and its tests look for it.
File importQueueFileFor(Directory durable) =>
    File('${durable.path}/$importQueueFolderName/$importQueueFileName');

/// Opens the queue at [file] for [scope] to look at it, or null when there is no such file.
typedef OpenImportQueue = Future<ImportQueue?> Function(
  File file,
  AccountScope scope,
);

/// Opens the import queue that already exists at [file] for [scope], to READ it: the
/// production [OpenImportQueue] of the Imports screen. It changes nothing.
///
/// **Read-only, existing-only.** The file is opened with SQLite's read-only flag and without
/// the create flag, so a path with no file is null and nothing appears (no file, journal,
/// `-wal`, `-shm` or folder), and no write can be made through the handle it returns. The open
/// itself is the arbiter of whether the file exists: a file that vanishes between the look
/// and the open is null too, never created. `ImportQueue.open` is not used: it pins the scope
/// (an `INSERT OR IGNORE`, a write) and migrates; this runs neither and creates no schema.
///
/// **Fails closed.** The entry is looked at without following links: a link, a folder or
/// another entry that is not a plain file is [ImportReadFailed]. A file that is not a SQLite
/// database, whose schema version is not this build's ([ImportSchemaTooNew] when newer), whose
/// tables and columns are not exactly the queue's, that has no pinned scope (an empty database)
/// or whose account is signing out is refused, and so is a queue of another server or account
/// ([ImportScopeMismatch]). An unreadable file, a lock that does not clear and a journal an
/// interrupted write left (a read-only handle cannot roll it back) are [ImportReadFailed] too.
/// Every refusal is a code with no path or message, and the handle is closed.
///
/// The household is not part of the file's pin; the batches of one household are told apart
/// by the source that reads them. [afterLook] runs between the look at the entry and the open,
/// for a test to remove the file there.
Future<ImportQueue?> openExistingImportQueue(
  File file,
  AccountScope scope, {
  @visibleForTesting Future<void> Function()? afterLook,
}) async {
  switch (await FileSystemEntity.type(file.path, followLinks: false)) {
    case FileSystemEntityType.notFound:
      return null;
    case FileSystemEntityType.file:
      break;
    default:
      throw const ImportReadFailed(causeType: 'NotRegularFile');
  }
  await afterLook?.call();
  final Database raw;
  try {
    raw = sqlite3.open(file.path, mode: OpenMode.readOnly);
  } on SqliteException {
    if (await FileSystemEntity.type(file.path, followLinks: false) ==
        FileSystemEntityType.notFound) {
      return null;
    }
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
  try {
    raw.execute('PRAGMA busy_timeout = 50');
    final version = _version(raw);
    if (version > importSchemaVersion) {
      throw ImportSchemaTooNew(found: version, supported: importSchemaVersion);
    }
    // The queue's drift database runs its migration on any other version; a viewer never does.
    if (version != importSchemaVersion) {
      throw const ImportReadFailed(causeType: 'SchemaVersion');
    }
    return await ImportQueue.openViewing(NativeDatabase.opened(raw), scope);
  } on Object {
    try {
      raw.close();
    } on Object {
      // The original failure is the one to report.
    }
    rethrow;
  }
}

int _version(Database raw) {
  try {
    return raw.select('PRAGMA user_version').single.values.first! as int;
  } on SqliteException {
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
}

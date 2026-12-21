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

/// The staging folder inside [importQueueFolderName]: `<durable>/import/staging`.
const importStagingFolderName = 'staging';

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
/// A file in WAL mode is refused too: its header (bytes 18 and 19, 2 for WAL) is read before
/// SQLite opens it, because even a read-only open of a WAL database can create its `-wal` and
/// `-shm` files. The queue is a rollback-journal database, so this costs nothing; a short or
/// unreadable header is refused the same way. A file swapped for a WAL one between that look and
/// the open is a window this does not close.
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
  if (!_isRollbackJournal(file)) return null;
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

/// Opens the import queue that already exists at [file] for [scope] to WRITE: the handle a
/// sign-out fences and tears down through. It never makes a queue.
///
/// **Existing-only.** The entry is looked at without following links and opened with SQLite's
/// read-write flag but without the create flag, so an absent path is null and nothing appears
/// (no file, folder, journal or `-wal`); a file that vanishes between the look and the open is
/// null too. A file with no schema yet (user version 0: empty, or one nothing ever pinned) is
/// null as well and is closed untouched: there is no queue to fence, and none is made. A newer
/// schema is [ImportSchemaTooNew], and an entry that is not a plain file, or a database that
/// cannot be opened, is [ImportReadFailed]; those leave the file as it was, so the caller can
/// say the cleanup is owed. A file of another account is [ImportScopeMismatch] (from
/// [ImportQueue.open], which pins nothing new on a pinned file).
Future<ImportQueue?> openExistingImportQueueForSignOut(
  File file,
  AccountScope scope,
) async {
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
    raw.execute('PRAGMA busy_timeout = 2000');
    final version = _version(raw);
    if (version == 0) {
      raw.close();
      return null;
    }
    if (version > importSchemaVersion) {
      throw ImportSchemaTooNew(found: version, supported: importSchemaVersion);
    }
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

// Looks at the 100-byte header before SQLite is asked to open the file. Bytes 18 and 19 are the
// file format's write and read version: 1 for a rollback journal, 2 for WAL. A WAL database
// opened even read-only can have its `-wal` and `-shm` files created beside it, which a viewer
// must not do, so either byte saying 2 refuses the file, and so does a header that is short or
// cannot be read. False means the file vanished since the look (nothing to open); a refusal is
// thrown as a code with no path.
bool _isRollbackJournal(File file) {
  final RandomAccessFile handle;
  try {
    handle = file.openSync();
  } on PathNotFoundException {
    return false;
  } on FileSystemException {
    throw const ImportReadFailed(causeType: 'Header');
  }
  try {
    final header = handle.readSync(_headerBytes);
    if (header.length < _headerBytes) {
      throw const ImportReadFailed(causeType: 'Header');
    }
    if (header[_writeVersion] == _walVersion ||
        header[_readVersion] == _walVersion) {
      throw const ImportReadFailed(causeType: 'WalMode');
    }
    return true;
  } on FileSystemException {
    throw const ImportReadFailed(causeType: 'Header');
  } finally {
    handle.closeSync();
  }
}

const _headerBytes = 100;
const _writeVersion = 18;
const _readVersion = 19;
const _walVersion = 2;

int _version(Database raw) {
  try {
    return raw.select('PRAGMA user_version').single.values.first! as int;
  } on SqliteException {
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
}

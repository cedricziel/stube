import 'dart:io';

import 'package:drift/native.dart';
import 'package:sqlite3/sqlite3.dart';

import 'import_database.dart' show importSchemaVersion;
import 'import_queue.dart';

/// The import queue's file name inside an account's durable folder
/// (`AccountDirectories.durableFor`), the one place the app and its tests look for it.
const importQueueFileName = 'import-queue.sqlite';

/// The import queue file of the account whose durable folder is [durable].
File importQueueFileFor(Directory durable) =>
    File('${durable.path}/$importQueueFileName');

/// Opens the queue at [file] for [scope], or null when there is no such file.
typedef OpenImportQueue = Future<ImportQueue?> Function(
  File file,
  AccountScope scope,
);

/// Opens the import queue that already exists at [file] for [scope]; the production
/// [OpenImportQueue].
///
/// **Never creates.** A path with no file is null, and no file, journal or folder appears;
/// the file is opened read-write without the create flag, so one that vanishes between the
/// check and the open is null too. Making a queue is the import's own business, never a
/// viewer's.
///
/// **Refuses before it opens as a queue.** The entry is looked at without following links:
/// a link, a folder or another entry that is not a plain file is [ImportReadFailed], and so
/// is a file that is not a SQLite database, has no queue tables or no pinned scope. A queue of
/// another account is [ImportScopeMismatch] and one written by a newer build is
/// [ImportSchemaTooNew]. All are read on the raw handle first. The queue's own open refuses a
/// foreign scope and a newer schema too, so those two checks are defence in depth: they keep
/// the queue's first query (and any migration it makes) off a file that is not this account's.
/// The other checks are not repeated there, so a foreign database is never made into a queue.
/// Every refusal is a code with no path or message.
///
/// **What it writes.** Nothing that changes a row of a queue of this account at the current
/// schema: opening reads the pinned scope back (the queue's own open attempts an
/// `INSERT OR IGNORE` that is a no-op for an existing file) and SQLite may roll back a
/// journal an interrupted write left. An older schema is migrated in place by the queue's own
/// open, as it would be by the import.
Future<ImportQueue?> openExistingImportQueue(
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
    raw.execute('PRAGMA busy_timeout = 50');
    _inspect(raw, scope);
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

// Reads, without writing, that [raw] is a queue of [scope] this build can open.
void _inspect(Database raw, AccountScope scope) {
  try {
    final version =
        raw.select('PRAGMA user_version').single.values.first! as int;
    if (version > importSchemaVersion) {
      throw ImportSchemaTooNew(found: version, supported: importSchemaVersion);
    }
    final pinned = raw.select('SELECT server, account FROM import_scope');
    if (version < 1 || pinned.length != 1) {
      throw const ImportReadFailed(causeType: 'NotAQueue');
    }
    if (pinned.single['server'] != scope.server ||
        pinned.single['account'] != scope.account) {
      throw const ImportScopeMismatch();
    }
  } on SqliteException {
    throw const ImportReadFailed(causeType: 'SqliteException');
  }
}

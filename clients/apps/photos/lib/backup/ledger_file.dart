import 'dart:io';

import 'package:drift/native.dart';
import 'package:sqlite3/sqlite3.dart';

import 'backup_ledger.dart';
import 'ledger_database.dart' show ledgerSchemaVersion;

/// There is no ledger file at the path: none was ever made, or it vanished while it was being
/// opened. Nothing was created.
final class BackupLedgerAbsent implements Exception {
  /// The file is not there.
  const BackupLedgerAbsent();

  @override
  String toString() => 'BackupLedgerAbsent';
}

/// Why a file at the ledger's path is not opened as a ledger.
enum BackupLedgerRefusal {
  /// A link, a folder or another entry that is not a plain file. A ledger is never followed
  /// through a link, so one cannot be pointed at a file outside the account's folder.
  notRegularFile,

  /// Not a SQLite database at all (damaged, truncated or someone else's file).
  malformed,

  /// A SQLite database that is not a ledger: no schema version, or no ledger tables. The file
  /// is not written to, so an empty or foreign database is never turned into a ledger here.
  notALedger,
}

/// A file at the ledger's path was refused, and left as it was.
final class BackupLedgerRefused implements Exception {
  /// [reason] names why; nothing else (no path) is carried, so it is safe to log.
  const BackupLedgerRefused(this.reason);

  /// Why.
  final BackupLedgerRefusal reason;

  @override
  String toString() => 'BackupLedgerRefused(${reason.name})';
}

/// How long a read or write waits for a lock another connection to the ledger holds, in
/// milliseconds, before it fails (and shows as an unreadable ledger).
const ledgerBusyTimeoutMs = 1000;

/// Opens the ledger that already exists at [file] for [scope], on SQLite through drift's native
/// executor. It is the production `OpenBackupLedger`.
///
/// **Never creates.** The file is opened read-write without the create flag, so a path with no
/// file, or one that vanishes between the check and the open, throws [BackupLedgerAbsent] and no
/// file, journal or folder appears. A new ledger is made by the code that enrols a device, never
/// by a read of the status.
///
/// **Refuses before it writes.** Throws [BackupLedgerRefused] for a link or a non-regular entry
/// (the entry is looked at without following links), for a file that is not a SQLite database,
/// and for a database that is not a ledger (schema version 0, or any of the `device`, `asset`
/// and `run` tables missing). A file written by a newer app is [LedgerSchemaTooNew] and a file
/// holding a device of another server or account is [LedgerScopeMismatch], both before any change:
/// the scope is read on the raw handle first, so an older foreign file is never migrated. All of these leave the file
/// untouched and the handle closed.
///
/// **What it does write.** A ledger it accepts is opened for reading and writing, because the
/// status screen's Retry failed writes: the retry marks failed rows pending again, and a run
/// that is still open is left alone. Opening an older ledger (schema 1) upgrades it in place to
/// the current schema (adds the nullable columns, keeps every row), and SQLite itself may
/// roll back a journal an interrupted write left. Neither is a new enrolment: no device is
/// registered and no row is added.
///
/// A concurrent writer (a backup run in the same file) makes this connection wait up to
/// [ledgerBusyTimeoutMs] for its lock. The check for a link is made once before the open, so a
/// swap in that instant is not caught; the account's folder is private to the app.
Future<BackupLedger> openExistingBackupLedger(
  File file,
  AccountScope scope,
) async {
  await _requireRegularFile(file.path);
  final Database raw;
  try {
    raw = sqlite3.open(file.path, mode: OpenMode.readWrite);
  } on SqliteException {
    // Gone since the check, or not openable: only the first is "absent".
    await _requireRegularFile(file.path);
    throw const BackupLedgerRefused(BackupLedgerRefusal.malformed);
  }
  try {
    _requireLedger(raw, scope);
    return await BackupLedger.open(NativeDatabase.opened(raw), scope);
  } on Object {
    // The ledger closes the executor on its own failure, which closes [raw]; a second close
    // of a closed handle is a no-op, and a failure before that point still releases it.
    try {
      raw.close();
    } on Object {
      // The original failure is the one to report.
    }
    rethrow;
  }
}

Future<void> _requireRegularFile(String path) async {
  switch (await FileSystemEntity.type(path, followLinks: false)) {
    case FileSystemEntityType.file:
      return;
    case FileSystemEntityType.notFound:
      throw const BackupLedgerAbsent();
    default:
      throw const BackupLedgerRefused(BackupLedgerRefusal.notRegularFile);
  }
}

/// Reads, without writing, that [raw] is a ledger of [scope] this build can open.
///
/// The scope is checked here, on the raw handle, because drift migrates an older file on its first
/// query: a file of another scope must be refused before that first query, not after it.
void _requireLedger(Database raw, AccountScope scope) {
  final int version;
  final int tables;
  try {
    // First, so every read below waits for a lock instead of failing at once.
    raw.execute('PRAGMA busy_timeout = $ledgerBusyTimeoutMs');
    version = raw.select('PRAGMA user_version').single.values.first! as int;
    tables =
        raw
                .select(
                  "SELECT count(*) FROM sqlite_master WHERE type = 'table' "
                  "AND name IN ('device', 'asset', 'run')",
                )
                .single
                .values
                .first!
            as int;
  } on SqliteException {
    throw const BackupLedgerRefused(BackupLedgerRefusal.malformed);
  }
  if (version > ledgerSchemaVersion) {
    throw LedgerSchemaTooNew(found: version, supported: ledgerSchemaVersion);
  }
  if (version < 1 || tables != 3) {
    throw const BackupLedgerRefused(BackupLedgerRefusal.notALedger);
  }
  final bool foreign;
  try {
    foreign = raw.select(
      'SELECT 1 FROM device WHERE server <> ? OR account <> ? LIMIT 1',
      [scope.server, scope.account],
    ).isNotEmpty;
  } on SqliteException {
    // A `device` table without the ledger's columns is not a ledger.
    throw const BackupLedgerRefused(BackupLedgerRefusal.notALedger);
  }
  if (foreign) throw const LedgerScopeMismatch();
}

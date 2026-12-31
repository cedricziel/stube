import 'dart:io';

import 'package:drift/native.dart';
import 'package:sqlite3/sqlite3.dart';

import 'backup_ledger.dart';
import 'ledger_database.dart' show ledgerSchemaVersion;
import 'ledger_isolate.dart';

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
  /// [reason] names why; with [sqliteCode], the only other thing carried, it is safe to log
  /// (no path, no SQLite message).
  const BackupLedgerRefused(this.reason, {this.sqliteCode});

  /// Why.
  final BackupLedgerRefusal reason;

  /// SQLite's primary result code that made it so, when SQLite said.
  final int? sqliteCode;

  @override
  String toString() =>
      'BackupLedgerRefused(${reason.name}${sqliteCode == null ? '' : ', sqlite $sqliteCode'})';
}

/// Another connection held the ledger's lock for the whole of the wait, so it could not be read.
/// The file is fine as far as is known and nothing was written; trying again later may work.
final class BackupLedgerBusy implements Exception {
  /// The lock outlasted the wait.
  const BackupLedgerBusy(this.sqliteCode);

  /// SQLite's primary result code, `5` (busy) or `6` (locked).
  final int sqliteCode;

  @override
  String toString() => 'BackupLedgerBusy(sqlite $sqliteCode)';
}

/// SQLite failed in a way that is neither a lock nor a damaged file (an I/O error, a permission
/// problem). Nothing is claimed about the file.
final class BackupLedgerUnreadable implements Exception {
  /// SQLite said [sqliteCode].
  const BackupLedgerUnreadable(this.sqliteCode);

  /// SQLite's primary result code.
  final int sqliteCode;

  @override
  String toString() => 'BackupLedgerUnreadable(sqlite $sqliteCode)';
}

/// How long opening waits for a lock another connection to the ledger holds before it gives up
/// with [BackupLedgerBusy].
const ledgerOpenPatience = Duration(seconds: 1);

/// How long one SQLite call may itself wait for a lock, in milliseconds. SQLite waits on the
/// ledger's isolate, which serves nothing else meanwhile, so this stays short; the longer wait is
/// made between calls.
const ledgerBusyTimeoutMs = 50;

/// Opens the ledger that already exists at [file] for [scope], on SQLite through drift's native
/// executor. It is the production `OpenBackupLedger`.
///
/// SQLite runs on an isolate of the ledger's own ([openLedgerOnItsIsolate]), never on the
/// caller's.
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
/// holding a device of another server or account is [LedgerScopeMismatch], both before any
/// change: the scope is read on the raw handle first, so an older foreign file is never
/// migrated. All of these leave the file untouched and the handle closed.
///
/// **Locks are not damage.** Another connection holding the ledger (a backup run writing) makes a
/// read fail with SQLite's busy or locked code. That is retried, with a pause between tries that
/// does not block the app, for up to [patience], and then is [BackupLedgerBusy], never "damaged".
/// Any other SQLite failure is [BackupLedgerUnreadable] with its code; only SQLite's "not a
/// database" and "corrupt" codes are [BackupLedgerRefusal.malformed].
///
/// **What it does write.** A ledger it accepts is opened for reading and writing, because the
/// status screen's Retry failed writes: the retry marks failed rows pending again, and a run
/// that is still open is left alone. Opening an older ledger (schema 1) upgrades it in place to
/// the current schema (adds the nullable columns, keeps every row), and SQLite itself may
/// roll back a journal an interrupted write left. Neither is a new enrolment: no device is
/// registered and no row is added.
///
/// The check for a link is made once before the open, so a swap in that instant is not caught;
/// the account's folder is private to the app.
Future<BackupLedger> openExistingBackupLedger(
  File file,
  AccountScope scope, {
  Duration patience = ledgerOpenPatience,
}) async {
  // Looked at here too, so that no isolate starts for an account without a ledger.
  await _requireRegularFile(file.path);
  return openLedgerOnItsIsolate(
    _existingExecutor(file.path, scope, patience),
    scope,
  );
}

// Made by a function of its own, so that the closure sent to the isolate holds these values only.
Future<LedgerExecutor> Function() _existingExecutor(
  String path,
  AccountScope scope,
  Duration patience,
) =>
    () => _checkedExecutor(path, scope, patience);

Future<LedgerExecutor> _checkedExecutor(
  String path,
  AccountScope scope,
  Duration patience,
) async {
  await _requireRegularFile(path);
  final Database raw;
  try {
    raw = sqlite3.open(path, mode: OpenMode.readWrite);
  } on SqliteException catch (e) {
    // Gone since the check, or not openable: only the first is "absent".
    await _requireRegularFile(path);
    throw BackupLedgerUnreadable(_primary(e));
  }
  try {
    _setBusyTimeout(raw);
    await _requireLedger(raw, scope, patience);
    // Closing the executor closes [raw]; a second close of a closed handle is a no-op, and a
    // ledger refused before its first query still releases it.
    return (executor: NativeDatabase.opened(raw), dispose: raw.close);
  } on Object {
    try {
      raw.close();
    } on Object {
      // The original failure is the one to report.
    }
    rethrow;
  }
}

/// Opens the ledger at [file] for [scope], making it first when there is none: the one place a
/// ledger file is created, used by the code that enrols a device and by nothing that only reads
/// the status ([openExistingBackupLedger] never creates).
///
/// A file that is already there is opened exactly as [openExistingBackupLedger] opens it (and
/// refused the same ways); a link or another entry that is not a plain file is
/// [BackupLedgerRefused] and never followed. The folder must exist.
Future<BackupLedger> createBackupLedger(File file, AccountScope scope) async {
  switch (await FileSystemEntity.type(file.path, followLinks: false)) {
    case FileSystemEntityType.notFound:
      return openLedgerOnItsIsolate(_newExecutor(file.path), scope);
    case FileSystemEntityType.file:
      return openExistingBackupLedger(file, scope);
    default:
      throw const BackupLedgerRefused(BackupLedgerRefusal.notRegularFile);
  }
}

Future<LedgerExecutor> Function() _newExecutor(String path) =>
    () async => (
      executor: NativeDatabase(File(path), setup: _setBusyTimeout),
      dispose: null,
    );

void _setBusyTimeout(Database raw) =>
    raw.execute('PRAGMA busy_timeout = $ledgerBusyTimeoutMs');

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

/// SQLite's primary result code: the low byte of the extended one.
int _primary(SqliteException e) => e.extendedResultCode & 0xff;

bool _isLock(int code) => code == 5 || code == 6;

/// Checks that [raw] is a ledger of [scope] this build can open, retrying while the file is
/// locked by another connection, for at most [patience].
Future<void> _requireLedger(
  Database raw,
  AccountScope scope,
  Duration patience,
) async {
  final clock = Stopwatch()..start();
  var pause = const Duration(milliseconds: 10);
  while (true) {
    try {
      _inspect(raw, scope);
      return;
    } on SqliteException catch (e) {
      final code = _primary(e);
      if (!_isLock(code)) {
        throw switch (code) {
          // SQLITE_CORRUPT, SQLITE_NOTADB: the bytes are not a database.
          11 || 26 => BackupLedgerRefused(
            BackupLedgerRefusal.malformed,
            sqliteCode: code,
          ),
          _ => BackupLedgerUnreadable(code),
        };
      }
      if (clock.elapsed + pause > patience) throw BackupLedgerBusy(code);
      await Future<void>.delayed(pause);
      pause = pause * 2 > const Duration(milliseconds: 200)
          ? const Duration(milliseconds: 200)
          : pause * 2;
    }
  }
}

/// Reads, without writing, that [raw] is a ledger of [scope] this build can open.
///
/// The scope is checked here, on the raw handle, because drift migrates an older file on its
/// first query: a file of another scope must be refused before that first query, not after it.
/// A SQLite failure is left to the caller to classify.
void _inspect(Database raw, AccountScope scope) {
  final version = raw.select('PRAGMA user_version').single.values.first! as int;
  final tables =
      raw
              .select(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' "
                "AND name IN ('device', 'asset', 'run')",
              )
              .single
              .values
              .first!
          as int;
  if (version > ledgerSchemaVersion) {
    throw LedgerSchemaTooNew(found: version, supported: ledgerSchemaVersion);
  }
  if (version < 1 || tables != 3) {
    throw const BackupLedgerRefused(BackupLedgerRefusal.notALedger);
  }
  final ResultSet foreign;
  try {
    foreign = raw.select(
      'SELECT 1 FROM device WHERE server <> ? OR account <> ? LIMIT 1',
      [scope.server, scope.account],
    );
  } on SqliteException catch (e) {
    // SQLITE_ERROR: a `device` table without the ledger's columns is not a ledger. Anything
    // else (a lock, an I/O error) is for the caller to classify.
    if (_primary(e) != 1) rethrow;
    throw const BackupLedgerRefused(BackupLedgerRefusal.notALedger);
  }
  if (foreign.isNotEmpty) throw const LedgerScopeMismatch();
}

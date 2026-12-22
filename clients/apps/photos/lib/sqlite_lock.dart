import 'package:sqlite3/sqlite3.dart';

/// An exclusive lock on one file, held as a SQLite `BEGIN EXCLUSIVE` transaction on a database
/// that holds no data. SQLite arbitrates between connections of one process (two Flutter engines
/// share an app process) as well as between processes, which a POSIX file lock does not: it
/// belongs to the process, and closing any handle to the file drops it.
///
/// A holder that dies gives the lock up: SQLite rolls the transaction back, and the file lock goes
/// with the connection or the process. The lock is not re-entrant: a second [tryTake] on the same
/// path from the same isolate is refused like any other, so a caller that needs sharing keeps its
/// own count (see `ImportOwner`).
final class SqliteLock {
  SqliteLock._(this._database);

  final Database _database;
  bool _released = false;

  /// Takes the lock on [path] (the file is made when it is not there; its folder must exist),
  /// waiting at most [wait] for another holder. Null when another holder has it. Throws when the
  /// file cannot be used at all, so a caller never mistakes that for a free lock.
  static SqliteLock? tryTake(
    String path, {
    Duration wait = const Duration(milliseconds: 100),
  }) {
    final database = sqlite3.open(path);
    try {
      database.execute('PRAGMA busy_timeout = ${wait.inMilliseconds}');
      database.execute('BEGIN EXCLUSIVE');
    } on SqliteException catch (e) {
      database.close();
      // SQLITE_BUSY and SQLITE_LOCKED: somebody else holds it.
      if (e.resultCode == 5 || e.resultCode == 6) return null;
      rethrow;
    } on Object {
      database.close();
      rethrow;
    }
    return SqliteLock._(database);
  }

  /// Gives the lock up; calling it again does nothing.
  void release() {
    if (_released) return;
    _released = true;
    try {
      _database.execute('ROLLBACK');
    } on Object {
      // Closing the connection ends the transaction as well.
    }
    _database.close();
  }
}

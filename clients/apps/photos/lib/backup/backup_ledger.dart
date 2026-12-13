import 'package:drift/drift.dart';

import 'account_scope.dart';
import 'ledger_database.dart';
import 'ledger_errors.dart';

export 'account_scope.dart';
export 'ledger_database.dart' show AssetRow, DeviceRow, RunRow, ledgerStatuses;
export 'ledger_errors.dart';

/// The device's record of what is backed up (mobile-apps D6), for one
/// [AccountScope].
///
/// The caller supplies the [QueryExecutor] and so chooses the file, normally
/// inside the account's own folder; wiring that path is the app's job. A ledger
/// never answers for another account: a device row must match [scope], and
/// there is no query across scopes.
final class BackupLedger {
  BackupLedger._(this.scope, this._db);

  /// The server and account this ledger answers for.
  final AccountScope scope;
  final LedgerDatabase _db;

  /// Opens (creating on first use) the ledger on [executor].
  ///
  /// Throws [LedgerSchemaTooNew] when the file was written by a newer app and
  /// [LedgerScopeMismatch] when it already holds a device of another scope.
  /// The executor is closed on failure and the file is left untouched.
  static Future<BackupLedger> open(
    QueryExecutor executor,
    AccountScope scope,
  ) async {
    final db = LedgerDatabase(executor);
    try {
      final foreign =
          await (db.select(db.devices)
                ..where(
                  (d) =>
                      d.server.equals(scope.server).not() |
                      d.account.equals(scope.account).not(),
                )
                ..limit(1))
              .getSingleOrNull();
      if (foreign != null) {
        throw LedgerScopeMismatch(
          expected: scope,
          actual: AccountScope(
            server: foreign.server,
            account: foreign.account,
          ),
        );
      }
    } on Object {
      await db.close();
      rethrow;
    }
    return BackupLedger._(scope, db);
  }

  /// The underlying database, for sibling ledger code and tests.
  LedgerDatabase get database => _db;

  /// Records a device of [owner]; refuses one of another server or account.
  Future<DeviceRow> registerDevice({
    required String id,
    required AccountScope owner,
    required String household,
    required String name,
    required DateTime createdAt,
    String? rootFolderId,
  }) async {
    if (owner != scope) {
      throw LedgerScopeMismatch(expected: scope, actual: owner);
    }
    final row = DevicesCompanion.insert(
      id: id,
      server: owner.server,
      account: owner.account,
      household: household,
      name: name,
      rootFolderId: Value(rootFolderId),
      createdAt: createdAt.toUtc().millisecondsSinceEpoch,
    );
    await _db.into(_db.devices).insert(row);
    return (_db.select(_db.devices)..where((d) => d.id.equals(id))).getSingle();
  }

  /// Every device of this ledger's scope, oldest first.
  Future<List<DeviceRow>> devices() => (_db.select(
    _db.devices,
  )..orderBy([(d) => OrderingTerm.asc(d.createdAt)])).get();

  /// Closes the database.
  Future<void> close() => _db.close();
}

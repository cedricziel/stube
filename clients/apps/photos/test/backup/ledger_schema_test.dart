import 'package:drift/drift.dart';
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:sqlite3/sqlite3.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _other = AccountScope(server: 'https://home.example', account: 'grace');

Future<List<Map<String, Object?>>> _select(BackupLedger l, String sql) async =>
    (await l.database.customSelect(sql).get()).map((r) => r.data).toList();

Future<List<String>> _columns(BackupLedger l, String table) async => [
  for (final r in await _select(l, 'PRAGMA table_info($table)'))
    r['name']! as String,
];

void main() {
  // Each test opens its own in-memory executors; the shared-executor warning
  // does not apply.
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
  });
  tearDown(() => ledger.close());

  test('schema_v1_creates_device_asset_run', () async {
    final tables = await _select(
      ledger,
      "SELECT name FROM sqlite_master WHERE type = 'table' "
      "AND name NOT LIKE 'sqlite_%' ORDER BY name",
    );
    expect([for (final t in tables) t['name']], ['asset', 'device', 'run']);
    expect(
      (await _select(ledger, 'PRAGMA user_version')).single['user_version'],
      1,
    );
    expect(await _columns(ledger, 'device'), [
      'id', 'server', 'account', 'household', 'name', 'root_folder_id',
      'created_at', //
    ]);
    expect(await _columns(ledger, 'asset'), [
      'local_id', 'resource', 'device_id', 'modified_at', 'size', 'blake3',
      'status', 'attempts', 'last_problem', 'upload_url', 'idem_key',
      'file_id', 'file_name', 'taken_at', //
    ]);
    expect(await _columns(ledger, 'run'), [
      'id', 'started_at', 'ended_at', 'trigger', 'uploaded', 'skipped',
      'failed', 'bytes', 'stop_reason', //
    ]);
    final primaryKeys = await _select(
      ledger,
      'SELECT m.name AS t, p.name AS c, p.pk AS pk FROM sqlite_master m, '
      "pragma_table_info(m.name) p WHERE m.type = 'table' AND p.pk > 0 "
      'ORDER BY m.name, p.pk',
    );
    expect(
      [for (final p in primaryKeys) '${p['t']}.${p['c']}'],
      [
        'asset.device_id', 'asset.local_id', 'asset.resource',
        'device.id', 'run.id', //
      ],
    );
  });

  test('status_check_rejects_unknown_values', () async {
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: DateTime.utc(2026, 1, 1),
    );
    Future<void> insert(String status) => ledger.database.customStatement(
      'INSERT INTO asset (local_id, resource, device_id, modified_at, status) '
      "VALUES ('a-$status', 'photo', 'dev-1', 1, '$status')",
    );
    for (final status in ledgerStatuses) {
      await insert(status);
    }
    await expectLater(insert('queued'), throwsA(isA<SqliteException>()));
    await expectLater(insert(''), throwsA(isA<SqliteException>()));
    final rows = await _select(ledger, 'SELECT count(*) AS n FROM asset');
    expect(rows.single['n'], ledgerStatuses.length);
  });

  test('newer_ledger_schema_is_refused', () async {
    final raw = sqlite3.openInMemory()..execute('PRAGMA user_version = 2');
    await expectLater(
      BackupLedger.open(
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
        _scope,
      ),
      throwsA(
        isA<LedgerSchemaTooNew>()
            .having((e) => e.found, 'found', 2)
            .having((e) => e.supported, 'supported', 1),
      ),
    );
    // No silent reset: the newer file keeps its version and stays empty of ours.
    expect(raw.select('PRAGMA user_version').single['user_version'], 2);
    expect(
      raw.select("SELECT name FROM sqlite_master WHERE type = 'table'"),
      isEmpty,
    );
    raw.close();
  });

  test('device_for_another_account_is_refused', () async {
    await expectLater(
      ledger.registerDevice(
        id: 'dev-x',
        owner: _other,
        household: 'h1',
        name: 'Pixel',
        createdAt: DateTime.utc(2026, 1, 1),
      ),
      throwsA(
        isA<LedgerScopeMismatch>()
            .having((e) => e.expected, 'expected', _scope)
            .having((e) => e.actual, 'actual', _other),
      ),
    );
    await expectLater(
      ledger.registerDevice(
        id: 'dev-y',
        owner: const AccountScope(
          server: 'https://other.example',
          account: 'ada',
        ),
        household: 'h1',
        name: 'Pixel',
        createdAt: DateTime.utc(2026, 1, 1),
      ),
      throwsA(isA<LedgerScopeMismatch>()),
    );
    expect(await ledger.devices(), isEmpty);
  });

  test('a_file_holding_another_accounts_device_is_refused_on_open', () async {
    final raw = sqlite3.openInMemory();
    final first = await BackupLedger.open(
      NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
      _scope,
    );
    await first.database.customStatement(
      "INSERT INTO device VALUES ('dev-2','https://home.example','grace',"
      "'h1','Pixel',NULL,2)",
    );
    await first.close();
    await expectLater(
      BackupLedger.open(
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
        _scope,
      ),
      throwsA(isA<LedgerScopeMismatch>()),
    );
    raw.close();
  });
}

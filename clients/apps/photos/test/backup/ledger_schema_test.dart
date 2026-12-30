import 'dart:io';

import 'package:drift/drift.dart' hide isNull;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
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

  test('schema_v4_creates_device_asset_run', () async {
    final tables = await _select(
      ledger,
      "SELECT name FROM sqlite_master WHERE type = 'table' "
      "AND name NOT LIKE 'sqlite_%' ORDER BY name",
    );
    expect([for (final t in tables) t['name']], ['asset', 'device', 'run']);
    expect(
      (await _select(ledger, 'PRAGMA user_version')).single['user_version'],
      4,
    );
    expect(await _columns(ledger, 'device'), [
      'id', 'server', 'account', 'household', 'name', 'root_folder_id',
      'created_at', 'storage_scope', 'storage_recheck_at', //
    ]);
    expect(await _columns(ledger, 'asset'), [
      'local_id', 'resource', 'device_id', 'modified_at', 'size', 'blake3',
      'status', 'attempts', 'last_problem', 'upload_url', 'idem_key',
      'upload_blake3',
      'upload_size',
      'file_id',
      'file_name',
      'file_blake3',
      'file_size',
      'taken_at',
      'retry_not_before',
      'shared_album_ids', 'original_only', //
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

  group('upgrading a version 1 file', () {
    // The version 1 tables exactly as that build created them.
    const v1 = [
      'CREATE TABLE "device" ("id" TEXT NOT NULL, "server" TEXT NOT NULL, '
          '"account" TEXT NOT NULL, "household" TEXT NOT NULL, "name" TEXT NOT NULL, '
          '"root_folder_id" TEXT NULL, "created_at" INTEGER NOT NULL, PRIMARY KEY ("id"))',
      'CREATE TABLE "asset" ("local_id" TEXT NOT NULL, "resource" TEXT NOT NULL, '
          '"device_id" TEXT NOT NULL, "modified_at" INTEGER NOT NULL, "size" INTEGER NULL, '
          '"blake3" TEXT NULL, "status" TEXT NOT NULL CHECK (status IN (\'pending\', '
          '\'hashing\', \'uploading\', \'linking\', \'done\', \'skipped\', \'failed\')), '
          '"attempts" INTEGER NOT NULL DEFAULT 0, "last_problem" TEXT NULL, '
          '"upload_url" TEXT NULL, "idem_key" TEXT NULL, "upload_blake3" TEXT NULL, '
          '"upload_size" INTEGER NULL, "file_id" TEXT NULL, "file_name" TEXT NULL, '
          '"file_blake3" TEXT NULL, "file_size" INTEGER NULL, "taken_at" INTEGER NULL, '
          'PRIMARY KEY ("device_id", "local_id", "resource"))',
      'CREATE TABLE "run" ("id" INTEGER NOT NULL, "started_at" INTEGER NULL, '
          '"ended_at" INTEGER NULL, "trigger" TEXT NULL, "uploaded" INTEGER NULL, '
          '"skipped" INTEGER NULL, "failed" INTEGER NULL, "bytes" INTEGER NULL, '
          '"stop_reason" TEXT NULL, PRIMARY KEY ("id"))',
    ];

    Database v1File(String path) {
      final raw = sqlite3.open(path);
      for (final ddl in v1) {
        raw.execute(ddl);
      }
      raw.execute(
        "INSERT INTO device VALUES ('dev-1','https://home.example','ada','h1',"
        "'Pixel','stube:files:folder:0190a000-0000-7000-8000-000000000001',5)",
      );
      raw.execute(
        'INSERT INTO asset VALUES '
        "('a','photo','dev-1',10,42,'aa','uploading',1,'rate-limited',"
        "'/api/v1/uploads/x','key-1','aa',42,NULL,NULL,NULL,NULL,7),"
        "('b','photo','dev-1',11,9,'bb','done',0,NULL,NULL,NULL,NULL,NULL,"
        "'stube:files:file:1','B.jpg','bb',9,8),"
        "('c','video','dev-1',12,NULL,NULL,'pending',0,NULL,NULL,NULL,NULL,NULL,"
        'NULL,NULL,NULL,NULL,NULL)',
      );
      raw.execute(
        "INSERT INTO run VALUES (1,100,200,'explicit',3,1,0,900,'offline')",
      );
      raw.execute('PRAGMA user_version = 1');
      return raw;
    }

    late Directory dir;
    setUp(() => dir = Directory.systemTemp.createTempSync('ledger_v1'));
    tearDown(() => dir.deleteSync(recursive: true));

    test('keeps_every_row_and_starts_the_new_columns_empty', () async {
      final path = '${dir.path}/ledger.sqlite';
      v1File(path).close();

      final upgraded = await BackupLedger.open(
        NativeDatabase(File(path)),
        _scope,
      );
      addTearDown(upgraded.close);

      expect(
        (await _select(upgraded, 'PRAGMA user_version')).single['user_version'],
        4,
      );
      final device = (await upgraded.devices()).single;
      expect(device.name, 'Pixel');
      expect(device.rootFolderId, endsWith('000000000001'));
      expect((device.storageScope, device.storageRecheckAt), (null, null));
      final rows = await _select(
        upgraded,
        'SELECT local_id, status, attempts, last_problem, upload_url, idem_key, '
        'file_id, file_name, taken_at, retry_not_before FROM asset ORDER BY local_id',
      );
      expect([for (final r in rows) r['local_id']], ['a', 'b', 'c']);
      expect(rows[0]['status'], 'uploading');
      expect(rows[0]['upload_url'], '/api/v1/uploads/x');
      expect(rows[0]['last_problem'], 'rate-limited');
      expect(rows[0]['taken_at'], 7);
      expect(rows[1]['file_id'], 'stube:files:file:1');
      expect([for (final r in rows) r['retry_not_before']], [null, null, null]);
      expect((await upgraded.run(1))!.stopReason, 'offline');
      expect(await upgraded.storagePause('dev-1'), isNull);
    });

    test('an_upgrade_that_fails_changes_nothing_in_the_file', () async {
      final path = '${dir.path}/ledger.sqlite';
      final raw = sqlite3.open(path)
        ..execute(v1[0]) // device
        ..execute(v1[2]) // run, but no asset table to extend
        ..execute(
          "INSERT INTO device VALUES ('dev-1','https://home.example','ada','h1',"
          "'Pixel',NULL,5)",
        )
        ..execute('PRAGMA user_version = 1');
      raw.close();

      await expectLater(
        BackupLedger.open(NativeDatabase(File(path)), _scope),
        throwsA(isA<LedgerReadFailed>()),
      );

      final after = sqlite3.open(path);
      expect(after.select('PRAGMA user_version').single['user_version'], 1);
      expect(
        [for (final c in after.select('PRAGMA table_info(device)')) c['name']],
        isNot(contains('storage_scope')),
        reason: 'the first column added was rolled back with the rest',
      );
      expect(after.select('SELECT id FROM device').single['id'], 'dev-1');
      after.close();
    });

    test('a_file_left_half_upgraded_by_an_older_attempt_is_finished', () async {
      final path = '${dir.path}/ledger.sqlite';
      final raw = v1File(path)
        ..execute('ALTER TABLE device ADD COLUMN storage_scope TEXT NULL');
      raw.close();

      final upgraded = await BackupLedger.open(
        NativeDatabase(File(path)),
        _scope,
      );
      addTearDown(upgraded.close);

      expect(
        (await _select(upgraded, 'PRAGMA user_version')).single['user_version'],
        4,
      );
      expect(
        await _columns(upgraded, 'device'),
        contains('storage_recheck_at'),
      );
      expect(
        await _columns(upgraded, 'asset'),
        containsAll(['retry_not_before', 'original_only']),
      );
      expect((await upgraded.devices()).single.name, 'Pixel');
    });

    test(
      'the_upgraded_file_takes_waits_and_pauses_and_reopens_as_it_was',
      () async {
        final path = '${dir.path}/ledger.sqlite';
        v1File(path).close();
        final first = await BackupLedger.open(
          NativeDatabase(File(path)),
          _scope,
        );
        const key = AssetKey(
          deviceId: 'dev-1',
          localId: 'a',
          resource: 'photo',
        );
        final row = (await first.asset(key))!;
        final until = DateTime.utc(2026, 5, 1, 12);
        await first.markLinking(key); // needs a hash: the row has one
        // A wait on a `linking` row of the upgraded file.
        expect(
          await first.deferItem(key, until, ifGeneration: row.generation!),
          isTrue,
        );
        await first.pauseForStorage(
          'dev-1',
          StorageScope.household,
          recheckAt: until,
        );
        await first.close();

        final again = await BackupLedger.open(
          NativeDatabase(File(path)),
          _scope,
        );
        addTearDown(again.close);

        expect(
          (await _select(again, 'PRAGMA user_version')).single['user_version'],
          4,
        );
        expect(
          (await again.asset(key))!.retryNotBefore,
          until.millisecondsSinceEpoch,
        );
        final pause = (await again.storagePause('dev-1'))!;
        expect((pause.scope, pause.recheckAt), (StorageScope.household, until));
      },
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
    final raw = sqlite3.openInMemory()..execute('PRAGMA user_version = 5');
    await expectLater(
      BackupLedger.open(
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
        _scope,
      ),
      throwsA(
        isA<LedgerSchemaTooNew>()
            .having((e) => e.found, 'found', 5)
            .having((e) => e.supported, 'supported', 4),
      ),
    );
    // No silent reset: the newer file keeps its version and stays empty of ours.
    expect(raw.select('PRAGMA user_version').single['user_version'], 5);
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
      throwsA(isA<LedgerScopeMismatch>()),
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
      'INSERT INTO device (id, server, account, household, name, created_at) '
      "VALUES ('dev-2','https://home.example','grace','h1','Pixel',2)",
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

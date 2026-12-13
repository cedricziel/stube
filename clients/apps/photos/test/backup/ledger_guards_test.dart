import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:sqlite3/sqlite3.dart';

// Sentinels no error text may repeat.
const _server = 'https://sentinel-server.example';
const _account = 'sentinel-account';
const _device = 'sentinel-device';
const _local = 'sentinel-local-id';
const _scope = AccountScope(server: _server, account: _account);
const _other = AccountScope(server: _server, account: 'other-account');
const _key = AssetKey(deviceId: _device, localId: _local, resource: 'photo');
final _t0 = DateTime.utc(2026, 3, 1);

ScannedResource _scanned() =>
    ScannedResource(localId: _local, resource: 'photo', modifiedAt: _t0);

Future<void> _register(BackupLedger l) => l.registerDevice(
  id: _device,
  owner: _scope,
  household: 'h1',
  name: 'iPhone',
  createdAt: _t0,
);

Future<int> _assetCount(BackupLedger l) async =>
    (await l.database
                .customSelect('SELECT count(*) AS n FROM asset')
                .getSingle())
            .data['n']!
        as int;

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  test('asset_write_for_an_unknown_device_is_refused', () async {
    final ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    addTearDown(ledger.close);
    await expectLater(
      ledger.recordScan(_device, [_scanned()]),
      throwsA(isA<LedgerUnknownDevice>()),
    );
    await expectLater(
      ledger.markHashing(_key),
      throwsA(isA<LedgerUnknownDevice>()),
    );
    await expectLater(
      ledger.recordFailure(_key, problem: 'read-failed'),
      throwsA(isA<LedgerUnknownDevice>()),
    );
    expect(await _assetCount(ledger), 0);
  });

  test('asset_write_after_reopen_uses_the_same_guard', () async {
    final raw = sqlite3.openInMemory();
    NativeDatabase executor() =>
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false);
    final first = await BackupLedger.open(executor(), _scope);
    await _register(first);
    await first.recordScan(_device, [_scanned()]);
    await first.close();

    final reopened = await BackupLedger.open(executor(), _scope);
    addTearDown(() async {
      await reopened.close();
      raw.close();
    });
    await expectLater(
      reopened.recordScan('another-device', [_scanned()]),
      throwsA(isA<LedgerUnknownDevice>()),
    );
    await reopened.markHashing(_key);
    expect((await reopened.asset(_key))!.status, 'hashing');
    expect(await _assetCount(reopened), 1);
  });

  test('reopening_a_ledger_of_another_account_is_refused', () async {
    final raw = sqlite3.openInMemory();
    NativeDatabase executor() =>
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false);
    final first = await BackupLedger.open(executor(), _scope);
    await _register(first);
    await first.close();

    await expectLater(
      BackupLedger.open(executor(), _other),
      throwsA(isA<LedgerScopeMismatch>()),
    );
    raw.close();
  });

  test('reopening_a_ledger_of_the_same_account_keeps_its_devices', () async {
    final raw = sqlite3.openInMemory();
    NativeDatabase executor() =>
        NativeDatabase.opened(raw, closeUnderlyingOnClose: false);
    final first = await BackupLedger.open(executor(), _scope);
    await _register(first);
    await first.close();

    final reopened = await BackupLedger.open(executor(), _scope);
    addTearDown(() async {
      await reopened.close();
      raw.close();
    });
    expect([for (final d in await reopened.devices()) d.id], [_device]);
  });

  test('ledger_errors_name_no_server_account_or_device', () async {
    final ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    addTearDown(ledger.close);
    await _register(ledger);
    await ledger.recordScan(_device, [_scanned()]);

    Future<Object> thrown(Future<Object?> Function() run) async {
      try {
        await run();
      } on Object catch (e) {
        return e;
      }
      throw StateError('expected a refusal');
    }

    final raw = sqlite3.openInMemory()..execute('PRAGMA user_version = 2');
    final errors = <Object>[
      await thrown(
        () => ledger.registerDevice(
          id: 'x',
          owner: _other,
          household: 'h1',
          name: 'n',
          createdAt: _t0,
        ),
      ),
      await thrown(() => ledger.recordScan('missing-$_device', [_scanned()])),
      await thrown(
        () => ledger.markHashing(
          const AssetKey(
            deviceId: _device,
            localId: 'x$_local',
            resource: 'photo',
          ),
        ),
      ),
      await thrown(() => ledger.markDone(_key, fileId: 'f', fileName: 'n')),
      await thrown(
        () => ledger.recordFailure(_key, problem: '$_server $_account'),
      ),
      await thrown(
        () => BackupLedger.open(
          NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
          _scope,
        ),
      ),
    ];
    raw.close();
    final text = [
      ...errors.map((e) => e.toString()),
      _scope.toString(),
      _key.toString(),
    ].join('\n');

    expect(errors.whereType<LedgerException>(), hasLength(5));
    for (final sentinel in [
      _server,
      _account,
      _device,
      _local,
      'other-account',
    ]) {
      expect(text, isNot(contains(sentinel)), reason: sentinel);
    }
  });
}

import 'package:drift/drift.dart' show LazyDatabase, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:sqlite3/sqlite3.dart';

const _server = 'https://sentinel-server.example';
const _account = 'sentinel-account';
const _device = 'sentinel-device';
const _household = 'sentinel-household';
const _name = 'sentinel-name';
const _scope = AccountScope(server: _server, account: _account);
final _t0 = DateTime.utc(2026, 3, 1);
const _sentinels = [_server, _account, _device, _household, _name];

void _expectNoSentinel(Object? error) {
  final text = '$error';
  for (final s in _sentinels) {
    expect(text, isNot(contains(s)), reason: s);
  }
}

Future<Object?> _thrown(Future<Object?> Function() run) async {
  try {
    await run();
  } on Object catch (e) {
    return e;
  }
  return null;
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  test('opening_a_broken_ledger_names_no_identifier', () async {
    // The driver fails with a message that carries identifiers.
    final raw = sqlite3.openInMemory();
    final thrown = await _thrown(
      () => BackupLedger.open(
        LazyDatabase(
          () async => NativeDatabase.opened(
            raw,
            setup: (_) => throw FormatException('$_server $_account'),
          ),
        ),
        _scope,
      ),
    );
    expect(thrown, isA<LedgerReadFailed>());
    _expectNoSentinel(thrown);

    // The scope query fails on a file whose device table is gone; the executor
    // is closed on that path too.
    final broken = sqlite3.openInMemory()..execute('PRAGMA user_version = 1');
    final failed = await _thrown(
      () => BackupLedger.open(NativeDatabase.opened(broken), _scope),
    );
    expect(failed, isA<LedgerReadFailed>());
    _expectNoSentinel(failed);
    expect(() => broken.select('SELECT 1'), throwsA(anything));
  });

  test('registering_a_device_on_a_broken_ledger_names_no_identifier', () async {
    final raw = sqlite3.openInMemory();
    final ledger = await BackupLedger.open(
      NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
      _scope,
    );
    addTearDown(() async {
      await ledger.close();
      raw.close();
    });
    Future<Object?> register() => ledger.registerDevice(
      id: _device,
      owner: _scope,
      household: _household,
      name: _name,
      createdAt: _t0,
    );

    // The insert succeeds but the read-back finds nothing: no half-state stays.
    raw.execute(
      'CREATE TRIGGER vanish AFTER INSERT ON device '
      'BEGIN DELETE FROM device WHERE id = new.id; END',
    );
    final readBack = await _thrown(register);
    expect(readBack, isA<LedgerWriteFailed>());
    _expectNoSentinel(readBack);

    // The insert itself fails.
    raw.execute('DROP TRIGGER vanish');
    raw.execute(
      'CREATE TRIGGER refuse BEFORE INSERT ON device '
      "BEGIN SELECT RAISE(ABORT, 'refused $_device $_server'); END",
    );
    final insert = await _thrown(register);
    expect(insert, isA<LedgerWriteFailed>());
    _expectNoSentinel(insert);
    expect(raw.select('SELECT count(*) AS n FROM device').single['n'], 0);
  });

  test('driver_failures_expose_only_the_cause_type', () async {
    final raw = sqlite3.openInMemory();
    final ledger = await BackupLedger.open(
      NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
      _scope,
    );
    addTearDown(() async {
      await ledger.close();
      raw.close();
    });
    await ledger.registerDevice(
      id: 'dev-ok',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    raw.execute(
      'CREATE TRIGGER refuse BEFORE INSERT ON device '
      "BEGIN SELECT RAISE(ABORT, 'refused $_device $_server'); END",
    );

    final write = await _thrown(
      () => ledger.registerDevice(
        id: _device,
        owner: _scope,
        household: _household,
        name: _name,
        createdAt: _t0,
      ),
    );
    expect(write, isA<LedgerWriteFailed>());
    expect((write! as LedgerWriteFailed).causeType, 'SqliteException');
    _expectNoSentinel(write);

    raw.execute('DROP TABLE asset');
    final read = await _thrown(
      () => ledger.asset(
        const AssetKey(deviceId: 'dev-ok', localId: 'x', resource: 'photo'),
      ),
    );
    expect(read, isA<LedgerReadFailed>());
    expect((read! as LedgerReadFailed).causeType, isNotEmpty);
    expect('$read', 'LedgerReadFailed');
    _expectNoSentinel(read);
  });
}

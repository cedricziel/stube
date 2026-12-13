import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';

const _server = 'https://sentinel-server.example';
const _account = 'sentinel-account';
const _device = 'sentinel-device';
const _scope = AccountScope(server: _server, account: _account);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  test('duplicate_device_insert_names_no_identifier', () async {
    final ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    addTearDown(ledger.close);
    Future<void> register() => ledger.registerDevice(
      id: _device,
      owner: _scope,
      household: 'sentinel-household',
      name: 'sentinel-name',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    await register();

    Object? thrown;
    try {
      await register();
    } on Object catch (e) {
      thrown = e;
    }

    expect(thrown, isA<LedgerWriteFailed>());
    final text = thrown.toString();
    for (final sentinel in [
      _server,
      _account,
      _device,
      'sentinel-household',
      'sentinel-name',
    ]) {
      expect(text, isNot(contains(sentinel)), reason: sentinel);
    }
    expect(await ledger.devices(), hasLength(1));
  });
}

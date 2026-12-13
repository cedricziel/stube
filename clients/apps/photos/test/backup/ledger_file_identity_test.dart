import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _key = AssetKey(deviceId: 'dev-1', localId: 'IMG_1', resource: 'photo');
final _t0 = DateTime.utc(2026, 3, 1);
final _t1 = DateTime.utc(2026, 3, 2);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _other =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  test('file_blake3_set_at_done_and_kept_on_modification', () async {
    final ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    addTearDown(ledger.close);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    ScannedResource scanned(DateTime at) =>
        ScannedResource(localId: 'IMG_1', resource: 'photo', modifiedAt: at);
    await ledger.recordScan('dev-1', [scanned(_t0)]);
    expect((await ledger.asset(_key))!.fileBlake3, isNull);

    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);
    await ledger.markDone(_key, fileId: 'f1', fileName: 'IMG_1.HEIC');
    var row = (await ledger.asset(_key))!;
    expect((row.fileBlake3, row.fileSize), (_hash, 42));

    // A modification, a new hash of other content, and a failed retry all keep
    // the identity of the content that was linked.
    await ledger.recordScan('dev-1', [scanned(_t1)]);
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _other, size: 7);
    await ledger.recordFailure(_key, problem: 'network-lost');
    row = (await ledger.asset(_key))!;
    expect((row.fileId, row.fileName), ('f1', 'IMG_1.HEIC'));
    expect((row.fileBlake3, row.fileSize), (_hash, 42));
    expect((row.blake3, row.size), (_other, 7));

    // Linking the edited copy replaces the identity with the new content.
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _other, size: 7);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);
    await ledger.markDone(_key, fileId: 'f2', fileName: 'IMG_1 (edited).HEIC');
    row = (await ledger.asset(_key))!;
    expect((row.fileBlake3, row.fileSize), (_other, 7));
  });
}

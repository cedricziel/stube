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

ScannedResource _scanned(DateTime at) =>
    ScannedResource(localId: 'IMG_1', resource: 'photo', modifiedAt: at);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [_scanned(_t0)]);
  });
  tearDown(() => ledger.close());

  Future<void> backUp() async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);
    await ledger.markDone(_key, fileId: 'f1', fileName: 'IMG_1.HEIC');
  }

  /// Backed up, then modified and hashed again to [blake3] and [size].
  Future<void> modifiedAndRehashed(String blake3, int size) async {
    await backUp();
    await ledger.recordScan('dev-1', [_scanned(_t1)]);
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: blake3, size: size);
  }

  Future<void> expectRefused(Future<void> call, String status) async {
    await expectLater(call, throwsA(isA<LedgerInvalidTransition>()));
    expect((await ledger.asset(_key))!.status, status);
  }

  test('same_content_rehash_keeps_the_link_without_relinking', () async {
    await modifiedAndRehashed(_hash, 42);
    await ledger.database.customStatement(
      "UPDATE asset SET upload_url = '/u/1', idem_key = 'k1', "
      "upload_blake3 = '$_hash', upload_size = 42, attempts = 2, "
      "last_problem = 'network-lost'",
    );

    await ledger.keepLinkedFile(_key);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'done');
    expect((row.fileId, row.fileName), ('f1', 'IMG_1.HEIC'));
    expect(
      (row.fileBlake3, row.fileSize, row.blake3, row.size),
      (_hash, 42, _hash, 42),
    );
    expect([
      row.uploadUrl,
      row.idemKey,
      row.uploadBlake3,
      row.uploadSize,
      row.lastProblem,
    ], everyElement(isNull));
    expect(row.attempts, 0);
    expect(row.modifiedAt, _t1.millisecondsSinceEpoch);
  });

  test('keep_link_refused_when_content_differs', () async {
    await modifiedAndRehashed(_other, 42);
    await expectRefused(ledger.keepLinkedFile(_key), 'hashing');
    final other = await ledger.asset(_key);

    // The same hash with another size is different content too.
    await ledger.recordHash(_key, blake3: _hash, size: 43);
    await expectRefused(ledger.keepLinkedFile(_key), 'hashing');
    expect((await ledger.asset(_key))!.fileId, 'f1');
    expect(other!.fileId, 'f1');
  });

  test('keep_link_refused_without_a_prior_link', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await expectRefused(ledger.keepLinkedFile(_key), 'hashing');
    expect((await ledger.asset(_key))!.fileId, isNull);
  });

  test('keep_link_refused_outside_hashing', () async {
    await backUp();
    await expectRefused(ledger.keepLinkedFile(_key), 'done');

    // Modified but not hashed again: no fresh hash to compare.
    await ledger.recordScan('dev-1', [_scanned(_t1)]);
    await expectRefused(ledger.keepLinkedFile(_key), 'pending');
    await ledger.markHashing(_key);
    await expectRefused(ledger.keepLinkedFile(_key), 'hashing');

    // Past hashing the engine has already chosen to upload.
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await expectRefused(ledger.keepLinkedFile(_key), 'uploading');
  });

  test('the hashes of what is backed up, by the phone\'s id', () async {
    expect(await ledger.uploadedHashes('dev-1'), isEmpty);
    await backUp();
    expect(await ledger.uploadedHashes('dev-1'), {'IMG_1': _hash});

    // Changed on the phone: what Files holds is the old content until it is sent.
    await ledger.recordScan('dev-1', [_scanned(_t1)]);
    expect(await ledger.uploadedHashes('dev-1'), isEmpty);
  });
}

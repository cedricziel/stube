import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _key = AssetKey(deviceId: 'dev-1', localId: 'IMG_1', resource: 'photo');
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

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
      createdAt: DateTime.utc(2026, 3, 1),
    );
    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: 'IMG_1',
        resource: 'photo',
        modifiedAt: DateTime.utc(2026, 3, 1),
      ),
    ]);
  });
  tearDown(() => ledger.close());

  test('release_returns_a_hashed_row_to_pending_without_an_attempt', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);

    await ledger.releaseHash(_key);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect(row.blake3, isNull);
    expect(row.size, isNull);
    expect(row.attempts, 0);
    expect(row.lastProblem, isNull);
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
  });

  test('release_keeps_a_stored_upload_for_the_next_hash_to_judge', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.saveUploadState(
      _key,
      blake3: _hash,
      size: 42,
      idemKey: 'k1',
      uploadUrl: 'https://home.example/u/1',
    );
    await ledger.recordFailure(_key, problem: 'network');
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);

    await ledger.releaseHash(_key);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect(row.idemKey, 'k1');
    expect(row.uploadBlake3, _hash);
  });

  test(
    'release_is_refused_from_pending_and_once_done_and_writes_nothing',
    () async {
      await expectLater(
        ledger.releaseHash(_key),
        throwsA(isA<LedgerInvalidTransition>()),
      );
      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: _hash, size: 42);
      await ledger.markUploading(_key);
      await ledger.markLinking(_key);
      await ledger.markDone(_key, fileId: 'f1', fileName: 'IMG_1.HEIC');

      await expectLater(
        ledger.releaseHash(_key),
        throwsA(isA<LedgerInvalidTransition>()),
      );

      final row = (await ledger.asset(_key))!;
      expect(row.status, 'done');
      expect(row.blake3, _hash);
    },
  );

  test('an_uploading_row_whose_copy_is_lost_goes_back_to_pending', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);

    await ledger.releaseHash(_key);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect(row.blake3, isNull);
    expect(row.attempts, 0);
  });

  test('a_linking_row_whose_copy_is_lost_goes_back_to_pending', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);

    await ledger.releaseHash(_key);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect(row.blake3, isNull);
    expect(row.attempts, 0);
  });
}

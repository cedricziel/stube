import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:sqlite3/sqlite3.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _key = AssetKey(deviceId: 'dev-1', localId: 'IMG_1', resource: 'photo');
final _t0 = DateTime.utc(2026, 3, 1);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _otherHash =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Database raw;
  late BackupLedger ledger;

  Future<BackupLedger> open() => BackupLedger.open(
    NativeDatabase.opened(raw, closeUnderlyingOnClose: false),
    _scope,
  );

  setUp(() async {
    raw = sqlite3.openInMemory();
    ledger = await open();
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      ScannedResource(localId: 'IMG_1', resource: 'photo', modifiedAt: _t0),
    ]);
  });
  tearDown(() async {
    await ledger.close();
    raw.close();
  });

  /// Hashes the resource and stores an upload for that content, as the
  /// uploader does, then fails it once so it is `pending` again.
  Future<void> uploadedThenFailed() async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    raw.execute(
      "UPDATE asset SET upload_url = '/u/1', idem_key = 'k1', "
      "upload_blake3 = '$_hash', upload_size = 42",
    );
    await ledger.recordFailure(_key, problem: 'network-lost');
  }

  Future<List<Object?>> uploadColumns() async {
    final row = raw
        .select(
          'SELECT upload_url, idem_key, upload_blake3, upload_size FROM asset',
        )
        .single;
    return [for (final v in row.values) v];
  }

  test('failure_then_rehash_requires_a_fresh_hash_before_uploading', () async {
    await uploadedThenFailed();
    await ledger.markHashing(_key);

    final row = (await ledger.asset(_key))!;
    expect((row.blake3, row.size), (null, null));
    await expectLater(
      ledger.markUploading(_key),
      throwsA(isA<LedgerInvalidTransition>()),
    );
    await expectLater(
      ledger.markLinking(_key),
      throwsA(isA<LedgerInvalidTransition>()),
    );
    expect((await ledger.asset(_key))!.status, 'hashing');
  });

  test('rehash_with_changed_content_invalidates_the_stored_upload', () async {
    for (final (hash, size) in [(_otherHash, 42), (_hash, 43)]) {
      await uploadedThenFailed();
      await ledger.markHashing(_key);
      await ledger.recordHash(_key, blake3: hash, size: size);
      expect(await uploadColumns(), [null, null, null, null]);
      final row = (await ledger.asset(_key))!;
      expect((row.blake3, row.size), (hash, size));
      raw.execute("UPDATE asset SET status = 'pending'");
    }
  });

  test('rehash_with_identical_content_keeps_the_stored_upload', () async {
    await uploadedThenFailed();
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);

    expect(await uploadColumns(), ['/u/1', 'k1', _hash, 42]);
    await ledger.markUploading(_key);
    expect((await ledger.asset(_key))!.status, 'uploading');
  });

  test('crash_mid_hashing_cannot_reuse_the_old_hash', () async {
    await uploadedThenFailed();
    await ledger.markHashing(_key);
    await ledger.close();

    ledger = await open();
    final row = (await ledger.asset(_key))!;
    expect((row.status, row.blake3, row.size), ('hashing', null, null));
    await expectLater(
      ledger.markUploading(_key),
      throwsA(isA<LedgerInvalidTransition>()),
    );
    // Hashing again to the same content resumes the stored upload.
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    expect(await uploadColumns(), ['/u/1', 'k1', _hash, 42]);
  });

  test('modified_asset_clears_upload_identity_and_keeps_file_link', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    await ledger.markLinking(_key);
    await ledger.markDone(
      _key,
      fileId: 'stube:files:file:1',
      fileName: 'a.heic',
    );
    raw.execute(
      "UPDATE asset SET upload_url = '/u/1', idem_key = 'k1', "
      "upload_blake3 = '$_hash', upload_size = 42, attempts = 2, "
      "last_problem = 'read-failed'",
    );

    await ledger.recordScan('dev-1', [
      ScannedResource(
        localId: 'IMG_1',
        resource: 'photo',
        modifiedAt: DateTime.utc(2026, 3, 2),
      ),
    ]);

    final row = (await ledger.asset(_key))!;
    expect(row.status, 'pending');
    expect([
      row.blake3,
      row.size,
      row.lastProblem,
      ...await uploadColumns(),
    ], everyElement(isNull));
    expect(row.attempts, 0);
    expect((row.fileId, row.fileName), ('stube:files:file:1', 'a.heic'));
  });

  test('done_clears_the_upload_identity', () async {
    await ledger.markHashing(_key);
    await ledger.recordHash(_key, blake3: _hash, size: 42);
    await ledger.markUploading(_key);
    raw.execute(
      "UPDATE asset SET upload_url = '/u/1', idem_key = 'k1', "
      "upload_blake3 = '$_hash', upload_size = 42",
    );
    await ledger.markLinking(_key);
    await ledger.markDone(_key, fileId: 'f', fileName: 'n');

    expect(await uploadColumns(), [null, null, null, null]);
    final row = (await ledger.asset(_key))!;
    expect((row.blake3, row.size), (_hash, 42));
  });

  test('recording_a_hash_outside_hashing_is_refused', () async {
    await expectLater(
      ledger.recordHash(_key, blake3: _hash, size: 42),
      throwsA(isA<LedgerInvalidTransition>()),
    );
    expect((await ledger.asset(_key))!.blake3, isNull);
  });
}

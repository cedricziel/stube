import 'package:drift/drift.dart' show Value, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:stube_core/upload.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _t0 = DateTime.utc(2026, 3, 1);
final _t1 = DateTime.utc(2026, 3, 2);
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';
const _other =
    '0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8';
// An iOS local identifier holds slashes; the key must survive them.
const _local = 'B84E8479-475C-4727-A4A4-B77AA9980897/L0/001';
const _asset = AssetKey(deviceId: 'dev-1', localId: _local, resource: 'photo');
final _itemKey = ItemKeyCodec.encode(_local, 'photo');

UploadState _state({
  String blake3 = _hash,
  int size = 42,
  String key = 'idem-1',
  String? path,
}) => UploadState(
  blake3: blake3,
  size: size,
  idempotencyKey: key,
  uploadPath: path,
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late LedgerUploadStateStore store;

  Future<void> hashed({String blake3 = _hash, int size = 42}) async {
    await ledger.markHashing(_asset);
    await ledger.recordHash(_asset, blake3: blake3, size: size);
  }

  Future<void> uploading() async {
    await hashed();
    await ledger.markUploading(_asset);
  }

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'iPhone',
      createdAt: _t0,
    );
    await ledger.recordScan('dev-1', [
      ScannedResource(localId: _local, resource: 'photo', modifiedAt: _t0),
    ]);
    store = LedgerUploadStateStore(ledger, 'dev-1');
  });
  tearDown(() => ledger.close());

  test('upload_state_round_trips_through_the_ledger', () async {
    await uploading();
    expect(await store.load(_itemKey), isNull);

    await store.save(_itemKey, _state());
    expect(await store.load(_itemKey), _state());

    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));
    expect(
      await store.load(_itemKey),
      _state(path: '/api/v1/blobs/uploads/u1'),
    );
    expect(
      await store.load(ItemKeyCodec.encode('never-seen', 'photo')),
      isNull,
    );
  });

  test('identity_is_saved_with_the_upload_state', () async {
    await uploading();
    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));

    final row = (await ledger.asset(_asset))!;
    expect(
      (row.uploadUrl, row.idemKey, row.uploadBlake3, row.uploadSize),
      ('/api/v1/blobs/uploads/u1', 'idem-1', _hash, 42),
    );
  });

  test('identical_rehash_resumes_the_saved_upload', () async {
    await uploading();
    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));
    await ledger.recordFailure(_asset, problem: 'network-lost');

    // Between the failure and the new hash there is no fresh hash to match.
    await ledger.markHashing(_asset);
    expect(await store.load(_itemKey), isNull);
    await ledger.recordHash(_asset, blake3: _hash, size: 42);

    expect(
      await store.load(_itemKey),
      _state(path: '/api/v1/blobs/uploads/u1'),
    );
  });

  test('changed_rehash_loads_nothing', () async {
    await uploading();
    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));
    await ledger.recordFailure(_asset, problem: 'network-lost');

    await hashed(blake3: _other, size: 7);

    expect(await store.load(_itemKey), isNull);
    final row = (await ledger.asset(_asset))!;
    expect((row.uploadUrl, row.idemKey), (null, null));
  });

  test('load_ignores_an_upload_made_for_other_content', () async {
    await uploading();
    await store.save(_itemKey, _state());
    // A row the API cannot produce: the stored upload names other content.
    for (final column in ["upload_blake3 = '$_other'", 'upload_size = 7']) {
      await ledger.database.customStatement('UPDATE asset SET $column');
      expect(await store.load(_itemKey), isNull, reason: column);
      await ledger.database.customStatement(
        "UPDATE asset SET upload_blake3 = '$_hash', upload_size = 42",
      );
      expect(await store.load(_itemKey), _state());
    }
  });

  test('load_for_an_unknown_device_fails', () async {
    final misbound = LedgerUploadStateStore(ledger, 'dev-2');
    await expectLater(
      misbound.load(_itemKey),
      throwsA(isA<LedgerUnknownDevice>()),
    );
    // An unknown asset on a known device is simply nothing saved.
    expect(
      await store.load(ItemKeyCodec.encode('never-seen', 'photo')),
      isNull,
    );
  });

  Future<void> expectNothingSaved() async {
    final row = (await ledger.asset(_asset))!;
    expect(
      (row.uploadUrl, row.idemKey, row.uploadBlake3, row.uploadSize),
      (null, null, null, null),
    );
  }

  test('a_late_save_after_done_writes_nothing', () async {
    await uploading();
    await ledger.markLinking(_asset);
    await ledger.markDone(_asset, fileId: 'f', fileName: 'n');

    await expectLater(
      store.save(_itemKey, _state()),
      throwsA(isA<LedgerUploadStateMismatch>()),
    );
    await expectNothingSaved();
    expect((await ledger.asset(_asset))!.status, 'done');
  });

  test('a_late_save_after_skip_writes_nothing', () async {
    await hashed();
    await ledger.markSkipped(_asset, problem: 'excluded-by-policy');

    await expectLater(
      store.save(_itemKey, _state()),
      throwsA(isA<LedgerUploadStateMismatch>()),
    );
    await expectNothingSaved();
  });

  test('a_late_save_after_a_rescan_writes_nothing', () async {
    await uploading();
    await ledger.recordScan('dev-1', [
      ScannedResource(localId: _local, resource: 'photo', modifiedAt: _t1),
    ]);
    expect((await ledger.asset(_asset))!.status, 'pending');

    await expectLater(
      store.save(_itemKey, _state()),
      throwsA(isA<LedgerUploadStateMismatch>()),
    );
    await expectNothingSaved();
  });

  test('clear_removes_only_the_upload_columns', () async {
    await uploading();
    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));
    await ledger.recordFailure(_asset, problem: 'network-lost');
    await ledger.markHashing(_asset);
    await ledger.recordHash(_asset, blake3: _hash, size: 42);
    await ledger.database.customStatement(
      "UPDATE asset SET file_id = 'f1', file_name = 'a.heic'",
    );
    final before = (await ledger.asset(_asset))!;

    await store.clear(_itemKey);

    final after = (await ledger.asset(_asset))!;
    expect(
      (after.uploadUrl, after.idemKey, after.uploadBlake3, after.uploadSize),
      (null, null, null, null),
    );
    expect(
      after,
      before.copyWith(
        uploadUrl: const Value(null),
        idemKey: const Value(null),
        uploadBlake3: const Value(null),
        uploadSize: const Value(null),
      ),
    );
    expect(await store.load(_itemKey), isNull);
    await store.clear(ItemKeyCodec.encode('never-seen', 'photo'));
  });

  test('save_for_an_unknown_asset_fails', () async {
    await expectLater(
      store.save(ItemKeyCodec.encode('never-seen', 'photo'), _state()),
      throwsA(isA<LedgerUnknownAsset>()),
    );
    await expectLater(store.save('not a key', _state()), throwsFormatException);
    final other = LedgerUploadStateStore(ledger, 'dev-2');
    await expectLater(
      other.save(_itemKey, _state()),
      throwsA(isA<LedgerUnknownDevice>()),
    );
  });

  test('save_without_a_fresh_hash_fails', () async {
    await expectLater(
      store.save(_itemKey, _state()),
      throwsA(isA<LedgerUploadStateMismatch>()),
    );
    await uploading();
    await ledger.recordFailure(_asset, problem: 'network-lost');
    await ledger.markHashing(_asset);
    await expectLater(
      store.save(_itemKey, _state()),
      throwsA(isA<LedgerUploadStateMismatch>()),
    );
    final row = (await ledger.asset(_asset))!;
    expect((row.idemKey, row.uploadBlake3), (null, null));
  });

  test('save_contradicting_the_fresh_hash_fails', () async {
    await uploading();
    for (final bad in [_state(blake3: _other), _state(size: 43)]) {
      await expectLater(
        store.save(_itemKey, bad),
        throwsA(isA<LedgerUploadStateMismatch>()),
      );
    }
    final row = (await ledger.asset(_asset))!;
    expect((row.uploadUrl, row.idemKey, row.uploadBlake3), (null, null, null));
    expect((row.blake3, row.size), (_hash, 42));
  });

  test('load_after_modification_returns_nothing', () async {
    await uploading();
    await store.save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'));

    await ledger.recordScan('dev-1', [
      ScannedResource(localId: _local, resource: 'photo', modifiedAt: _t1),
    ]);

    expect(await store.load(_itemKey), isNull);
    final row = (await ledger.asset(_asset))!;
    expect((row.idemKey, row.uploadBlake3, row.blake3), (null, null, null));
  });

  test('item_key_codec_round_trips_and_rejects_malformed', () {
    for (final local in [_local, 'plain', 'a:b c/ü', '%41', '12345']) {
      for (final resource in ledgerResources) {
        final key = ItemKeyCodec.encode(local, resource);
        final decoded = ItemKeyCodec.decode(key);
        expect((decoded.localId, decoded.resource), (local, resource));
      }
    }
    for (final bad in [
      '',
      'photo',
      'photo:',
      ':abc',
      'gif:abc',
      'photo:a/b',
      'photo:%zz',
      'photo:%41',
      'photo:a:b',
      'Photo:abc',
    ]) {
      expect(
        () => ItemKeyCodec.decode(bad),
        throwsFormatException,
        reason: bad,
      );
    }
    expect(() => ItemKeyCodec.encode('', 'photo'), throwsArgumentError);
    expect(() => ItemKeyCodec.encode('a', 'gif'), throwsArgumentError);
  });

  test('behaves_like_the_in_memory_store', () async {
    await uploading();
    final memory = InMemoryUploadStateStore();
    Future<List<UploadState?>> run(UploadStateStore s) async => [
      await s.load(_itemKey),
      await s.save(_itemKey, _state()).then((_) => s.load(_itemKey)),
      await s
          .save(_itemKey, _state(path: '/api/v1/blobs/uploads/u1'))
          .then((_) => s.load(_itemKey)),
      await s
          .save(_itemKey, _state(key: 'idem-2'))
          .then((_) => s.load(_itemKey)),
      await s.clear(_itemKey).then((_) => s.load(_itemKey)),
      await s.clear(_itemKey).then((_) => s.load(_itemKey)),
    ];
    final fromLedger = await run(store);
    expect(fromLedger, await run(memory));
    expect(fromLedger.first, isNull);
    expect(fromLedger[3]!.uploadPath, isNull);
  });

  test('ledger_read_failures_name_no_identifier', () async {
    const sentinel = 'sentinel-local-id';
    final key = ItemKeyCodec.encode(sentinel, 'photo');
    await ledger.database.customStatement('DROP TABLE asset');

    for (final run in <Future<Object?> Function()>[
      () => store.load(key),
      () => store.save(key, _state()),
      () => store.clear(key),
      () => ledger.asset(
        AssetKey(deviceId: 'dev-1', localId: sentinel, resource: 'photo'),
      ),
    ]) {
      Object? thrown;
      try {
        await run();
      } on Object catch (e) {
        thrown = e;
      }
      expect(thrown, isA<LedgerException>());
      expect(thrown.toString(), isNot(contains(sentinel)));
      expect(thrown.toString(), isNot(contains('dev-1')));
    }

    final closed = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await closed.close();
    Object? thrown;
    try {
      await closed.asset(
        AssetKey(deviceId: 'dev-1', localId: sentinel, resource: 'photo'),
      );
    } on Object catch (e) {
      thrown = e;
    }
    expect(thrown, isA<LedgerException>());
    expect(thrown.toString(), isNot(contains(sentinel)));
  });
}

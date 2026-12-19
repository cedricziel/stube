import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_upload_state_store.dart';
import 'package:stube_core/upload.dart';

import 'support.dart';

UploadState _state({
  String blake3 = hash,
  int size = 42,
  String key = 'up-1',
  String? path,
}) => UploadState(
  blake3: blake3,
  size: size,
  idempotencyKey: key,
  uploadPath: path,
);

void main() {
  late ImportQueue q;
  late ImportUploadStateStore store;
  // The uploader's item key is the item's create key (see the store).
  const key = 'k0';

  setUp(() async {
    q = await openQueue();
    await batch(q);
    await item(q);
    store = ImportUploadStateStore(q);
  });
  tearDown(() => q.close());

  test('upload_state_round_trips_through_the_item_row', () async {
    expect(await store.load(key), isNull);
    await q.recordHash('i1', blake3: hash, size: 42);

    // The key is saved before the request that uses it, the path after.
    await store.save(key, _state());
    expect(await store.load(key), _state());
    await store.save(key, _state(path: '/api/files/v1/uploads/u1'));
    expect(await store.load(key), _state(path: '/api/files/v1/uploads/u1'));

    final row = (await q.item('i1'))!;
    expect(row.uploadKey, 'up-1');
    expect(row.uploadPath, '/api/files/v1/uploads/u1');
    // The upload's key is its own: the create and add keys are untouched.
    expect([row.createKey, row.addKey], ['k0', 'k1']);

    await store.clear(key);
    expect(await store.load(key), isNull);
    expect((await q.item('i1'))!.uploadKey, isNull);
  });

  test('upload_state_belongs_to_the_hashed_content', () async {
    await expectLater(
      store.save(key, _state()),
      throwsA(isA<ImportUploadStateMismatch>()),
    );
    await q.recordHash('i1', blake3: hash, size: 42);
    await expectLater(
      store.save(key, _state(blake3: otherHash)),
      throwsA(isA<ImportUploadStateMismatch>()),
    );
    await expectLater(
      store.save(key, _state(size: 43)),
      throwsA(isA<ImportUploadStateMismatch>()),
    );
    await store.save(key, _state(path: '/api/files/v1/uploads/u1'));

    // New content is refused; restaging drops the old upload with everything
    // else that came from the old bytes.
    await expectLater(
      q.recordHash('i1', blake3: otherHash, size: 42),
      throwsA(isA<ImportContentChanged>()),
    );
    await q.restage('i1', size: 42);
    expect(await store.load(key), isNull, reason: 'the old key finds nothing');
    expect(await store.load((await q.item('i1'))!.createKey), isNull);
    expect((await q.item('i1'))!.uploadPath, isNull);
  });

  test('an_upload_key_is_not_reused_for_another_body', () async {
    await q.recordHash('i1', blake3: hash, size: 42);
    // `k0` is the item's create key; the upload cannot take it.
    await expectLater(
      store.save(key, _state(key: 'k0')),
      throwsA(isA<ImportKeyReused>()),
    );
  });
}

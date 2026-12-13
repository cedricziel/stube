import 'dart:typed_data';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

/// A store that logs every save into [events] next to the server's requests.
class _LoggingStore extends InMemoryUploadStateStore {
  _LoggingStore(this.events);

  final List<String> events;

  @override
  Future<void> save(String itemKey, UploadState state) {
    events.add('save ${state.uploadPath == null ? 'key' : 'path'}');
    return super.save(itemKey, state);
  }
}

void main() {
  late List<String> events;
  late FakeUploadServer server;
  late InMemoryUploadStateStore store;
  late BytesSource source;

  ResumableUploader uploader({int chunk = 4}) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: store,
    chunkBytes: chunk,
    newIdempotencyKey: () => 'fresh-key',
  );

  Future<UploadResult> run(ResumableUploader u) =>
      u.upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  setUp(() {
    events = [];
    server = FakeUploadServer(events: events);
    store = _LoggingStore(events);
    source = BytesSource(_bytes);
  });

  test('upload_skips_bytes_when_check_reports_present', () async {
    server.present.add(_hash);

    final result = await run(uploader());

    expect(result, isA<UploadAlreadyPresent>());
    expect(
      (result as UploadAlreadyPresent).claimExpiresAt,
      DateTime.utc(2030, 1, 2, 3, 4, 5),
    );
    expect(events, ['POST /api/v1/blobs/check']);
    expect(source.opens, isEmpty);
    expect(await store.load('item'), isNull);
  });

  test('upload_sends_bounded_chunks_of_the_configured_size', () async {
    final result = await run(uploader());

    expect(result, isA<UploadCompleted>());
    final patches = server.requests('PATCH');
    expect(patches.map((p) => p.body.length), [4, 4, 2]);
    expect(patches.map((p) => p.headers['upload-offset']), ['0', '4', '8']);
    expect(patches.map((p) => p.headers['upload-complete']), [
      '?0',
      '?0',
      '?1',
    ]);
    expect(patches.map((p) => p.headers['content-type']).toSet(), {
      'application/partial-upload',
    });
    expect(source.opens, [(0, 4), (4, 4), (8, 2)]);
    expect(server.stored(uploadId(1)), _bytes);
    expect(await store.load('item'), isNull);
  });

  test('upload_sends_no_repr_digest', () async {
    await run(uploader());

    final create = server.requests('POST').last;
    expect(create.headers['stube-blake3'], _hash);
    expect(create.headers['upload-length'], '10');
    expect(create.headers['upload-draft-interop-version'], '11');
    expect(create.headers['idempotency-key'], 'fresh-key');
    for (final request in server.seen) {
      expect(request.headers.keys, isNot(contains('repr-digest')));
      expect(request.headers.keys, isNot(contains('content-digest')));
    }
  });

  test(
    'upload_persists_key_and_location_before_the_request_that_uses_them',
    () async {
      await run(uploader());

      expect(events, [
        'POST /api/v1/blobs/check',
        'save key',
        'POST /api/v1/uploads',
        'save path',
        'PATCH /api/v1/uploads/${uploadId(1)}',
        'PATCH /api/v1/uploads/${uploadId(1)}',
        'PATCH /api/v1/uploads/${uploadId(1)}',
      ]);
    },
  );

  test('invalid_input_makes_no_request', () async {
    final result = await uploader().upload(
      itemKey: 'item',
      blake3: 'AB' * 32,
      size: 10,
      source: source,
    );

    expect((result as UploadFailure).kind, UploadFailureKind.invalidInput);
    expect(server.seen, isEmpty);
  });

  test('nonpositive_chunk_bytes_are_rejected_at_runtime', () {
    for (final bad in [0, -1]) {
      expect(() => uploader(chunk: bad), throwsArgumentError, reason: '$bad');
    }
    expect(server.seen, isEmpty);
  });

  test('zero_byte_file_uploads_end_to_end', () async {
    final result = await uploader().upload(
      itemKey: 'item',
      blake3: _hash,
      size: 0,
      source: BytesSource(const []),
    );

    expect(result, isA<UploadCompleted>());
    expect((result as UploadCompleted).completion.size, 0);
    expect(events, [
      'POST /api/v1/blobs/check',
      'save key',
      'POST /api/v1/uploads',
      'save path',
      'PATCH /api/v1/uploads/${uploadId(1)}',
    ]);
    expect(server.requests('POST').last.headers['upload-length'], '0');
    final patch = server.requests('PATCH').single;
    expect(patch.body, isEmpty);
    expect(patch.headers['upload-offset'], '0');
    expect(patch.headers['upload-complete'], '?1');
    expect(await store.load('item'), isNull);
  });
}

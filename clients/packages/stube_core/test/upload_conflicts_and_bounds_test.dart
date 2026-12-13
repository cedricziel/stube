import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

const _sentinel = 'SENTINEL-c31d';
final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

http.StreamedResponse _problem(int status, String type) =>
    http.StreamedResponse(
      Stream.value(
        utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
      ),
      status,
      headers: {'content-type': 'application/problem+json'},
    );

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

void main() {
  late FakeUploadServer server;
  late BytesSource source;
  late InMemoryUploadStateStore store;

  Future<UploadResult> run() => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: store,
    chunkBytes: 4,
    newIdempotencyKey: () => 'key',
  ).upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  Future<void> savedPath() => store.save(
    'item',
    UploadState(
      blake3: _hash,
      size: 10,
      idempotencyKey: 'k',
      uploadPath: _route(1),
    ),
  );

  setUp(() {
    server = FakeUploadServer();
    source = BytesSource(_bytes);
    store = InMemoryUploadStateStore();
  });

  group('409 by problem type', () {
    test(
      'a_conflict_409_on_an_append_is_busy_at_once_without_rounds_or_a_resend',
      () async {
        server.intercept = (r) => r.method == 'PATCH'
            ? _problem(409, 'urn:stube:problem:conflict')
            : null;

        final result = await run();

        expect((result as UploadFailure).kind, UploadFailureKind.busy);
        expect(result.retryable, isTrue);
        expect(server.requests('PATCH'), hasLength(1));
        expect(server.requests('HEAD'), isEmpty);
        expect((await store.load('item'))!.uploadPath, _route(1));
      },
    );

    test(
      'an_upload_completed_409_keeps_the_head_then_resume_recovery',
      () async {
        var patches = 0;
        server.intercept = (r) => r.method == 'PATCH' && ++patches == 1
            ? _problem(409, 'urn:stube:problem:blobs:upload-completed')
            : null;

        final result = await run();

        expect(result, isA<UploadCompleted>());
        expect(server.requests('HEAD'), hasLength(1));
      },
    );

    test(
      'a_409_on_creation_is_the_servers_failure_never_an_offset_mismatch',
      () async {
        server.intercept = (r) =>
            _creation(r) ? _problem(409, 'urn:stube:problem:conflict') : null;

        final result = await run();

        expect(result, isA<UploadServerFailure>());
        expect((result as UploadServerFailure).status, 409);
        expect(result.retryable, isFalse);
        expect(server.requests('HEAD'), isEmpty);
        expect(await store.load('item'), isNotNull, reason: 'the key is kept');
      },
    );
  });

  group('resuming', () {
    test(
      'head_without_upload_limit_keeps_the_append_limits_from_creation',
      () async {
        server.limitExtra = ', max-append-size=3';
        var patches = 0;
        server.loseResponse = (r) => r.method == 'PATCH' && ++patches == 1;
        server.intercept = (r) {
          if (r.method != 'HEAD') return null;
          return http.StreamedResponse(
            const Stream.empty(),
            204,
            headers: {
              'upload-offset': '${server.stored(uploadId(1)).length}',
              'upload-complete': '?0',
              'upload-length': '10',
            },
          );
        };

        final result = await run();

        expect(result, isA<UploadCompleted>());
        expect(server.requests('PATCH').map((p) => p.body.length), [
          3,
          3,
          3,
          1,
        ]);
      },
    );

    test('a_failing_head_is_asked_three_more_times_then_fails_typed', () async {
      server.intercept = (r) =>
          r.method == 'HEAD' ? throw http.ClientException(_sentinel) : null;
      await savedPath();

      final result = await run();

      expect((result as UploadFailure).kind, UploadFailureKind.network);
      expect(result.retryable, isTrue);
      expect('$result', isNot(contains(_sentinel)));
      expect(server.requests('HEAD'), hasLength(4));
      expect(server.requests('PATCH'), isEmpty);
      expect(await store.load('item'), isNotNull);
    });
  });

  group('a creation whose response was lost', () {
    test('is_replayed_under_the_same_key_without_a_duplicate_upload', () async {
      var posts = 0;
      server.loseResponse = (r) => _creation(r) && ++posts == 1;

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(server.uploadCount, 1);
      expect(
        server
            .requests('POST')
            .where(_creation)
            .map((r) => r.headers['idempotency-key']),
        ['key', 'key'],
      );
    });

    test(
      'in_an_earlier_call_is_replayed_then_headed_before_any_append',
      () async {
        server.loseResponse = _creation;
        final first = await run();
        expect((first as UploadFailure).kind, UploadFailureKind.network);
        expect(server.uploadCount, 1);
        server.loseResponse = null;
        final before = server.seen.length;

        final second = await run();

        expect(second, isA<UploadCompleted>());
        expect(server.uploadCount, 1);
        expect(
          server.seen.skip(before).map((r) => r.method),
          ['POST', 'POST', 'HEAD', 'PATCH', 'PATCH', 'PATCH'],
          reason: 'the check, the replayed creation, a HEAD, then the appends',
        );
      },
    );
  });
}

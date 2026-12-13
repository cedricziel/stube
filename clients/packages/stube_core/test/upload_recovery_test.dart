import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

http.StreamedResponse _json(
  int status,
  Object? body, {
  Map<String, String> headers = const {},
  String type = 'application/json',
}) => http.StreamedResponse(
  Stream.value(utf8.encode(body is String ? body : jsonEncode(body))),
  status,
  headers: {'content-type': type, ...headers},
);

http.StreamedResponse _offsetConflict() => _json(409, {
  'type': 'https://iana.org/assignments/http-problem-types#mismatching-upload-offset',
  'title': 't',
  'status': 409,
}, type: 'application/problem+json');

/// The answer to a final append, with whatever [change] the test wants wrong.
http.StreamedResponse _final({
  String? blake3,
  int size = 10,
  String offset = '10',
  String? complete = '?1',
  Object? body,
}) => _json(
  201,
  body ??
      {
        'upload_id': uploadId(1),
        'blake3': blake3 ?? _hash,
        'sha256': 'aa' * 32,
        'size': size,
        'media_type': null,
        'claim_expires_at': '2031-01-01T00:00:00Z',
      },
  headers: {'upload-offset': offset, 'upload-complete': ?complete},
);

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

void main() {
  late List<String> events;
  late FakeUploadServer server;
  late InMemoryUploadStateStore store;
  late BytesSource source;
  var keys = 0;

  ResumableUploader uploader({int chunk = 4}) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: store,
    chunkBytes: chunk,
    newIdempotencyKey: () => 'key-${++keys}',
  );

  Future<UploadResult> run({int chunk = 4}) =>
      uploader(chunk: chunk)
          .upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  List<String> methods() => server.seen.map((r) => r.method).toList();

  Future<void> saved({String key = 'k', String? path}) => store.save(
    'item',
    UploadState(blake3: _hash, size: 10, idempotencyKey: key, uploadPath: path),
  );

  setUp(() {
    keys = 0;
    events = [];
    server = FakeUploadServer(events: events);
    store = InMemoryUploadStateStore();
    source = BytesSource(_bytes);
  });

  group('resuming', () {
    test('mismatching_offset_after_append_heads_and_resumes', () async {
      var patches = 0;
      server.intercept = (r) =>
          r.method == 'PATCH' && ++patches == 2 ? _offsetConflict() : null;

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(methods().skip(2), ['PATCH', 'PATCH', 'HEAD', 'PATCH', 'PATCH']);
      expect(source.opens, [(0, 4), (4, 4), (4, 4), (8, 2)]);
      expect(server.stored(uploadId(1)), _bytes);
    });

    test('early_socket_failure_heads_instead_of_replaying_the_body', () async {
      var patches = 0;
      server.intercept = (r) => r.method == 'PATCH' && ++patches == 1
          ? throw http.ClientException('LEAK')
          : null;

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(methods().skip(2), ['PATCH', 'HEAD', 'PATCH', 'PATCH', 'PATCH']);
      expect(server.stored(uploadId(1)), _bytes);
    });

    test('a_lost_response_resumes_past_what_the_server_stored', () async {
      var patches = 0;
      server.loseResponse = (r) => r.method == 'PATCH' && ++patches == 1;

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(source.opens, [(0, 4), (4, 4), (8, 2)]);
      expect(server.requests('HEAD'), hasLength(1));
    });

    test('a_dropped_creation_is_sent_again_only_with_the_same_key', () async {
      var posts = 0;
      server.intercept = (r) =>
          r.method == 'POST' && r.path.endsWith('/uploads') && ++posts == 1
          ? throw http.ClientException('LEAK')
          : null;

      final result = await run();

      expect(result, isA<UploadCompleted>());
      final creations = server
          .requests('POST')
          .where((r) => r.path.endsWith('/uploads'));
      expect(creations.map((r) => r.headers['idempotency-key']), [
        'key-1',
        'key-1',
      ]);
    });

    test('resume_rounds_without_progress_are_bounded', () async {
      server.intercept = (r) =>
          r.method == 'PATCH' ? throw http.ClientException('LEAK') : null;

      final result = await run();

      expect((result as UploadFailure).kind, UploadFailureKind.network);
      expect(result.retryable, isTrue);
      expect(server.requests('HEAD'), hasLength(3));
      expect(server.requests('PATCH'), hasLength(4));
      expect(
        (await store.load('item'))!.uploadPath,
        _route(1),
        reason: 'kept for the next call',
      );
    });

    test('resume_rounds_start_again_when_the_offset_advances', () async {
      var patches = 0;
      server.loseResponse = (r) => r.method == 'PATCH' && ++patches <= 4;

      final result = await run(chunk: 2);

      expect(result, isA<UploadCompleted>());
      expect(server.requests('HEAD'), hasLength(4));
    });
  });

  group('answers', () {
    Future<UploadResult> finalAnswer(http.StreamedResponse Function() answer) {
      server.intercept = (r) =>
          r.method == 'PATCH' && r.headers['upload-complete'] == '?1'
          ? answer()
          : null;
      return run();
    }

    test('invalid_final_responses_are_typed_failures_never_success', () async {
      final cases =
          <(http.StreamedResponse Function(), UploadFailureKind, bool)>[
            (
              () => _final(body: 'not json'),
              UploadFailureKind.contractViolation,
              true,
            ),
            (() => _final(size: 9), UploadFailureKind.contractViolation, true),
            (
              () => _final(offset: '9'),
              UploadFailureKind.contractViolation,
              true,
            ),
            (
              () => _final(complete: null),
              UploadFailureKind.contractViolation,
              true,
            ),
            (
              () => _final(complete: '?0'),
              UploadFailureKind.contractViolation,
              true,
            ),
            (
              () => _final(blake3: 'ee' * 32),
              UploadFailureKind.digestMismatch,
              false,
            ),
          ];
      for (final (answer, kind, kept) in cases) {
        server = FakeUploadServer(events: events);
        await store.clear('item');

        final result = await finalAnswer(answer);

        expect((result as UploadFailure).kind, kind);
        expect('$result', isNot(contains('ee' * 8)));
        expect(await store.load('item') != null, kept, reason: '$kind');
      }
    });

    test('head_answers_are_verified_before_resuming', () async {
      for (final headers in [
        {'upload-offset': '11', 'upload-complete': '?0'},
        {'upload-offset': '4', 'upload-complete': '?0', 'upload-length': '9'},
        {'upload-offset': '4', 'upload-complete': '?1'},
      ]) {
        server = FakeUploadServer(events: events);
        server.intercept = (r) => r.method == 'HEAD'
            ? http.StreamedResponse(const Stream.empty(), 204, headers: headers)
            : null;
        await saved(path: _route(1));

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
          reason: '$headers',
        );
        expect(server.requests('PATCH'), isEmpty);
        expect(await store.load('item'), isNotNull, reason: 'state kept');
      }
    });
  });

  group('head parity with creation', () {
    http.StreamedResponse head({String? limit, int offset = 4}) =>
        http.StreamedResponse(
          const Stream.empty(),
          204,
          headers: {
            'upload-offset': '$offset',
            'upload-complete': '?0',
            'upload-length': '10',
            'upload-limit': ?limit,
          },
        );

    test('head_without_upload_limit_is_accepted_and_resumes', () async {
      server.seed(
        uploadId(1),
        key: 'k',
        blake3: _hash,
        length: 10,
        stored: _bytes.sublist(0, 4),
      );
      server.intercept = (r) => r.method == 'HEAD' ? head() : null;
      await saved(path: _route(1));

      final result = await run();

      expect(result, isA<UploadCompleted>());
      expect(server.requests('PATCH').map((p) => p.headers['upload-offset']), [
        '4',
        '8',
      ]);
    });

    test(
      'head_max_size_below_the_size_is_a_contract_violation_with_state_kept',
      () async {
        server.intercept = (r) =>
            r.method == 'HEAD' ? head(limit: 'max-size=9, max-age=60') : null;
        await saved(path: _route(1));

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
        );
        expect(server.requests('PATCH'), isEmpty);
        expect(await store.load('item'), isNotNull);
      },
    );

    test('head_append_size_rules_match_creation', () async {
      for (final extra in [
        ', max-append-size=0',
        ', min-append-size=5, max-append-size=4',
        ', max-append-size=3, max-append-size=3',
      ]) {
        server = FakeUploadServer(events: events);
        server.intercept = (r) => r.method == 'HEAD'
            ? head(limit: 'max-size=10, max-age=60$extra')
            : null;
        await saved(path: _route(1));

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
          reason: extra,
        );
        expect(server.requests('PATCH'), isEmpty, reason: extra);
      }
    });

    test(
      'create_max_size_below_the_size_is_payload_too_large_without_a_patch',
      () async {
        server.intercept = (r) =>
            r.method == 'POST' && r.path.endsWith('/uploads')
            ? http.StreamedResponse(
                const Stream.empty(),
                201,
                headers: {
                  'location': _route(1),
                  'upload-offset': '0',
                  'upload-complete': '?0',
                  'upload-limit': 'max-size=9, max-age=60',
                },
              )
            : null;

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.payloadTooLarge,
        );
        expect(server.requests('PATCH'), isEmpty);
      },
    );

    test(
      'a_head_offset_below_one_the_server_confirmed_is_a_contract_violation',
      () async {
        var heads = 0;
        var patches = 0;
        server.intercept = (r) {
          if (r.method == 'PATCH' && ++patches == 2) {
            throw http.ClientException('LEAK');
          }
          if (r.method == 'HEAD' && ++heads == 1) return head(offset: 0);
          return null;
        };

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
        );
        expect(
          server.requests('PATCH'),
          hasLength(2),
          reason: 'no append after the regression',
        );
      },
    );

    test(
      'a_head_offset_beyond_what_was_sent_is_a_contract_violation',
      () async {
        var patches = 0;
        server.intercept = (r) {
          if (r.method == 'PATCH' && ++patches == 2) {
            throw http.ClientException('LEAK');
          }
          if (r.method == 'HEAD') return head(offset: 9);
          return null;
        };

        final result = await run();

        expect(
          (result as UploadFailure).kind,
          UploadFailureKind.contractViolation,
        );
        expect(server.requests('PATCH'), hasLength(2));
      },
    );
  });

  group('forbidden', () {
    http.StreamedResponse forbidden() => _json(403, {
      'type': 'urn:stube:problem:forbidden',
      'title': 't',
      'status': 403,
    }, type: 'application/problem+json');

    test('a_403_on_any_upload_call_is_typed_and_not_retried', () async {
      // Each: where the 403 comes, how many requests were sent, whether a path was saved.
      for (final (match, requests, resumed)
          in <(bool Function(Seen), int, bool)>[
            ((r) => r.path.endsWith('/blobs/check'), 1, false),
            (
              (r) => r.method == 'POST' && r.path.endsWith('/uploads'),
              2,
              false,
            ),
            ((r) => r.method == 'HEAD', 2, true),
            ((r) => r.method == 'PATCH', 3, true),
          ]) {
        server = FakeUploadServer(events: events);
        server.intercept = (r) => match(r) ? forbidden() : null;
        await store.clear('item');
        if (resumed) {
          server.seed(uploadId(1), key: 'k', blake3: _hash, length: 10);
          await saved(path: _route(1));
        }

        final result = await run();

        expect((result as UploadFailure).kind, UploadFailureKind.forbidden);
        expect(result.retryable, isFalse);
        expect(server.seen, hasLength(requests), reason: 'no refresh or retry');
        expect(
          await store.load('item') != null,
          requests > 1,
          reason: 'state kept once there is some',
        );
      }
    });
  });
}

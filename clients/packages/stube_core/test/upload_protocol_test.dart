import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;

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

Future<void> _saved(
  InMemoryUploadStateStore store, {
  String key = 'k',
  String? path,
  String? blake3,
  int size = 10,
}) => store.save(
  'item',
  UploadState(
    blake3: blake3 ?? _hash,
    size: size,
    idempotencyKey: key,
    uploadPath: path,
  ),
);

String _route(int n) => '/api/v1/uploads/${uploadId(n)}';

/// A 201 answer to a creation, as the server gives a retry of a finished upload.
http.StreamedResponse _replay({
  String? blake3,
  int size = 10,
  int offset = 10,
  Map<String, String> extra = const {},
}) => http.StreamedResponse(
  Stream.value(
    utf8.encode(
      jsonEncode({
        'upload_id': uploadId(1),
        'blake3': blake3 ?? _hash,
        'sha256': 'aa' * 32,
        'size': size,
        'media_type': null,
        'claim_expires_at': '2031-01-01T00:00:00Z',
      }),
    ),
  ),
  201,
  headers: {
    'content-type': 'application/json',
    'location': _route(1),
    'upload-complete': '?1',
    'upload-offset': '$offset',
    ...extra,
  },
);

http.StreamedResponse _problem(int status, String type) =>
    http.StreamedResponse(
      Stream.value(
        utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
      ),
      status,
      headers: {'content-type': 'application/problem+json'},
    );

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

  test('creation_retry_reuses_the_stored_key_and_location', () async {
    await _saved(store, key: 'saved-key');
    await run(uploader());
    expect(
      server.requests('POST').last.headers['idempotency-key'],
      'saved-key',
    );
    expect(server.requests('HEAD'), hasLength(1));

    server = FakeUploadServer(events: events)
      ..seed(uploadId(9), key: 'k', blake3: _hash, length: 10);
    await _saved(store, path: _route(9));
    await run(uploader());
    expect(
      server.requests('POST').where((r) => r.path.endsWith('/uploads')),
      isEmpty,
    );
    expect(server.stored(uploadId(9)), _bytes);
  });

  test('upload_resumes_from_server_offset_after_interruption', () async {
    server.seed(
      uploadId(1),
      key: 'k',
      blake3: _hash,
      length: 10,
      stored: _bytes.sublist(0, 4),
    );
    await _saved(store, path: _route(1));

    final result = await run(uploader(chunk: 100));

    expect(result, isA<UploadCompleted>());
    expect(server.requests('HEAD'), hasLength(1));
    expect(source.opens, [(4, 6)]);
    expect(server.stored(uploadId(1)), _bytes);
  });

  test('completed_on_head_replays_the_completion', () async {
    server.seed(
      uploadId(1),
      key: 'k',
      blake3: _hash,
      length: 10,
      stored: _bytes,
      complete: true,
    );
    await _saved(store, path: _route(1));

    final result = await run(uploader());

    expect(result, isA<UploadCompleted>());
    final replay = server.requests('PATCH').single;
    expect(replay.body, isEmpty);
    expect(
      (replay.headers['upload-offset'], replay.headers['upload-complete']),
      ('10', '?1'),
    );
  });

  group('saved state that cannot be used', () {
    test(
      'saved_state_for_other_content_starts_a_new_upload_with_a_new_key',
      () async {
        for (final (blake3, size) in [('cd' * 32, 10), (_hash, 11)]) {
          await _saved(
            store,
            key: 'old-key',
            path: _route(7),
            blake3: blake3,
            size: size,
          );

          await run(uploader());

          expect(
            server.seen.map((r) => r.headers['idempotency-key']),
            isNot(contains('old-key')),
          );
          expect(
            server.seen.where((r) => r.path.contains(uploadId(7))),
            isEmpty,
          );
        }
      },
    );

    test(
      'saved_path_outside_the_route_is_discarded_without_a_request_to_it',
      () async {
        for (final bad in [
          '/LEAK-7f3a/x?q=1',
          'https://leak.example/u',
          '${_route(7)}/..',
          '/api/v1/uploads/LEAK',
        ]) {
          server = FakeUploadServer(events: events);
          await _saved(store, key: 'old-key', path: bad);

          final result = await run(uploader());

          expect(result, isA<UploadCompleted>(), reason: bad);
          expect(
            server.seen.map((r) => r.headers['idempotency-key']),
            isNot(contains('old-key')),
          );
          expect(
            server.seen.where(
              (r) => r.path.contains('LEAK') || r.path.contains('leak'),
            ),
            isEmpty,
          );
          expect('$result', isNot(contains('LEAK')));
        }
      },
    );
  });

  group('creation that finished', () {
    Future<UploadResult> replayed(
      http.StreamedResponse Function() answer, {
      int size = 10,
    }) async {
      server.intercept = (r) =>
          r.method == 'POST' && r.path.endsWith('/uploads') ? answer() : null;
      await _saved(store, size: size);
      return uploader().upload(
        itemKey: 'item',
        blake3: _hash,
        size: size,
        source: source,
      );
    }

    test('completed_creation_replay_without_upload_limit_completes_without_a_patch', () async {
      final result = await replayed(_replay);

      expect(result, isA<UploadCompleted>());
      expect(server.requests('PATCH'), isEmpty);
      expect(await store.load('item'), isNull);
    });

    test('no_duplicate_upload_after_a_completed_replay', () async {
      await replayed(_replay);

      expect(
        server.requests('POST').where((r) => r.path.endsWith('/uploads')),
        hasLength(1),
      );
      expect(server.requests('PATCH'), isEmpty);
      expect(server.requests('HEAD'), isEmpty);
    });

    test('completed_creation_replay_with_a_wrong_blake3_size_or_offset_fails_typed', () async {
      final cases = <(http.StreamedResponse Function(), UploadFailureKind)>[
        (() => _replay(blake3: 'ee' * 32), UploadFailureKind.digestMismatch),
        (() => _replay(size: 9), UploadFailureKind.contractViolation),
        (() => _replay(offset: 9), UploadFailureKind.contractViolation),
        (
          () => _replay(extra: {'location': '/LEAK-7f3a'}),
          UploadFailureKind.contractViolation,
        ),
      ];
      for (final (answer, kind) in cases) {
        server = FakeUploadServer(events: events);

        final result = await replayed(answer);

        expect((result as UploadFailure).kind, kind);
        expect('$result', isNot(contains('LEAK')));
        expect(server.requests('PATCH'), isEmpty);
        expect(
          server.requests('POST').where((r) => r.path.endsWith('/uploads')),
          hasLength(1),
        );
      }
    });

    test('incomplete_creation_still_requires_a_single_upload_limit', () async {
      server.intercept = (r) =>
          r.method == 'POST' && r.path.endsWith('/uploads')
          ? http.StreamedResponse(
              const Stream.empty(),
              201,
              headers: {
                'location': _route(1),
                'upload-complete': '?0',
                'upload-offset': '0',
              },
            )
          : null;

      final result = await run(uploader());

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.contractViolation,
      );
      expect(server.requests('PATCH'), isEmpty);
    });
  });

  group('zero bytes', () {
    Future<UploadResult> empty() => uploader().upload(
      itemKey: 'item',
      blake3: _hash,
      size: 0,
      source: BytesSource(const []),
    );

    test(
      'zero_byte_upload_creates_then_completes_with_one_empty_patch',
      () async {
        final result = await empty();

        expect(result, isA<UploadCompleted>());
        expect(server.requests('POST').last.headers['upload-length'], '0');
        final patch = server.requests('PATCH').single;
        expect(patch.body, isEmpty);
        expect(
          (patch.headers['upload-offset'], patch.headers['upload-complete']),
          ('0', '?1'),
        );
      },
    );

    test(
      'zero_byte_content_completes_from_a_replay_and_from_the_check',
      () async {
        server.intercept = (r) =>
            r.method == 'POST' && r.path.endsWith('/uploads')
            ? _replay(size: 0, offset: 0)
            : null;
        await _saved(store, size: 0);
        expect(await empty(), isA<UploadCompleted>());
        expect(server.requests('PATCH'), isEmpty);

        server = FakeUploadServer()..present.add(_hash);
        expect(await empty(), isA<UploadAlreadyPresent>());
      },
    );
  });

  test('server_digest_mismatch_maps_to_typed_digest_mismatch', () async {
    const type = 'urn:stube:problem:blobs:digest-mismatch';
    for (final method in ['POST', 'PATCH']) {
      server = FakeUploadServer(events: events);
      server.intercept = (r) =>
          r.method == method && r.path != '/api/v1/blobs/check'
          ? _problem(400, type)
          : null;
      await store.clear('item');

      final result = await run(uploader());

      expect(
        (result as UploadFailure).kind,
        UploadFailureKind.digestMismatch,
        reason: method,
      );
    }
  });

  group('errors', () {
    const leak = 'LEAK-7f3a';

    Future<UploadFailure> failingWith(
      Object Function() error, {
      Future<void>? cancel,
    }) async {
      server.intercept = (r) => r.method == 'PATCH' ? throw error() : null;
      return await uploader().upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: source,
        cancel: cancel,
      ) as UploadFailure;
    }

    test(
      'transport_errors_escape_as_typed_failures_without_their_text',
      () async {
        final cases = <(Object Function(), UploadFailureKind)>[
          (() => http.ClientException(leak), UploadFailureKind.network),
          (() => TimeoutException(leak), UploadFailureKind.network),
          (() => StateError(leak), UploadFailureKind.contractViolation),
          (() => ArgumentError(leak), UploadFailureKind.contractViolation),
          (() => http.RequestAbortedException(), UploadFailureKind.timedOut),
          (
            () => const StubeProblem(
              type: 'urn:stube:problem:unauthenticated',
              title: leak,
              status: 401,
            ),
            UploadFailureKind.authRetry,
          ),
          (
            () => const StubeProblem(
              type: 'urn:stube:problem:step-up-required',
              title: leak,
              status: 401,
            ),
            UploadFailureKind.authRetry,
          ),
        ];
        for (final (error, kind) in cases) {
          final failure = await failingWith(error);

          expect(failure.kind, kind, reason: '$failure');
          expect('$failure', isNot(contains(leak)));
        }
      },
    );

    test('another_problem_escapes_as_its_status_and_type_only', () async {
      final failure = await failingWith(
        () => const StubeProblem(
          type: 'urn:x',
          title: leak,
          status: 500,
          detail: leak,
        ),
      );

      expect('$failure', 'UploadFailure(server, status: 500, problem: urn:x)');
    });

    test('a_401_answer_without_an_auth_handler_is_an_auth_retry', () async {
      server.intercept = (r) => r.method == 'PATCH'
          ? _problem(401, 'urn:stube:problem:unauthenticated')
          : null;

      final result = await run(uploader());

      expect((result as UploadFailure).kind, UploadFailureKind.authRetry);
    });

    test(
      'caller_cancellation_yields_cancelled_not_timed_out_or_network',
      () async {
        final cancel = Completer<void>();
        final failure = await failingWith(() {
          cancel.complete();
          return http.RequestAbortedException();
        }, cancel: cancel.future);

        expect(failure.kind, UploadFailureKind.cancelled);
        expect(
          await store.load('item'),
          isNotNull,
          reason: 'a cancelled upload can be resumed',
        );
      },
    );

    test('cancellation_before_the_first_request_sends_nothing', () async {
      final result = await uploader().upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: source,
        cancel: Future.value(),
      );

      expect((result as UploadFailure).kind, UploadFailureKind.cancelled);
      expect(server.seen, isEmpty);
    });
  });

  group('append limits', () {
    Future<List<int>> chunkSizes(String limitExtra, {int chunk = 8}) async {
      server.limitExtra = limitExtra;
      await run(uploader(chunk: chunk));
      return server.requests('PATCH').map((p) => p.body.length).toList();
    }

    test('advertised_max_append_size_caps_the_chunk', () async {
      expect(await chunkSizes(', max-append-size=3'), [3, 3, 3, 1]);
    });

    test(
      'advertised_min_append_size_raises_small_chunks_but_not_the_last',
      () async {
        expect(await chunkSizes(', min-append-size=4', chunk: 2), [4, 4, 2]);
      },
    );

    test(
      'malformed_or_inconsistent_append_limits_fail_before_any_byte',
      () async {
        for (final bad in [
          ', max-append-size=',
          ', max-append-size=3, max-append-size=3',
          ', min-append-size=x',
          ', min-append-size=5, max-append-size=4',
          ', max-append-size=0',
          ', min-append-size=0, max-append-size=0',
        ]) {
          server = FakeUploadServer(events: events)..limitExtra = bad;
          await store.clear('item');

          final result = await run(uploader());

          expect(
            (result as UploadFailure).kind,
            UploadFailureKind.contractViolation,
            reason: bad,
          );
          expect(server.requests('PATCH'), isEmpty, reason: bad);
        }
      },
    );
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

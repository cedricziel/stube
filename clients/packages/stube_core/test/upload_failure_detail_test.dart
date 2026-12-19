import 'dart:convert';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));
const _leak = 'LEAK-9c1d';

http.StreamedResponse _answer(
  int status,
  String type, {
  Map<String, String> headers = const {},
  Map<String, Object?> extensions = const {},
}) => http.StreamedResponse(
  Stream.value(
    utf8.encode(
      jsonEncode({
        'type': type,
        'title': _leak,
        'status': status,
        'detail': _leak,
        ...extensions,
      }),
    ),
  ),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

void main() {
  late FakeUploadServer server;
  late BytesSource source;

  ResumableUploader uploader() => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    ),
    store: InMemoryUploadStateStore(),
    newIdempotencyKey: () => 'fresh-key',
  );

  /// The answer to the upload creation, through the real uploader.
  Future<UploadFailure> creationAnswering(
    http.StreamedResponse Function() answer,
  ) async {
    server.intercept = (r) =>
        r.method == 'POST' && r.path != '/api/v1/blobs/check' ? answer() : null;
    return await uploader().upload(
      itemKey: 'item',
      blake3: _hash,
      size: 10,
      source: source,
    ) as UploadFailure;
  }

  setUp(() {
    server = FakeUploadServer();
    source = BytesSource(_bytes);
  });

  group('a full store', () {
    test('a_507_carries_the_exhausted_scope', () async {
      for (final scope in ['account', 'household', 'instance']) {
        final failure = await creationAnswering(
          () => _answer(
            507,
            'urn:stube:problem:insufficient-storage',
            extensions: {'scope': scope},
          ),
        );

        expect(failure, isA<UploadServerFailure>(), reason: scope);
        failure as UploadServerFailure;
        expect(failure.status, 507);
        expect(failure.scope, scope);
        expect('$failure', isNot(contains(_leak)));
      }
    });

    test('an_unknown_or_misplaced_scope_is_dropped', () async {
      for (final extensions in <Map<String, Object?>>[
        {},
        {'scope': 'planet'},
        {'scope': 7},
        {'scope': _leak},
      ]) {
        final failure = await creationAnswering(
          () => _answer(
            507,
            'urn:stube:problem:insufficient-storage',
            extensions: extensions,
          ),
        ) as UploadServerFailure;
        expect(failure.scope, isNull, reason: '$extensions');
        expect('$failure', isNot(contains(_leak)));
      }
      final other = await creationAnswering(
        () => _answer(500, 'about:blank', extensions: {'scope': 'account'}),
      ) as UploadServerFailure;
      expect(other.scope, isNull, reason: 'only a 507 names a scope');
    });
  });

  group('a server that asks to wait', () {
    test('retry_after_of_a_429_and_a_503_is_kept_in_full', () async {
      for (final (status, type) in [
        (429, 'urn:stube:problem:rate-limited'),
        (503, 'urn:stube:problem:not-ready'),
      ]) {
        final failure = await creationAnswering(
          () => _answer(status, type, headers: {'retry-after': '3600'}),
        ) as UploadServerFailure;
        expect(failure.status, status);
        expect(failure.retryAfter, const Duration(seconds: 3600));
        expect(failure.retryable, isTrue);
      }
    });

    test('a_missing_or_unusable_retry_after_is_null', () async {
      for (final value in [
        null,
        '0',
        '-5',
        'soon',
        '1.5',
        '',
        '99999999999999999999',
        'Wed, 21 Oct 2026 07:28:00 GMT',
      ]) {
        final failure = await creationAnswering(
          () => _answer(
            429,
            'urn:stube:problem:rate-limited',
            headers: {'retry-after': ?value},
          ),
        ) as UploadServerFailure;
        expect(failure.retryAfter, isNull, reason: '$value');
      }
    });

    test('the_failure_text_names_the_numbers_and_leaks_nothing', () async {
      final failure = await creationAnswering(
        () => _answer(
          503,
          'urn:stube:problem:not-ready',
          headers: {'retry-after': '30'},
        ),
      );
      expect(
        '$failure',
        'UploadFailure(server, status: 503, problem: urn:stube:problem:not-ready, retryAfter: 30s)',
      );
    });
  });

  group('a file the server refuses', () {
    test('a_413_carries_the_limit_the_server_advertised', () async {
      final failure = await creationAnswering(
        () => _answer(
          413,
          'urn:stube:problem:payload-too-large',
          headers: {'upload-limit': 'max-size=1000'},
        ),
      );
      expect(failure.kind, UploadFailureKind.payloadTooLarge);
      expect((failure as UploadFailed).maxSize, 1000);
    });

    test('a_413_without_a_usable_limit_has_none', () async {
      for (final header in <String?>[
        null,
        'max-size=oops',
        'max-size=1, max-size=2',
      ]) {
        final failure = await creationAnswering(
          () => _answer(
            413,
            'urn:stube:problem:payload-too-large',
            headers: {'upload-limit': ?header},
          ),
        );
        expect(failure.kind, UploadFailureKind.payloadTooLarge);
        expect((failure as UploadFailed).maxSize, isNull, reason: '$header');
      }
    });

    test('a_creation_limit_below_the_size_reports_that_limit', () async {
      final failure = await creationAnswering(
        () => http.StreamedResponse(
          const Stream.empty(),
          201,
          headers: {
            'location': '/api/v1/uploads/${uploadId(1)}',
            'upload-offset': '0',
            'upload-limit': 'max-size=5',
          },
        ),
      );
      expect(failure.kind, UploadFailureKind.payloadTooLarge);
      expect((failure as UploadFailed).maxSize, 5);
      expect('$failure', 'UploadFailure(payloadTooLarge, maxSize: 5)');
    });
  });

  test('a_thrown_problem_carries_the_same_detail', () async {
    server.intercept = (r) =>
        r.method == 'POST' && r.path != '/api/v1/blobs/check'
        ? throw const StubeProblem(
            type: 'urn:stube:problem:insufficient-storage',
            title: _leak,
            status: 507,
            detail: _leak,
            extensions: {'scope': 'household'},
            retryAfter: Duration(seconds: 3600),
          )
        : null;
    final failure = await uploader().upload(
      itemKey: 'item',
      blake3: _hash,
      size: 10,
      source: source,
    ) as UploadServerFailure;
    expect(failure.scope, 'household');
    expect(failure.retryAfter, const Duration(seconds: 3600));
    expect('$failure', isNot(contains(_leak)));
  });

  test('the_detail_survives_the_cleanup_flag', () {
    expect(
      (const UploadFailed(
                UploadFailureKind.payloadTooLarge,
                maxSize: 7,
              ).withStateCleanupFailed()
              as UploadFailed)
          .maxSize,
      7,
    );
    final server =
        UploadServerFailure(
              status: 507,
              problemType: 'urn:x',
              scope: 'account',
              retryAfter: const Duration(seconds: 9),
            ).withStateCleanupFailed()
            as UploadServerFailure;
    expect(server.scope, 'account');
    expect(server.retryAfter, const Duration(seconds: 9));
  });
}

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/backup_problem.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/upload.dart';

final _hash = 'ab' * 32;

class _Bytes implements UploadSource {
  @override
  Stream<List<int>> open(int offset, int length) =>
      Stream.value(List.filled(length, 7));
}

/// A server whose upload creation answers [answer]; the presence check says "absent".
http.Client _transport(http.Response Function() answer) =>
    MockClient((request) async {
      if (request.url.path == '/api/v1/blobs/check') {
        return http.Response(
          jsonEncode({
            'present': <Object?>[],
            'absent': [_hash],
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return answer();
    });

http.Response _problem(
  int status,
  String type, {
  Map<String, String> headers = const {},
  Map<String, Object?> extensions = const {},
}) => http.Response(
  jsonEncode({'type': type, 'title': 't', 'status': status, ...extensions}),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

/// What a backup does about the answer to an upload creation, through the real uploader.
Future<ProblemOutcome?> _outcome(
  http.Response Function() answer, {
  int size = 10,
}) async {
  final uploader = ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: _transport(answer),
    ),
    store: InMemoryUploadStateStore(),
  );
  final result = await uploader.upload(
    itemKey: 'item',
    blake3: _hash,
    size: size,
    source: _Bytes(),
  );
  return classifyUploadFailure(
    result as UploadFailure,
    attempt: 0,
    backoff: const BackupBackoff(),
    jitter: () => 0,
  );
}

void main() {
  test('a_507_from_the_uploader_pauses_with_its_scope', () async {
    for (final scope in ['account', 'household', 'instance']) {
      final outcome = await _outcome(
        () => _problem(
          507,
          'urn:stube:problem:insufficient-storage',
          extensions: {'scope': scope},
        ),
      );
      expect(outcome, isA<PauseForStorage>(), reason: scope);
      expect((outcome as PauseForStorage).scope.name, scope);
      expect(outcome.recheckAfter, const Duration(hours: 6));
    }
  });

  test('a_507_naming_nothing_pauses_with_an_unknown_scope', () async {
    final outcome = await _outcome(
      () => _problem(507, 'urn:stube:problem:insufficient-storage'),
    );
    expect((outcome as PauseForStorage).scope, StorageScope.unknown);
  });

  test('a_413_from_the_uploader_skips_with_the_advertised_limit', () async {
    final outcome = await _outcome(
      () => _problem(
        413,
        'urn:stube:problem:payload-too-large',
        headers: {'upload-limit': 'max-size=1000'},
      ),
    );
    expect(outcome, isA<SkipTooLarge>());
    expect((outcome as SkipTooLarge).limit, 1000);
  });

  test('a_creation_limit_below_the_size_skips_with_that_limit', () async {
    final outcome = await _outcome(
      () => http.Response(
        '',
        201,
        headers: {
          'location': '/api/v1/uploads/00000000-0000-4000-8000-000000000001',
          'upload-offset': '0',
          'upload-limit': 'max-size=5',
        },
      ),
    );
    expect((outcome as SkipTooLarge).limit, 5);
  });

  test('a_429_and_a_503_from_the_uploader_wait_their_retry_after', () async {
    for (final (status, type) in [
      (429, 'urn:stube:problem:rate-limited'),
      (503, 'urn:stube:problem:not-ready'),
    ]) {
      final outcome = await _outcome(
        () => _problem(status, type, headers: {'retry-after': '3600'}),
      );
      expect(outcome, isA<WaitFor>(), reason: '$status');
      expect((outcome as WaitFor).wait, const Duration(seconds: 3600));
      expect(outcome.askedByServer, isTrue);
    }
  });

  test('a_429_without_retry_after_backs_off', () async {
    final outcome = await _outcome(
      () => _problem(429, 'urn:stube:problem:rate-limited'),
    );
    expect((outcome as WaitFor).askedByServer, isFalse);
    expect(outcome.wait, const Duration(milliseconds: 500));
  });

  test('a_busy_append_backs_off', () async {
    final outcome = await _outcome(
      () => _problem(409, 'urn:stube:problem:conflict'),
    );
    expect(outcome, isA<WaitFor>());
  });

  test('other_failures_are_left_to_their_own_handling', () async {
    expect(
      await _outcome(() => _problem(403, 'urn:stube:problem:forbidden')),
      isNull,
    );
    expect(
      await _outcome(() => _problem(400, 'urn:stube:problem:validation')),
      isNull,
    );
  });
}

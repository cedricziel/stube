import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/src/upload/exchange.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

final _hash = 'ab' * 32;

http.Response _answer(
  int status, {
  Map<String, String> headers = const {},
  Object? json,
}) => http.Response(
  json == null ? '' : jsonEncode(json),
  status,
  headers: {if (json != null) 'content-type': 'application/json', ...headers},
);

http.Response _completion({
  String? blake3,
  int size = 10,
  Map<String, String>? headers,
}) => _answer(
  201,
  headers: headers ?? {'upload-offset': '10', 'upload-complete': '?1'},
  json: {
    'upload_id': 'u1',
    'blake3': blake3 ?? _hash,
    'sha256': 'aa' * 32,
    'size': size,
    'media_type': null,
    'claim_expires_at': '2031-01-01T00:00:00Z',
  },
);

UploadFailure _failure(void Function() verify) {
  try {
    verify();
  } on UploadStop catch (stop) {
    return stop.failure;
  }
  throw StateError('no failure');
}

UploadFailureKind _kind(void Function() verify) => _failure(verify).kind;

class _Source implements UploadSource {
  _Source(this.run);

  final Stream<List<int>> Function() run;

  @override
  Stream<List<int>> open(int offset, int length) => run();
}

void main() {
  group('created', () {
    final ok = {
      'location': '/api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
      'upload-offset': '0',
      'upload-limit': 'max-size=10, max-age=60',
    };

    test('a_created_upload_yields_its_server_path', () {
      expect(
        verifyCreated(_answer(201, headers: ok), size: 10, trustOffset: true),
        '/api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
      );
    });

    test('upload_limit_below_size_fails_before_sending_bytes', () {
      final answer = _answer(
        201,
        headers: {...ok, 'upload-limit': 'max-size=5, max-age=60'},
      );

      expect(
        _kind(() => verifyCreated(answer, size: 10, trustOffset: true)),
        UploadFailureKind.payloadTooLarge,
      );
    });

    test('a_creation_must_be_a_201_with_a_server_path_at_offset_zero', () {
      for (final answer in [
        _answer(200, headers: ok),
        _answer(201, headers: {...ok, 'location': 'https://evil.example/u'}),
        _answer(201, headers: {...ok}..remove('location')),
        _answer(201, headers: {...ok, 'upload-offset': '3'}),
      ]) {
        expect(
          _kind(() => verifyCreated(answer, size: 10, trustOffset: true)),
          UploadFailureKind.contractViolation,
        );
      }
      // The replay of an earlier creation does not say where the upload is now.
      expect(
        verifyCreated(
          _answer(201, headers: {...ok, 'upload-offset': '3'}),
          size: 10,
          trustOffset: false,
        ),
        isNotEmpty,
      );
    });
  });

  group('head and appends', () {
    test('head_reports_the_offset_the_server_holds', () {
      expect(
        verifyHead(
          _answer(
            204,
            headers: {
              'upload-offset': '4',
              'upload-complete': '?0',
              'upload-length': '10',
            },
          ),
          10,
        ),
        4,
      );
    });

    test('head_answers_that_contradict_the_size_are_contract_violations', () {
      for (final headers in [
        {'upload-offset': '11', 'upload-complete': '?0'},
        {'upload-offset': '4', 'upload-complete': '?1'},
        {'upload-offset': '4', 'upload-complete': '?0', 'upload-length': '9'},
        {'upload-complete': '?0'},
      ]) {
        expect(
          _kind(() => verifyHead(_answer(204, headers: headers), 10)),
          UploadFailureKind.contractViolation,
        );
      }
    });

    test('an_append_must_report_the_offset_it_reached', () {
      final reached = {'upload-offset': '4', 'upload-complete': '?0'};

      expect(verifyAppended(_answer(204, headers: reached), 4), 4);
      expect(
        _kind(() => verifyAppended(_answer(204, headers: reached), 8)),
        UploadFailureKind.offsetMismatch,
      );
      expect(
        _kind(
          () => verifyAppended(
            _answer(
              204,
              headers: {'upload-offset': '4', 'upload-complete': '?1'},
            ),
            4,
          ),
        ),
        UploadFailureKind.contractViolation,
      );
      expect(
        _kind(() => verifyAppended(_answer(201, headers: reached), 4)),
        UploadFailureKind.contractViolation,
      );
    });

    test('statuses_map_to_what_to_do_next', () {
      expect(
        _kind(() => refuseAnswer(_answer(409))),
        UploadFailureKind.offsetMismatch,
      );
      expect(
        _kind(() => refuseAnswer(_answer(404))),
        UploadFailureKind.uploadGone,
      );
      expect(
        _kind(() => refuseAnswer(_answer(410))),
        UploadFailureKind.uploadGone,
      );
      expect(
        _kind(() => refuseAnswer(_answer(413))),
        UploadFailureKind.payloadTooLarge,
      );
      final server =
          _failure(() => refuseAnswer(_answer(503))) as UploadServerFailure;
      expect((server.status, server.problemType), (503, 'about:blank'));
    });
  });

  group('completion', () {
    test('a_matching_completion_is_returned', () {
      expect(verifyCompleted(_completion(), _hash, 10).uploadId, 'u1');
    });

    test('completion_with_another_blake3_fails_with_digest_mismatch', () {
      expect(
        _kind(() => verifyCompleted(_completion(blake3: 'cd' * 32), _hash, 10)),
        UploadFailureKind.digestMismatch,
      );
    });

    test('completion_with_another_size_fails', () {
      expect(
        _kind(() => verifyCompleted(_completion(size: 9), _hash, 10)),
        UploadFailureKind.contractViolation,
      );
    });

    test(
      'a_completion_without_the_complete_marker_or_the_final_offset_fails',
      () {
        for (final headers in [
          {'upload-offset': '10', 'upload-complete': '?0'},
          {'upload-offset': '9', 'upload-complete': '?1'},
          <String, String>{},
        ]) {
          expect(
            _kind(
              () => verifyCompleted(_completion(headers: headers), _hash, 10),
            ),
            UploadFailureKind.contractViolation,
          );
        }
        expect(
          _kind(
            () => verifyCompleted(
              _answer(
                201,
                headers: {'upload-offset': '10', 'upload-complete': '?1'},
              ),
              _hash,
              10,
            ),
          ),
          UploadFailureKind.contractViolation,
        );
      },
    );
  });

  group('calls', () {
    test('transport_errors_become_kinds_without_their_text', () async {
      Future<UploadFailure> failing(Object error) async {
        try {
          await callUpload<void>(() async => throw error);
        } on UploadStop catch (stop) {
          return stop.failure;
        }
        throw StateError('no failure');
      }

      expect(
        (await failing(http.ClientException('secret-bytes'))).kind,
        UploadFailureKind.network,
      );
      expect(
        (await failing(TimeoutException('secret-bytes'))).kind,
        UploadFailureKind.timedOut,
      );
      final problem = await failing(
        const StubeProblem(type: 'urn:x', title: 'secret-bytes', status: 500),
      );
      expect('$problem', isNot(contains('secret')));
      expect(problem.kind, UploadFailureKind.server);
    });

    test(
      'a_source_failure_is_reported_instead_of_what_the_transport_threw',
      () async {
        final guard = SourceGuard();
        final body = guard.bind(
          _Source(() => Stream.error(StateError('secret-bytes'))),
          0,
          4,
        );

        await expectLater(
          callUpload<void>(() => body.drain<void>(), guard: guard),
          throwsA(isA<UploadStop>()),
        );
        expect(guard.failure!.kind, UploadFailureKind.sourceUnreadable);
      },
    );

    test('a_source_that_yields_the_wrong_length_is_source_changed', () async {
      for (final (yielded, declared) in [(3, 4), (5, 4)]) {
        final guard = SourceGuard();
        final body = guard.bind(
          _Source(() => Stream.value(List.filled(yielded, 1))),
          0,
          declared,
        );

        await expectLater(body.drain<void>(), throwsA(anything));

        expect(
          guard.failure!.kind,
          UploadFailureKind.sourceChanged,
          reason: '$yielded of $declared',
        );
      }
      final exact = SourceGuard();
      await exact
          .bind(_Source(() => Stream.value([1, 2, 3, 4])), 0, 4)
          .drain<void>();
      expect(exact.failure, isNull);
    });
  });
}

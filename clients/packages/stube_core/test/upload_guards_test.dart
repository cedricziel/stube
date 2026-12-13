import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/src/upload/exchange.dart';
import 'package:stube_core/src/upload/wire.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

const _route = '/api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b';
final _hash = 'ab' * 32;

http.Response _created(Map<String, String> headers) =>
    http.Response('', 201, headers: headers);

UploadFailure _failure(void Function() verify) {
  try {
    verify();
  } on UploadStop catch (stop) {
    return stop.failure;
  }
  throw StateError('no failure');
}

void main() {
  group('route', () {
    test('upload_route_accepts_only_the_servers_lowercase_uuid_route', () {
      expect(isUploadRoute(_route), isTrue);
      for (final bad in [
        '',
        '/',
        '/api/v1/uploads',
        '/api/v1/uploads/',
        '$_route/',
        '$_route?x=1',
        '$_route#f',
        '$_route\n',
        '$_route ',
        ' $_route',
        '$_route/../x',
        '/api/v1/uploads/../uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        '/api/v1/uploads/./0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        '//api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        '/api/v1//uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        '/api/v1/uploads/0190A1B2-C3D4-7E5F-8A9B-0C1D2E3F4A5B',
        '/api/v1/uploads/0190a1b2c3d47e5f8a9b0c1d2e3f4a5b',
        '/api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5%62',
        '\\api\\v1\\uploads\\0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        'https://evil.example$_route',
        '/api/v1/uploads/u1',
        '/api/v1/blobs/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b',
        '/api/v1/uploads/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b\t',
      ]) {
        expect(isUploadRoute(bad), isFalse, reason: bad);
      }
    });

    test('a_created_location_outside_the_route_is_a_contract_violation', () {
      for (final bad in [
        '/api/v1/uploads/u1',
        '$_route?x=1',
        'https://x.example$_route',
      ]) {
        final answer = _created({
          'location': bad,
          'upload-offset': '0',
          'upload-limit': 'max-size=10',
        });

        final failure = _failure(
          () => verifyCreated(answer, size: 10, trustOffset: true),
        );

        expect(failure.kind, UploadFailureKind.contractViolation, reason: bad);
        expect('$failure', isNot(contains('example')));
      }
    });
  });

  group('limit', () {
    Map<String, String> limited(String? limit) => {
      'location': _route,
      'upload-offset': '0',
      'upload-limit': ?limit,
    };

    test('upload_limit_must_be_one_unambiguous_max_size', () {
      for (final bad in [
        null,
        '',
        'max-age=60',
        'max-size=',
        'max-size=ten',
        'max-size=-1',
        'max-size=1e3',
        'max-size=10, max-size=10',
        'max-size=10, max-size=99',
        'max-size=10, max-age=60, max-size=10',
      ]) {
        final failure = _failure(
          () => verifyCreated(
            _created(limited(bad)),
            size: 10,
            trustOffset: true,
          ),
        );
        expect(
          failure.kind,
          UploadFailureKind.contractViolation,
          reason: '$bad',
        );
      }
    });

    test(
      'a_limit_below_the_size_is_payload_too_large_and_a_sufficient_one_passes',
      () {
        final low = _failure(
          () => verifyCreated(
            _created(limited('max-size=9, max-age=60')),
            size: 10,
            trustOffset: true,
          ),
        );

        expect(low.kind, UploadFailureKind.payloadTooLarge);
        expect(
          verifyCreated(
            _created(limited('max-age=60, max-size=10')),
            size: 10,
            trustOffset: true,
          ),
          _route,
        );
      },
    );

    test('a_replayed_creation_needs_the_same_unambiguous_limit', () {
      final failure = _failure(
        () => verifyCreated(
          _created(limited(null)),
          size: 10,
          trustOffset: false,
        ),
      );

      expect(failure.kind, UploadFailureKind.contractViolation);
    });
  });

  group('input', () {
    test('upload_input_must_be_a_lowercase_blake3_and_a_bounded_size', () {
      expect(isValidUploadInput(_hash, 0), isTrue);
      expect(isValidUploadInput(_hash, maxUploadSize), isTrue);
      expect(isValidUploadInput(_hash, -1), isFalse);
      expect(isValidUploadInput(_hash, maxUploadSize + 1), isFalse);
      for (final bad in [
        '',
        'ab' * 31,
        'ab' * 33,
        'AB' * 32,
        'zz' * 32,
        '${'ab' * 31}a\n',
      ]) {
        expect(isValidUploadInput(bad, 1), isFalse, reason: bad);
      }
    });

    test('invalid_input_is_a_failure_that_no_retry_fixes', () {
      expect(
        const UploadFailed(UploadFailureKind.invalidInput).retryable,
        isFalse,
      );
    });
  });

  group('redaction', () {
    const leak = 'LEAK-7f3a';

    test('failures_never_contain_paths_locations_or_completion_fields', () {
      final completion = http.Response(
        jsonEncode({
          'upload_id': '$leak-id',
          'blake3': 'ee' * 32,
          'sha256': 'dd' * 32,
          'size': 9,
          'media_type': leak,
          'claim_expires_at': '2099-12-31T23:59:59Z',
        }),
        201,
        headers: {
          'content-type': 'application/json',
          'upload-offset': '10',
          'upload-complete': '?1',
          'location': '/$leak',
        },
      );
      final badLocation = _created({
        'location': '/$leak/x?q=$leak',
        'upload-limit': 'max-size=10',
      });
      final problem = http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:x',
          'title': leak,
          'detail': leak,
          'status': 500,
        }),
        500,
        headers: {
          'content-type': 'application/problem+json',
          'location': '/$leak',
        },
      );

      final failures = [
        _failure(() => verifyCompleted(completion, _hash, 10)),
        _failure(() => verifyCompleted(completion, 'ee' * 32, 10)),
        _failure(() => verifyCreated(badLocation, size: 10, trustOffset: true)),
        _failure(() => verifyHead(badLocation, 10)),
        _failure(() => refuseAnswer(problem)),
      ];

      for (final failure in failures) {
        final text = [
          '$failure',
          failure.kind.name,
          if (failure is UploadServerFailure)
            '${failure.status} ${failure.problemType}',
        ].join(' ');
        for (final secret in [leak, 'ee' * 32, 'dd' * 32, '2099']) {
          expect(text, isNot(contains(secret)), reason: '$failure');
        }
      }
      expect(failures[0].kind, UploadFailureKind.digestMismatch);
      expect(failures[1].kind, UploadFailureKind.contractViolation);
    });
  });
}

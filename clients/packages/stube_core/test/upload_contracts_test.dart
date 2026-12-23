import 'package:stube_core/src/upload/wire.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

void main() {
  group('state store', () {
    final state = UploadState(
      blake3: 'ab' * 32,
      size: 10,
      idempotencyKey: 'key-1',
    );

    test('upload_state_store_saves_loads_and_clears_per_item', () async {
      final store = InMemoryUploadStateStore();
      expect(await store.load('a'), isNull);

      await store.save('a', state);
      await store.save('b', state.withUploadPath('/api/v1/uploads/u1'));

      expect(await store.load('a'), state);
      expect((await store.load('b'))!.uploadPath, '/api/v1/uploads/u1');
      await store.clear('a');
      expect(await store.load('a'), isNull);
      expect(await store.load('b'), isNotNull);
    });

    test('upload_state_keeps_the_key_out_of_its_text', () {
      expect('${state.withUploadPath('/x')}', isNot(contains('key-1')));
    });
  });

  group('failures', () {
    test('failure_text_shows_the_kind_and_safe_numbers_only', () {
      final failure = UploadServerFailure(
        status: 503,
        problemType: 'urn:stube:problem:unavailable',
      );

      expect(
        '$failure',
        'UploadFailure(server, status: 503, problem: urn:stube:problem:unavailable)',
      );
      expect(
        '${const UploadFailed(UploadFailureKind.network)}',
        'UploadFailure(network)',
      );
    });

    test('server_failure_drops_a_problem_type_that_is_not_a_plain_uri', () {
      for (final hostile in ['a b', 'x\n', 'é', 'a' * 201, '']) {
        expect(
          UploadServerFailure(status: 500, problemType: hostile).problemType,
          'about:blank',
          reason: hostile,
        );
      }
    });

    test('a_plain_failure_never_claims_the_server_kind', () {
      expect(
        const UploadFailed(UploadFailureKind.server).kind,
        UploadFailureKind.contractViolation,
      );
    });

    test('failures_are_retryable_when_a_later_call_can_succeed', () {
      const retryable = {
        UploadFailureKind.network,
        UploadFailureKind.offsetMismatch,
        UploadFailureKind.uploadGone,
        UploadFailureKind.sessionUnavailable,
        UploadFailureKind.authRetry,
        UploadFailureKind.stateUnavailable,
        UploadFailureKind.busy,
        UploadFailureKind.handedOver,
        UploadFailureKind.timedOut,
      };
      for (final kind in UploadFailureKind.values) {
        if (kind == UploadFailureKind.server) continue;
        expect(
          UploadFailed(kind).retryable,
          retryable.contains(kind),
          reason: '$kind',
        );
      }
      expect(
        UploadServerFailure(status: 503, problemType: '').retryable,
        isTrue,
      );
      expect(
        UploadServerFailure(status: 429, problemType: '').retryable,
        isTrue,
      );
      expect(
        UploadServerFailure(status: 422, problemType: '').retryable,
        isFalse,
      );
    });
  });

  group('wire', () {
    test('upload_offsets_are_strict_non_negative_integers', () {
      expect(parseUploadInt('0'), 0);
      expect(parseUploadInt('4096'), 4096);
      for (final bad in [
        null,
        '',
        '-1',
        '1.5',
        '1e3',
        ' 1',
        '0x10',
        '9' * 20,
      ]) {
        expect(parseUploadInt(bad), isNull, reason: '$bad');
      }
    });

    test('upload_complete_is_a_structured_boolean', () {
      expect(parseUploadComplete('?1'), isTrue);
      expect(parseUploadComplete('?0'), isFalse);
      for (final bad in [null, '', '1', 'true', '?2']) {
        expect(parseUploadComplete(bad), isNull, reason: '$bad');
      }
    });

    test('upload_limit_yields_its_max_size', () {
      expect(parseMaxSize('max-size=100, max-age=3600'), 100);
      expect(parseMaxSize('max-age=3600, max-size=7'), 7);
      expect(parseMaxSize('max-age=3600'), isNull);
      expect(parseMaxSize('max-size=-1'), isNull);
      expect(parseMaxSize(null), isNull);
    });

    test('location_must_be_one_server_path', () {
      expect(isServerPath('/api/v1/uploads/u1'), isTrue);
      for (final bad in [
        'https://evil.example/x',
        '//evil.example/x',
        'api/v1/x',
        '/a b',
        '/a\\b',
        '/a\nb',
        '',
      ]) {
        expect(isServerPath(bad), isFalse, reason: bad);
      }
    });
  });
}

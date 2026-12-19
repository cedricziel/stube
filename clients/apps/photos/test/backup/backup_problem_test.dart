import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_problem.dart';
import 'package:stube_core/stube_core.dart';

StubeProblem _problem(
  int status,
  String type, {
  Duration? retryAfter,
  Map<String, Object?> extensions = const {},
}) => StubeProblem(
  type: type,
  title: 'title',
  status: status,
  extensions: extensions,
  retryAfter: retryAfter,
);

const _insufficient = 'urn:stube:problem:insufficient-storage';
const _tooLarge = 'urn:stube:problem:payload-too-large';
const _rateLimited = 'urn:stube:problem:rate-limited';
const _notReady = 'urn:stube:problem:not-ready';
const _conflict = 'urn:stube:problem:conflict';

void main() {
  // A fixed jitter source: the half of the delay that is random takes this share.
  double Function() unit(double share) =>
      () => share;
  const backoff = BackupBackoff();

  group('a full store', () {
    test('insufficient_storage_pauses_with_scope', () {
      for (final scope in StorageScope.values.where(
        (s) => s != StorageScope.unknown,
      )) {
        final outcome = classifyBackupProblem(
          _problem(507, _insufficient, extensions: {'scope': scope.name}),
          attempt: 0,
          backoff: backoff,
          jitter: unit(0),
        );
        expect(outcome, isA<PauseForStorage>(), reason: scope.name);
        outcome as PauseForStorage;
        expect(outcome.scope, scope);
        expect(outcome.recheckAfter, const Duration(hours: 6));
      }
    });

    test('insufficient_storage_without_a_known_scope_still_pauses', () {
      for (final extensions in <Map<String, Object?>>[
        {},
        {'scope': 'planet'},
        {'scope': 7},
      ]) {
        final outcome = classifyBackupProblem(
          _problem(507, _insufficient, extensions: extensions),
          attempt: 0,
          backoff: backoff,
          jitter: unit(0),
        );
        expect(outcome, isA<PauseForStorage>());
        expect((outcome as PauseForStorage).scope, StorageScope.unknown);
      }
    });
  });

  group('a file the server refuses', () {
    test('payload_too_large_skips_item', () {
      final outcome = classifyBackupProblem(
        _problem(413, _tooLarge),
        attempt: 0,
        backoff: backoff,
        jitter: unit(0),
        uploadLimit: 64 * 1024 * 1024 * 1024,
      );
      expect(outcome, isA<SkipTooLarge>());
      expect((outcome as SkipTooLarge).limit, 64 * 1024 * 1024 * 1024);
    });

    test('payload_too_large_without_a_known_limit_still_skips', () {
      final outcome = classifyBackupProblem(
        _problem(413, _tooLarge),
        attempt: 3,
        backoff: backoff,
        jitter: unit(0),
      );
      expect((outcome as SkipTooLarge).limit, isNull);
    });
  });

  group('a server that asks to wait', () {
    test('rate_limited_waits_retry_after', () {
      final outcome = classifyBackupProblem(
        _problem(429, _rateLimited, retryAfter: const Duration(seconds: 42)),
        attempt: 5,
        backoff: backoff,
        jitter: unit(1),
      );
      expect(outcome, isA<WaitFor>());
      expect((outcome as WaitFor).wait, const Duration(seconds: 42));
      expect(outcome.askedByServer, isTrue);
    });

    test('not_ready_waits_retry_after', () {
      final outcome = classifyBackupProblem(
        _problem(503, _notReady, retryAfter: const Duration(seconds: 7)),
        attempt: 0,
        backoff: backoff,
        jitter: unit(1),
      );
      expect((outcome as WaitFor).wait, const Duration(seconds: 7));
    });

    test('a_long_retry_after_is_honoured_not_capped', () {
      for (final problem in [
        _problem(429, _rateLimited, retryAfter: const Duration(seconds: 3600)),
        _problem(503, _notReady, retryAfter: const Duration(seconds: 3600)),
      ]) {
        final outcome = classifyBackupProblem(
          problem,
          attempt: 0,
          backoff: backoff,
          jitter: unit(0),
        );
        outcome as WaitFor;
        expect(outcome.wait, const Duration(seconds: 3600));
        expect(outcome.askedByServer, isTrue);
        expect(outcome.wait, greaterThan(backoff.cap));
      }
    });

    test('a_zero_or_missing_retry_after_backs_off_instead', () {
      for (final retryAfter in <Duration?>[
        null,
        Duration.zero,
        const Duration(seconds: -5),
      ]) {
        final outcome = classifyBackupProblem(
          _problem(503, _notReady, retryAfter: retryAfter),
          attempt: 2,
          backoff: backoff,
          jitter: unit(0),
        );
        expect(outcome, isA<WaitFor>());
        outcome as WaitFor;
        expect(outcome.askedByServer, isFalse);
        expect(outcome.wait, const Duration(seconds: 2)); // 4 s ceiling, half
      }
    });
  });

  group('a request to try again', () {
    test('server_errors_and_a_busy_append_back_off', () {
      for (final problem in [
        _problem(500, 'about:blank'),
        _problem(502, 'about:blank'),
        _problem(504, 'about:blank'),
        _problem(409, _conflict),
      ]) {
        final outcome = classifyBackupProblem(
          problem,
          attempt: 0,
          backoff: backoff,
          jitter: unit(0),
        );
        expect(outcome, isA<WaitFor>(), reason: '${problem.status}');
        expect((outcome as WaitFor).askedByServer, isFalse);
      }
    });

    test('other_answers_are_left_to_their_own_handling', () {
      for (final problem in [
        _problem(400, 'urn:stube:problem:validation'),
        _problem(403, 'urn:stube:problem:forbidden'),
        _problem(404, 'urn:stube:problem:not-found'),
        _problem(
          409,
          'https://iana.org/assignments/http-problem-types#mismatching-upload-offset',
        ),
      ]) {
        expect(
          classifyBackupProblem(
            problem,
            attempt: 0,
            backoff: backoff,
            jitter: unit(0),
          ),
          isNull,
          reason: '${problem.status} ${problem.type}',
        );
      }
    });
  });

  group('the backoff', () {
    test('doubles_from_one_second_and_caps_at_fifteen_minutes', () {
      final ceilings = [
        for (var attempt = 0; attempt < 14; attempt++)
          backoff.delay(attempt, jitter: unit(1)),
      ];
      expect(ceilings.first, const Duration(seconds: 1));
      expect(ceilings[1], const Duration(seconds: 2));
      expect(ceilings[9], const Duration(seconds: 512));
      expect(ceilings[10], const Duration(minutes: 15));
      expect(ceilings.last, const Duration(minutes: 15));
    });

    test('jitter_keeps_between_half_and_all_of_the_ceiling', () {
      expect(backoff.delay(4, jitter: unit(0)), const Duration(seconds: 8));
      expect(backoff.delay(4, jitter: unit(0.5)), const Duration(seconds: 12));
      expect(backoff.delay(4, jitter: unit(1)), const Duration(seconds: 16));
    });

    test('a_huge_attempt_number_cannot_overflow', () {
      expect(backoff.delay(100000, jitter: unit(1)), backoff.cap);
      expect(backoff.delay(100000, jitter: unit(0)), backoff.cap ~/ 2);
    });

    test('a_negative_attempt_is_the_first', () {
      expect(backoff.delay(-3, jitter: unit(1)), const Duration(seconds: 1));
    });
  });
}

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_problem.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/step_failure.dart';
import 'package:stube_core/upload.dart';

import 'support.dart';

UploadFailure server(
  int status, {
  Duration? retryAfter,
  String? scope,
  int? maxSize,
}) => UploadServerFailure(
  status: status,
  problemType: 'urn:stube:problem:x',
  retryAfter: retryAfter,
  scope: scope,
);

double full() => 1;

void main() {
  group('one table for the link and the upload', () {
    test('rate_limited_waits_for_retry_after', () {
      final action = actionFor(
        server(429, retryAfter: const Duration(seconds: 42)),
        attempts: 3,
      ) as StepRetry;

      expect(action.reason, 'rate_limited');
      expect(action.after, const Duration(seconds: 42));
    });

    test('rate_limited_without_a_time_backs_off', () {
      final action =
          actionFor(server(429), attempts: 2, jitter: full) as StepRetry;

      expect(action.after, const Duration(seconds: 4));
    });

    test('insufficient_storage_pauses_naming_the_scope', () {
      for (final scope in ['account', 'household', 'instance']) {
        final action = actionFor(server(507, scope: scope), attempts: 0);
        expect((action as StepRetry).reason, 'insufficient_storage:$scope');
        expect(action.after, storageRecheckAfter);
        expect(action.after, const Duration(hours: 6), reason: 'D17');
      }
      expect(
        (actionFor(server(507), attempts: 0) as StepRetry).reason,
        'insufficient_storage',
      );
      expect(
        (actionFor(
          server(507, scope: 'planet'),
          attempts: 0,
        ) as StepRetry).reason,
        'insufficient_storage',
        reason: 'only a known scope is named',
      );
    });

    test('payload_too_large_skips_the_item', () {
      final fromStatus = actionFor(server(413), attempts: 0) as StepSkip;
      expect(fromStatus.reason, 'too_large');
      final fromKind = actionFor(
        const UploadFailed(UploadFailureKind.payloadTooLarge, maxSize: 1000),
        attempts: 0,
      ) as StepSkip;
      expect(fromKind.reason, 'too_large');
      expect(fromKind.maxSize, 1000);
    });

    test('unauthenticated_after_refresh_waits_for_sign_in', () {
      expect(
        actionFor(
          const UploadFailed(UploadFailureKind.signInRequired),
          attempts: 0,
        ),
        isA<StepWaitForSignIn>(),
      );
      expect(actionFor(server(401), attempts: 0), isA<StepWaitForSignIn>());
      expect(
        (actionFor(
          const UploadFailed(UploadFailureKind.authRetry),
          attempts: 0,
        ) as StepRetry).reason,
        'auth_retry',
      );
    });

    test('a_refusal_holds_for_access', () {
      expect(
        (actionFor(server(403), attempts: 0) as StepHold).reason,
        'access',
      );
      expect(
        (actionFor(
          const UploadFailed(UploadFailureKind.forbidden),
          attempts: 0,
        ) as StepHold).reason,
        'access',
      );
    });

    test('connection_faults_and_server_errors_back_off', () {
      for (final failure in [
        const UploadFailed(UploadFailureKind.network),
        const UploadFailed(UploadFailureKind.timedOut),
        server(503),
        server(500),
        server(408),
      ]) {
        final action = actionFor(failure, attempts: 1, jitter: full);
        expect(action, isA<StepRetry>(), reason: '$failure');
        expect((action as StepRetry).after, const Duration(seconds: 2));
      }
      expect(
        (actionFor(
          server(503, retryAfter: const Duration(seconds: 7)),
          attempts: 5,
        ) as StepRetry).after,
        const Duration(seconds: 7),
      );
    });

    test('an_answer_outside_the_protocol_holds_the_item', () {
      expect(
        (actionFor(server(400), attempts: 0) as StepHold).reason,
        'unconfirmed',
      );
      expect(
        (actionFor(
          const UploadFailed(UploadFailureKind.contractViolation),
          attempts: 0,
        ) as StepHold).reason,
        'unconfirmed',
      );
    });

    test(
      'backoff_is_the_backups_with_half_of_it_random_cut_at_two_minutes',
      () {
        expect(
          [for (var i = 0; i < 4; i++) backoff(i, jitter: full).inSeconds],
          [1, 2, 4, 8],
        );
        expect(backoff(2, jitter: () => 0), const Duration(seconds: 2));
        expect(backoff(30, jitter: full), longestWait);
        expect(longestWait, const Duration(minutes: 2));
        expect(backoff(-1, jitter: full), const Duration(seconds: 1));
      },
    );

    test('a_servers_own_wait_is_honoured_in_full', () {
      final action = actionFor(
        server(429, retryAfter: const Duration(hours: 2)),
        attempts: 0,
      ) as StepRetry;

      expect(action.after, const Duration(hours: 2));
    });
  });

  group('a step write names the item as it was', () {
    late ImportQueue queue;
    setUp(() async {
      queue = await openQueue(newKey: countingKeys());
      await batch(queue);
      await item(queue);
      await queue.recordHash('i1', blake3: hash, size: 42);
      await queue.decide(
        'i1',
        ifCreateKey: (await queue.item('i1'))!.createKey,
        state: 'linking',
      );
    });
    tearDown(() => queue.close());

    test('a_restaged_item_refuses_every_step_write', () async {
      final id = await queue.identity('i1');
      await queue.restage('i1', size: 42);

      for (final write in [
        queue.recordLinked('i1', identity: id, fileId: 'f'),
        queue.holdStep('i1', identity: id, step: 'linking', reason: 'access'),
        queue.skipStep(
          'i1',
          identity: id,
          step: 'linking',
          reason: 'too_large',
        ),
        queue.parkStep(
          'i1',
          identity: id,
          step: 'linking',
          reason: 'x',
          retryAt: null,
        ),
      ]) {
        expect(await write, PlanWrite.stale);
      }
      expect(
        await queue.sendToUpload('i1', identity: id, body: CreateBody.fail),
        UploadSend.stale,
      );
      expect((await queue.item('i1'))!.state, 'staged');
    });

    test('a_step_write_is_refused_outside_its_states', () async {
      final id = await queue.identity('i1');
      await queue.holdStep(
        'i1',
        identity: id,
        step: 'linking',
        reason: 'access',
      );

      expect(
        await queue.recordLinked('i1', identity: id, fileId: 'f'),
        PlanWrite.alreadyDecided,
      );
      expect(
        await queue.sendToUpload('i1', identity: id, body: CreateBody.fail),
        UploadSend.stale,
      );
    });

    test('parking_counts_attempts_and_keeps_the_step', () async {
      final id = await queue.identity('i1');

      await queue.parkStep(
        'i1',
        identity: id,
        step: 'linking',
        reason: 'a',
        retryAt: t0,
      );
      await queue.parkStep(
        'i1',
        identity: id,
        step: 'linking',
        reason: 'b',
        retryAt: null,
      );

      final r = (await queue.item('i1'))!;
      expect(r.state, 'linking');
      expect(r.attempts, 2);
      expect(r.reason, 'b');
      expect(r.nextAttemptAt, isNull);
    });
  });
}

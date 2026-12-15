import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show reply;

typedef _T = DiscoveryTrigger;

http.StreamedResponse _limited(int seconds) =>
    reply(429, '', {'retry-after': '$seconds'});

/// A bound round that gets a 429 with `Retry-After: [seconds]` at t=0 (request index 0).
void _rateLimited(Rig rig, {int seconds = 1, String origin = hostX}) {
  rig.bind(origin);
  rig.held[rig.held.length - 1].complete(_limited(seconds));
  rig.flush();
}

void main() {
  group('row 3: a Retry-After hold', () {
    for (final (millis, held) in [
      (500, true),
      (999, true),
      (1000, false),
      (1500, false),
    ]) {
      test(
        'a_foreground_at_${millis}_ms_of_a_1_s_hold_is_${held ? 'held_and_sends_nothing' : 'row_7_and_sends_because_a_rate_limited_round_is_never_reused'}',
        () {
          withRig((rig) {
            _rateLimited(rig);
            expect(
              rig.availability.snapshot.status,
              DiscoveryStatus.failed,
              reason: 'a 429 round is not held, it failed',
            );
            rig.advance(Duration(milliseconds: millis));
            final before = rig.availability.snapshot;
            final out = rig.refresh(_T.foreground);
            rig.flush();
            expect(rig.requests, held ? 1 : 2);
            if (held) {
              expect(out.result!.held, isTrue);
              expect(out.result!.heldUntil, t0.add(const Duration(seconds: 1)));
              expect(out.result!.discarded || out.result!.confirms, isFalse);
              expect(out.result!.shared, isNull);
              expect(identical(rig.availability.snapshot, before), isTrue);
            } else {
              expect(
                rig.availability.snapshot.status,
                DiscoveryStatus.pending,
                reason: 'inside 2 s of the 429 round, but never reused',
              );
            }
          });
        },
      );
    }

    test(
      'a_held_manual_retry_sends_nothing_changes_nothing_and_emits_nothing',
      () {
        withRig((rig) {
          _rateLimited(rig, seconds: 30);
          final before = rig.availability.snapshot;
          final events = <DiscoverySnapshot>[];
          rig.availability.snapshots.listen(events.add);
          final out = rig.refresh(_T.manualRetry);
          rig.flush();
          expect(rig.requests, 1);
          expect(out.count, 1);
          expect(out.result!.held, isTrue);
          expect(out.result!.heldUntil, t0.add(const Duration(seconds: 30)));
          expect(identical(rig.availability.snapshot, before), isTrue);
          expect(events, isEmpty);
        });
      },
    );

    for (final status in [429, 503]) {
      for (final header in [null, 'soon']) {
        test(
          'a_${status}_with_${header == null ? 'no' : 'an_unparsable'}_retry_after_sets_no_hold_and_the_next_trigger_sends_at_once',
          () {
            withRig((rig) {
              rig.bind(hostX);
              rig.held[0].complete(reply(status, '', {'retry-after': ?header}));
              rig.flush();
              expect(rig.availability.snapshot.status, DiscoveryStatus.failed);
              final fg = rig.refresh(_T.foreground);
              expect(rig.requests, 2, reason: 'row 7, not held, not reused');
              expect(fg.count, 0);
              expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
            });
          },
        );
      }
    }

    for (final status in [500, 404, 429]) {
      test(
        'a_failed_round_sends_one_request_and_schedules_no_timer_for_$status',
        () {
          withRig((rig) {
            rig.bind(hostX);
            rig.answer(0, status);
            rig.flush();
            expect(rig.requests, 1);
            expect(rig.async.pendingTimers, isEmpty);
            rig.advance(const Duration(minutes: 20));
            expect(rig.requests, 1, reason: 'nothing retries on its own');
          });
        },
      );
    }

    test('advancing_the_clock_past_the_deadline_alone_sends_nothing_and_the_next_trigger_sends_one_request', () {
      withRig((rig) {
        _rateLimited(rig, seconds: 30);
        rig.advance(const Duration(minutes: 5));
        expect(rig.requests, 1, reason: 'no timer ends a hold');
        expect(rig.async.pendingTimers, isEmpty);
        rig.refresh(_T.foreground);
        expect(rig.requests, 2);
      });
    });

    test(
      'a_foreground_after_the_window_but_before_the_deadline_is_still_held',
      () {
        withRig((rig) {
          _rateLimited(rig, seconds: 30);
          rig.advance(const Duration(seconds: 3));
          final fg = rig.refresh(_T.foreground);
          rig.flush();
          expect(rig.requests, 1);
          expect(fg.result!.heldUntil, t0.add(const Duration(seconds: 30)));
        });
      },
    );

    test('a_held_bind_ends_failed_rate_limited_with_the_confirmation_cleared_and_sends_nothing', () {
      withRig((rig) {
        rig.respondOk();
        rig.bind(hostX);
        rig.flush();
        rig.respond = null;
        rig.advance(const Duration(seconds: 3));
        rig.refresh(_T.manualRetry);
        rig.held[0].complete(_limited(60));
        rig.flush();
        expect(rig.availability.snapshot.confirmation, isNull);
        final sent = rig.requests;
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        final out = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, t0.add(const Duration(seconds: 63)));
        expect(snapshot.confirmation, isNull);
        expect(snapshot.identity!.accountKey, 'b');
        expect(rig.requests, sent);
        rig.flush();
        expect(out.result!.heldUntil, snapshot.retryAt);
        expect(out.result!.confirms || out.result!.discarded, isFalse);
        expect(events, hasLength(1));
        rig.advance(const Duration(seconds: 61));
        rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        expect(rig.requests, sent + 1, reason: 'the deadline passed: row 7');
      });
    });

    test(
      'a_hold_keeps_to_its_origin_and_outlives_the_account_and_the_generation',
      () {
        withRig((rig) {
          _rateLimited(rig, seconds: 60);
          rig.bind(hostY);
          expect(rig.requests, 2, reason: 'another origin has no hold');
          final out = rig.bind(hostX, account: 'c', trigger: _T.accountChange);
          rig.flush();
          expect(rig.requests, 2);
          expect(out.result!.heldUntil, t0.add(const Duration(seconds: 60)));
        });
      },
    );

    test('an_account_switch_while_another_origin_is_held_clears_the_confirmation_and_the_hold_stays_on_its_own_origin', () {
      withRig((rig) {
        _rateLimited(rig, seconds: 60);
        final y = rig.bind(hostY);
        rig.answerOk(1, hostY, {'search': <String, Object?>{}});
        rig.flush();
        expect(rig.availability.snapshot.confirmation, isNotNull);
        expect(y.result!.confirms, isTrue);

        final b = rig.bind(hostY, account: 'b', trigger: _T.accountChange);
        expect(rig.requests, 3, reason: "X's hold is not Y's");
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(
          rig.availability.snapshot.confirmation,
          isNull,
          reason: 'a new binding is unconfirmed until its own round succeeds',
        );
        expect(b.count, 0);
        rig.answerOk(2, hostY);
        rig.flush();
        expect(
          rig.availability.snapshot.confirmation!.identity.accountKey,
          'b',
        );

        final x = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        rig.flush();
        expect(rig.requests, 3, reason: 'the hold outlives the account');
        expect(x.result!.held, isTrue);
        expect(rig.availability.snapshot.confirmation, isNull);
        expect(rig.availability.snapshot.identity!.origin.host, 'x.example');
        expect(x.result!.heldUntil, t0.add(const Duration(seconds: 60)));

        rig.advance(const Duration(seconds: 30));
        final early = rig.refresh(_T.foreground);
        rig.flush();
        expect(
          rig.requests,
          3,
          reason: 'still held for account b before the deadline',
        );
        expect(early.result!.heldUntil, x.result!.heldUntil);

        rig.advance(const Duration(seconds: 31));
        final late = rig.refresh(_T.foreground);
        expect(rig.requests, 4, reason: 'after the deadline account b sends');
        expect(late.count, 0);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      });
    });

    test('two_spellings_of_one_origin_share_one_retry_after_deadline', () {
      withRig((rig) {
        _rateLimited(rig, seconds: 60);
        final out = rig.bind(
          'https://X.EXAMPLE:443',
          trigger: _T.accountChange,
        );
        rig.flush();
        expect(rig.requests, 1);
        expect(out.result!.held, isTrue);
      });
    });
  });
}

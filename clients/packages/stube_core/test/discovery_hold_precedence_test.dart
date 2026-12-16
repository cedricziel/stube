import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show reply;

typedef _T = DiscoveryTrigger;

const _search = {'search': <String, Object?>{}};

http.StreamedResponse _limited(int seconds) =>
    reply(429, '', {'retry-after': '$seconds'});

/// A bound round that gets a 429 with `Retry-After: [seconds]` at t=0 (request index 0).
void _rateLimited(Rig rig, {int seconds = 1}) {
  rig.bind(hostX);
  rig.held[rig.held.length - 1].complete(_limited(seconds));
  rig.flush();
}

/// Generation 1 is in flight; a session replacement sends generation 2, which succeeds at t=0.
/// Then generation 1's late reply, a 429 with `Retry-After: [seconds]`, is dropped by generation.
Outcome _freshSuccessAndDroppedHold(Rig rig, {required int seconds}) {
  rig.bind(hostX);
  final second = rig.bind(hostX, trigger: _T.sessionReplacement);
  rig.answerOk(1, hostX, _search);
  rig.held[0].complete(_limited(seconds));
  rig.flush();
  return second;
}

void main() {
  group('recording and precedence', () {
    test(
      'a_hold_wins_over_a_fresh_success_and_held_triggers_start_no_window',
      () {
        withRig((rig) {
          _freshSuccessAndDroppedHold(rig, seconds: 1);
          expect(rig.requests, 2);
          rig.advance(const Duration(milliseconds: 500));
          final success = rig.availability.snapshot;
          final fg = rig.refresh(_T.foreground);
          final mr = rig.refresh(_T.manualRetry);
          rig.flush();
          expect(rig.requests, 2);
          var reruns = 0;
          for (final o in [fg, mr]) {
            expect(o.result!.heldUntil, t0.add(const Duration(seconds: 1)));
            expect(o.result!.confirms, isFalse);
            if (o.result!.confirms) {
              reruns++;
            }
          }
          expect(reruns, 0, reason: 'a consumer that reruns only on confirms');
          expect(identical(rig.availability.snapshot, success), isTrue);
          expect(success.status, DiscoveryStatus.succeeded);
          expect(success.confirmation, isNotNull);
          rig.advance(const Duration(milliseconds: 1800));
          rig.refresh(_T.foreground);
          expect(
            rig.requests,
            3,
            reason: 't=2.3: past the window; a held trigger did not reset it',
          );
        });
      },
    );

    test('a_hold_that_ends_inside_the_successs_window_lets_the_foreground_reuse_it', () {
      for (final (millis, outcome) in [
        (500, 'held'),
        (1000, 'reused'),
        (1500, 'reused'),
        (2001, 'sent'),
      ]) {
        withRig((rig) {
          _freshSuccessAndDroppedHold(rig, seconds: 1);
          rig.advance(Duration(milliseconds: millis));
          final fg = rig.refresh(_T.foreground);
          rig.flush();
          expect(rig.requests, outcome == 'sent' ? 3 : 2, reason: '$millis');
          if (outcome == 'held') {
            expect(fg.result!.held, isTrue);
          } else if (outcome == 'reused') {
            expect(fg.result!.shared, DiscoveryShared.reused);
            expect(fg.result!.held, isFalse);
          }
        });
      }
    });

    for (final cause in ['identity_change', 'unbind', 'row_6_foreground']) {
      test(
        'a_429_retry_after_in_a_reply_dropped_by_${cause}_is_recorded_under_the_rounds_key_and_holds_that_origin_only',
        () {
          withRig((rig) {
            final sender = rig.bind(hostX);
            switch (cause) {
              case 'identity_change':
                rig.bind(hostY, trigger: _T.accountChange);
              case 'unbind':
                rig.availability.unbind(reason: DiscoveryUnbind.signOut);
              default:
                rig.advance(const Duration(seconds: 3));
                rig.removed.add(hostX);
                rig.refresh(_T.foreground);
            }
            rig.flush();
            expect(sender.count, 1, reason: 'the caller was abandoned first');
            rig.removed.clear();
            rig.held[0].complete(_limited(60));
            rig.flush();
            expect(
              sender.count,
              1,
              reason: 'the dropped reply completes no one',
            );
            final requests = rig.requests;
            final other = rig.bind(hostY, trigger: _T.accountChange);
            expect(rig.requests, requests + 1);
            final held = rig.bind(hostX, trigger: _T.accountChange);
            rig.flush();
            expect(held.result!.heldUntil, isNotNull);
            expect(
              held.result!.heldUntil!.difference(t0),
              greaterThan(const Duration(seconds: 59)),
            );
            expect(other.result?.held ?? false, isFalse);
          });
        },
      );
    }

    test('a_held_refresh_keeps_an_existing_confirmation_and_never_downgrades_or_clears_it', () {
      withRig((rig) {
        final second = _freshSuccessAndDroppedHold(rig, seconds: 60);
        final confirmed = rig.availability.snapshot;
        final confirmation = confirmed.confirmation;
        expect(confirmation, isNotNull);
        expect(second.result!.confirms, isTrue);
        for (final trigger in [_T.foreground, _T.manualRetry]) {
          rig.advance(const Duration(seconds: 5));
          final out = rig.refresh(trigger);
          rig.flush();
          expect(out.result!.held, isTrue, reason: '$trigger');
          final now = rig.availability.snapshot;
          expect(identical(now.confirmation, confirmation), isTrue);
          expect(now.status, DiscoveryStatus.succeeded);
          expect(now.capability('search').confirmed, isTrue);
          expect(
            out.result!.confirms,
            isFalse,
            reason: 'held is never its own',
          );
        }
        expect(rig.requests, 2);
      });
    });

    /// R1 (dropped, `Retry-After: 60`) and R2 (current, in flight) of one origin; R1's reply
    /// arrives first, so a 60 s hold is in force while R2 is still pending.
    void heldWhileCurrentRoundPending(Rig rig) {
      rig.bind(hostX);
      rig.bind(hostX, trigger: _T.sessionReplacement);
      rig.held[0].complete(_limited(60));
      rig.flush();
    }

    final sixty = t0.add(const Duration(seconds: 60));

    test('a_current_429_with_a_shorter_retry_after_reports_the_later_retained_deadline', () {
      withRig((rig) {
        heldWhileCurrentRoundPending(rig);
        rig.held[1].complete(_limited(1));
        rig.flush();
        final snapshot = rig.availability.snapshot;
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, sixty, reason: 'the effective hold, not 1 s');
        rig.advance(const Duration(seconds: 5));
        final held = rig.refresh(_T.foreground);
        rig.flush();
        expect(held.result!.heldUntil, sixty);
        expect(rig.requests, 2);
      });
    });

    for (final (label, reply_) in <(String, http.StreamedResponse Function())>[
      ('a_429_without_a_retry_after', () => reply(429)),
      ('a_500', () => reply(500)),
    ]) {
      test(
        '${label}_current_round_under_a_retained_hold_reports_that_hold_and_adds_none_of_its_own',
        () {
          withRig((rig) {
            heldWhileCurrentRoundPending(rig);
            rig.held[1].complete(reply_());
            rig.flush();
            final snapshot = rig.availability.snapshot;
            expect(snapshot.status, DiscoveryStatus.failed);
            expect(snapshot.retryAt, sixty);
          });
        },
      );
    }

    test('after_the_effective_deadline_no_stale_hold_state_remains_and_other_errors_create_no_hold', () {
      withRig((rig) {
        heldWhileCurrentRoundPending(rig);
        rig.held[1].complete(_limited(1));
        rig.flush();
        rig.advance(const Duration(seconds: 61));
        final fg = rig.refresh(_T.foreground);
        expect(rig.requests, 3, reason: 'past the later deadline: row 7');
        final pending = rig.availability.snapshot;
        expect(
          [pending.status, pending.failure, pending.retryAt],
          [DiscoveryStatus.pending, null, null],
        );
        rig.held[2].completeError(Exception('network down'));
        rig.flush();
        expect(fg.result!.held, isFalse);
        expect(
          rig.availability.snapshot.retryAt,
          isNull,
          reason: 'a network error holds nothing',
        );
        final again = rig.refresh(_T.manualRetry);
        expect(
          rig.requests,
          4,
          reason: 'no hold: the next trigger sends at once',
        );
        expect(again.count, 0);
      });
    });

    test('binding_account_b_on_an_origin_whose_confirmed_round_is_held_clears_the_confirmation_and_keeps_the_hold', () {
      withRig((rig) {
        _freshSuccessAndDroppedHold(rig, seconds: 60);
        final before = rig.availability.snapshot;
        expect(before.confirmation, isNotNull);
        expect(before.confirmation!.identity.accountKey, 'a');
        expect(before.identity!.origin.host, 'x.example');
        final b = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        rig.flush();
        expect(b.result!.heldUntil, sixty);
        final after = rig.availability.snapshot;
        expect(after.confirmation, isNull);
        expect(after.retryAt, sixty);
        expect(rig.requests, 2);
        rig.advance(const Duration(seconds: 30));
        expect(rig.refresh(_T.foreground).count, 0);
        rig.flush();
        expect(rig.requests, 2, reason: 'still held for account b');
        rig.advance(const Duration(seconds: 31));
        rig.refresh(_T.foreground);
        expect(rig.requests, 3);
      });
    });

    test('row_6_beats_a_hold_and_a_join_so_an_older_in_flight_round_with_a_joiner_is_abandoned_and_the_late_reply_is_harmless', () {
      withRig((rig) {
        final first = rig.bind(hostX);
        final second = rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.held[0].complete(_limited(60));
        rig.flush();
        rig.advance(const Duration(seconds: 3));
        final joiner = rig.refresh(_T.manualRetry);
        expect(rig.requests, 2, reason: 'the hold joins, it does not send');
        rig.removed.add(hostX);
        final fg = rig.refresh(_T.foreground);
        expect(rig.requests, 2);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.availability.snapshot.identity, isNull);
        rig.flush();
        for (final o in [second, joiner, fg]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.storedServerChanged);
          expect(o.result!.shared, isNull, reason: 'there is no join');
          expect(o.result!.held, isFalse);
        }
        expect(
          first.count,
          1,
          reason: 'R1 was already abandoned by the replacement',
        );
        expect(() {
          rig.answerOk(1, hostX, _search);
          rig.flush();
        }, returnsNormally);
        expect([second.count, joiner.count, fg.count], [1, 1, 1]);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.requests, 2);
      });
    });

    test('an_older_deadline_never_shortens_a_later_one', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.held[0].complete(_limited(60));
        rig.flush();
        rig.held[1].complete(_limited(1));
        rig.flush();
        rig.advance(const Duration(seconds: 30));
        final out = rig.refresh(_T.foreground);
        rig.flush();
        expect(out.result!.heldUntil, t0.add(const Duration(seconds: 60)));
      });
    });

    group('overlapping holds of one origin, 120 s against 1 s', () {
      final deadline = t0.add(const Duration(seconds: 120));

      /// R1 (generation 1) is dropped by a session replacement; R2 (generation 2) is current.
      /// [droppedFirst] says whether R1 (dropped) or R2 (current) replies first.
      void overlap(Rig rig, {required bool droppedFirst}) {
        rig.bind(hostX);
        rig.bind(hostX, trigger: _T.sessionReplacement);
        final dropped = rig.held[0];
        final current = rig.held[1];
        final replies = [(dropped, _limited(1)), (current, _limited(120))];
        for (final (request, response)
            in droppedFirst ? replies : replies.reversed) {
          request.complete(response);
          rig.flush();
        }
        expect(rig.requests, 2);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, deadline, reason: 'the effective hold');
      }

      void heldUntil120(Rig rig) {
        for (final (seconds, trigger) in [
          (1, _T.foreground),
          (60, _T.manualRetry),
          (119, _T.foreground),
        ]) {
          rig.advance(Duration(seconds: seconds) - rig.now().difference(t0));
          final out = rig.refresh(trigger);
          rig.flush();
          expect(out.result!.heldUntil, deadline, reason: 'at $seconds s');
          expect(out.result!.confirms || out.result!.discarded, isFalse);
          expect(rig.requests, 2, reason: 'nothing is sent at $seconds s');
        }
        rig.advance(const Duration(seconds: 1));
        final sent = rig.refresh(_T.foreground);
        rig.flush();
        expect(rig.requests, 3, reason: 'at 120 s the deadline is reached');
        expect(sent.result?.held ?? false, isFalse);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      }

      test('a_dropped_reply_with_a_shorter_retry_after_never_shortens_a_current_120_s_hold', () {
        withRig((rig) {
          overlap(rig, droppedFirst: false);
          heldUntil120(rig);
        });
      });

      test('a_current_429_after_a_dropped_1_s_hold_extends_it_to_120_s', () {
        withRig((rig) {
          overlap(rig, droppedFirst: true);
          heldUntil120(rig);
        });
      });

      test('a_late_dropped_120_s_reply_extends_the_hold_without_a_new_snapshot_and_sends_nothing_early', () {
        withRig((rig) {
          rig.bind(hostX);
          rig.bind(hostX, trigger: _T.sessionReplacement);
          rig.held[1].complete(_limited(1));
          rig.flush();
          final published = rig.availability.snapshot;
          expect(published.failure, DiscoveryFailureReason.rateLimited);
          final oneSecond = t0.add(const Duration(seconds: 1));
          expect(published.retryAt, oneSecond);
          final events = <DiscoverySnapshot>[];
          rig.availability.snapshots.listen(events.add);

          rig.held[0].complete(_limited(120));
          rig.flush();
          expect(events, isEmpty, reason: 'a dropped reply publishes nothing');
          expect(rig.availability.snapshot, same(published));
          expect(rig.availability.snapshot.retryAt, oneSecond);

          for (final (seconds, trigger) in [
            (2, _T.foreground),
            (60, _T.manualRetry),
            (119, _T.foreground),
          ]) {
            rig.advance(Duration(seconds: seconds) - rig.now().difference(t0));
            final out = rig.refresh(trigger);
            rig.flush();
            expect(out.result!.heldUntil, deadline, reason: 'at $seconds s');
            expect(rig.requests, 2, reason: 'nothing is sent at $seconds s');
            expect(rig.availability.snapshot, same(published));
          }
          expect(events, isEmpty);
          rig.advance(const Duration(seconds: 1));
          final sent = rig.refresh(_T.foreground);
          rig.flush();
          expect(rig.requests, 3, reason: 'at 120 s the deadline is reached');
          expect(sent.result?.held ?? false, isFalse);
        });
      });
    });

    test('a_missing_stored_server_wins_over_a_hold_so_the_result_is_stored_server_changed_idle_unbound_with_no_held_marker', () {
      for (final trigger in [_T.foreground, _T.manualRetry, _T.accountChange]) {
        withRig((rig) {
          _rateLimited(rig, seconds: 60);
          rig.removed.add(hostX);
          final out = trigger == _T.accountChange
              ? rig.bind(hostX, account: 'b', trigger: trigger)
              : rig.refresh(trigger);
          rig.flush();
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          expect(rig.availability.snapshot.identity, isNull);
          expect(
            out.result!.discardReason,
            DiscoveryDiscard.storedServerChanged,
          );
          expect(out.result!.held, isFalse);
          expect(rig.requests, 1);
        });
      }
    });

    test('a_hold_over_an_in_flight_round_joins_it_for_a_foreground_within_two_seconds_a_manual_retry_and_a_foreground_after_two_seconds_and_none_is_held', () {
      withRig((rig) {
        rig.bind(hostX);
        final second = rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.held[0].complete(_limited(60));
        rig.flush();
        rig.advance(const Duration(seconds: 1));
        final early = rig.refresh(_T.foreground);
        rig.advance(const Duration(seconds: 2));
        final late = rig.refresh(_T.foreground);
        final manual = rig.refresh(_T.manualRetry);
        expect(rig.requests, 2, reason: 'joined, never superseded, never held');
        rig.answerOk(1, hostX, _search);
        rig.flush();
        for (final o in [early, late, manual]) {
          expect(o.result!.shared, DiscoveryShared.joined);
          expect(o.result!.heldUntil, isNull);
          expect(o.result!.held, isFalse);
          expect(o.result!.confirms, isTrue);
        }
        expect(second.result!.confirms, isTrue);
        expect(rig.requests, 2, reason: 'the join started no new request');
      });
    });

    test('a_held_session_replacement_starts_a_new_generation_and_a_foreground_after_the_hold_sends_one_request_instead_of_reusing_the_earlier_success', () {
      withRig((rig) {
        _freshSuccessAndDroppedHold(rig, seconds: 1);
        final generation = rig.availability.snapshot.generation;
        rig.advance(const Duration(milliseconds: 500));
        final bind = rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.flush();
        expect(bind.result!.held, isTrue);
        final held = rig.availability.snapshot;
        expect(held.generation, greaterThan(generation));
        expect(held.status, DiscoveryStatus.failed);
        expect(held.confirmation, isNull);
        expect(rig.requests, 2);
        rig.advance(const Duration(milliseconds: 700));
        final fg = rig.refresh(_T.foreground);
        expect(
          rig.requests,
          3,
          reason: 't=1.2: the new generation sent no round to reuse',
        );
        rig.answerOk(2, hostX, _search);
        rig.flush();
        expect(fg.result!.confirms, isTrue);
      });
    });
  });
}

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show Body;

typedef _T = DiscoveryTrigger;

const _search = {'search': <String, Object?>{}};
const _sec = Duration(seconds: 1);

/// A bound round that succeeded at t=0 (the clock does not move).
void _succeededAtZero(Rig rig) {
  rig.bind(hostX);
  rig.answerOk(0, hostX, _search);
  rig.flush();
}

void main() {
  group('rows 2 and 7: join and supersede', () {
    test('manual_retry_joins_an_in_flight_round', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        final retry = rig.refresh(_T.manualRetry);
        expect(rig.requests, 1);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(sender.result!.shared, isNull);
        expect(retry.result!.shared, DiscoveryShared.joined);
        expect(retry.result!.confirms, isTrue);
        expect(retry.count, 1);
        expect(rig.requests, 1);
      });
    });

    test('foreground_within_two_seconds_of_a_slow_request_joins_it_and_sends_one_request', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.advance(_sec);
        final fg = rig.refresh(_T.foreground);
        rig.advance(const Duration(milliseconds: 1000));
        final late = rig.refresh(_T.foreground);
        expect(
          rig.requests,
          1,
          reason: 'exactly 2.000 s is still inside the window',
        );
        rig.answerOk(0, hostX);
        rig.flush();
        for (final o in [fg, late]) {
          expect(o.result!.shared, DiscoveryShared.joined);
          expect(o.result!.confirms, isTrue);
        }
      });
    });

    test('foreground_after_two_seconds_of_a_slow_request_supersedes_it_and_the_late_reply_changes_nothing', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.advance(_sec);
        final retry = rig.refresh(_T.manualRetry);
        rig.advance(const Duration(seconds: 2));
        final fg = rig.refresh(_T.foreground);
        expect(
          rig.requests,
          2,
          reason: 'T(a): one new request, the old one abandoned',
        );
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(sender.count, 0);
        rig.flush();
        for (final o in [sender, retry]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.superseded);
        }
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(
          [sender.count, retry.count],
          [1, 1],
          reason: 'no second outcome',
        );
        for (final o in [sender, retry]) {
          expect(o.result!.discardReason, DiscoveryDiscard.superseded);
          expect(
            o.result!.shared,
            isNull,
            reason: 'no round result reaches it',
          );
          expect(o.result!.confirms, isFalse);
        }
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.unknown,
        );
        final next = rig.refresh(_T.manualRetry);
        expect(rig.requests, 2, reason: 'a later retry joins the new request');
        rig.answerOk(1, hostX);
        rig.flush();
        expect(fg.result!.confirms && next.result!.confirms, isTrue);
      });
    });

    test('two_triggers_in_one_synchronous_turn_send_one_request_because_the_second_joins_the_registered_round', () {
      withRig((rig) {
        rig.respondOk();
        rig.bind(hostX);
        rig.flush();
        rig.advance(const Duration(seconds: 5));
        rig.respond = null;
        final first = rig.refresh(_T.foreground);
        final second = rig.refresh(_T.foreground);
        expect(rig.requests, 2);
        rig.answerOk(0, hostX);
        rig.flush();
        expect(first.result!.shared, isNull);
        expect(second.result!.shared, DiscoveryShared.joined);
      });
    });

    test('row_2_join_comes_before_row_6_and_a_foreground_after_two_seconds_with_joiners_abandons_to_stored_server_changed', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.advance(_sec);
        rig.removed.add(hostX);
        final retry = rig.refresh(_T.manualRetry);
        final early = rig.refresh(_T.foreground);
        expect(
          rig.availability.snapshot.status,
          DiscoveryStatus.pending,
          reason: 'within 2 s the join wins over row 6',
        );
        rig.advance(const Duration(seconds: 3));
        final late = rig.refresh(_T.foreground);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.requests, 1);
        rig.flush();
        for (final o in [sender, retry, early, late]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        }
        rig.answerOk(0, hostX);
        rig.flush();
        expect(
          [sender, retry, early, late].map((o) => o.count),
          everyElement(1),
          reason: 'the late reply completes no one a second time',
        );
        for (final o in [sender, retry, early, late]) {
          expect(o.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        }
      });
    });

    test('a_manual_retry_older_than_two_seconds_still_joins_a_pending_round_after_the_stored_server_was_removed', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.advance(const Duration(seconds: 3));
        rig.removed.add(hostX);
        final lookups = rig.lookups.length;
        final requests = rig.requests;
        final retry = rig.refresh(_T.manualRetry);
        rig.flush();
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(rig.requests, requests, reason: 'a join sends nothing');
        expect(
          rig.lookups,
          hasLength(lookups),
          reason: 'row 2 is before row 6',
        );
        expect([sender.count, retry.count], [0, 0]);
        final late = rig.refresh(_T.foreground);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.requests, requests);
        rig.flush();
        for (final o in [sender, retry, late]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        }
        rig.answerOk(0, hostX);
        rig.flush();
        expect([sender.count, retry.count, late.count], [1, 1, 1]);
      });
    });

    test('a_bind_that_lands_on_row_6_gives_the_old_sender_and_joiners_identity_changed_and_itself_stored_server_changed', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        final retry = rig.refresh(_T.manualRetry);
        final generation = rig.availability.snapshot.generation;
        rig.removed.add(hostY);
        final bind = rig.bind(hostY, trigger: _T.accountChange);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.idle, reason: 'T(a)');
        expect(snapshot.identity, isNull);
        expect(snapshot.generation, greaterThan(generation));
        expect(rig.requests, 1, reason: 'row 6 sends nothing');
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        final fg = rig.refresh(_T.foreground);
        final manual = rig.refresh(_T.manualRetry);
        expect(rig.requests, 1, reason: 'row 1: nothing is sent while unbound');
        expect([sender, retry, bind, fg, manual].map((o) => o.count), [
          0,
          0,
          0,
          0,
          0,
        ], reason: 'T(a): no caller has completed yet');
        rig.flush();
        expect(sender.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(retry.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(
          bind.result!.discardReason,
          DiscoveryDiscard.storedServerChanged,
        );
        for (final o in [fg, manual]) {
          expect(o.result!.discardReason, DiscoveryDiscard.unbound);
        }
        expect(
          [sender, retry, bind, fg, manual].map((o) => o.count),
          everyElement(1),
          reason: 'T(b): exactly once each',
        );
        expect(events, isEmpty, reason: 'row 1 is a no-op');
        expect(() {
          rig.answerOk(0, hostX, _search);
          rig.flush();
        }, returnsNormally);
        expect(
          [sender, retry, bind, fg, manual].map((o) => o.count),
          everyElement(1),
          reason: 'the late reply produces no second outcome',
        );
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.requests, 1);
      });
    });

    for (final cause in ['sign_out', 'confirmed_switch', 'identity_change']) {
      test(
        '${cause}_while_a_manual_retry_is_joined_completes_the_sender_and_the_joiner_once_each',
        () {
          withRig((rig) {
            final sender = rig.bind(hostX);
            final retry = rig.refresh(_T.manualRetry);
            expect(rig.requests, 1, reason: 'the retry joined');
            final DiscoveryDiscard expected;
            switch (cause) {
              case 'identity_change':
                rig.bind(hostY, trigger: _T.accountChange);
                expected = DiscoveryDiscard.identityChanged;
                expect(rig.requests, 2);
                expect(
                  rig.availability.snapshot.identity!.origin.host,
                  'y.example',
                );
              default:
                rig.availability.unbind(
                  reason: cause == 'sign_out'
                      ? DiscoveryUnbind.signOut
                      : DiscoveryUnbind.confirmedSwitch,
                );
                expected = DiscoveryDiscard.unbound;
                expect(rig.requests, 1);
                expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
                expect(rig.availability.snapshot.identity, isNull);
            }
            expect([sender.count, retry.count], [0, 0], reason: 'T(a)');
            rig.flush();
            for (final o in [sender, retry]) {
              expect(o.count, 1, reason: 'T(b)');
              expect(o.result!.discardReason, expected);
              expect(o.result!.confirms, isFalse);
              expect(
                o.result!.shared,
                isNull,
                reason: 'a discarded result is never shared',
              );
            }
            expect(() {
              rig.answerOk(0, hostX, _search);
              rig.flush();
            }, returnsNormally);
            expect(
              [sender.count, retry.count],
              [1, 1],
              reason: 'no second outcome',
            );
            expect(
              rig.availability.snapshot.capability('search').lastKnown,
              CapabilityKind.unknown,
            );
          });
        },
      );
    }

    test('a_request_with_no_reply_times_out_after_15_s_and_the_sender_and_every_joiner_get_failed_unreachable_once_and_a_later_reply_is_never_observed_or_applied', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        final retry = rig.refresh(_T.manualRetry);
        rig.advance(const Duration(milliseconds: 14999));
        expect(sender.count + retry.count, 0);
        rig.advance(const Duration(milliseconds: 2));
        for (final o in [sender, retry]) {
          expect(o.count, 1);
          expect(o.result!.confirms, isFalse);
        }
        expect(retry.result!.shared, DiscoveryShared.joined);
        expect(
          rig.availability.snapshot.failure,
          DiscoveryFailureReason.unreachable,
        );
        expect(rig.async.pendingTimers, isEmpty);
        rig.answerOk(0, hostX, _search);
        rig.advance(const Duration(seconds: 30));
        expect(sender.count + retry.count, 2);
        expect(rig.availability.snapshot.status, DiscoveryStatus.failed);
      });
    });

    test('a_stalled_200_body_after_delayed_headers_ends_failed_unreachable_for_the_sender_and_the_joiner_once', () {
      withRig((rig) {
        final body = Body();
        final sender = rig.bind(hostX);
        final retry = rig.refresh(_T.manualRetry);
        rig.advance(const Duration(seconds: 10));
        rig.held[0].complete(http.StreamedResponse(body.stream, 200));
        rig.advance(const Duration(milliseconds: 4999));
        expect(sender.count + retry.count, 0);
        rig.advance(const Duration(milliseconds: 2));
        expect(sender.count + retry.count, 2);
        expect(
          rig.availability.snapshot.failure,
          DiscoveryFailureReason.unreachable,
        );
      });
    });
  });

  test('a_pending_status_always_has_a_request_in_flight', () {
    withRig((rig) {
      rig.bind(hostX);
      rig.refresh(_T.manualRetry);
      rig.refresh(_T.foreground);
      expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      expect(rig.held.length, rig.requests);
      rig.answer(0, 500);
      rig.flush();
      expect(rig.availability.snapshot.status, isNot(DiscoveryStatus.pending));
    });
  });

  group('rows 4 and 5: reuse inside the window', () {
    test('foreground_at_exactly_two_seconds_takes_the_finished_success_and_at_two_seconds_and_a_millisecond_sends_a_new_request', () {
      for (final (millis, sent) in [(2000, 1), (2001, 2)]) {
        withRig((rig) {
          _succeededAtZero(rig);
          rig.advance(Duration(milliseconds: millis));
          final fg = rig.refresh(_T.foreground);
          rig.flush();
          expect(rig.requests, sent, reason: '$millis ms');
          if (sent == 1) {
            expect(fg.result!.shared, DiscoveryShared.reused);
            expect(fg.result!.confirms, isTrue);
            expect(rig.availability.snapshot.confirmation, isNotNull);
          } else {
            expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
          }
        });
      }
    });

    test(
      'foreground_unconfirms_and_supported_returns_only_from_its_own_round',
      () {
        withRig((rig) {
          _succeededAtZero(rig);
          rig.advance(const Duration(seconds: 5));
          final fg = rig.refresh(_T.foreground);
          final pending = rig.availability.snapshot;
          expect(pending.confirmation, isNull);
          final search = pending.capability('search');
          expect(
            (search.kind, search.lastKnown, search.offered, search.confirmed),
            (CapabilityKind.unknown, CapabilityKind.supported, true, false),
          );
          rig.answerOk(1, hostX, _search);
          rig.flush();
          expect(
            rig.availability.snapshot.capability('search').confirmed,
            isTrue,
          );
          expect(fg.result!.confirms, isTrue);
        });
      },
    );

    test('a_reused_failure_offers_nothing_new_and_a_failure_older_than_two_seconds_is_refetched', () {
      for (final (millis, sent) in [(1500, 1), (2001, 2)]) {
        withRig((rig) {
          rig.bind(hostX);
          rig.answer(0, 500);
          rig.flush();
          rig.advance(Duration(milliseconds: millis));
          final fg = rig.refresh(_T.foreground);
          rig.flush();
          expect(rig.requests, sent);
          if (sent == 1) {
            expect(fg.result!.shared, DiscoveryShared.reused);
            expect(fg.result!.confirms, isFalse);
            expect(rig.availability.snapshot.status, DiscoveryStatus.failed);
            expect(
              rig.availability.snapshot.capability('search').offered,
              isFalse,
            );
          }
        });
      }
    });

    /// Search and faces last known; the next success offers search only.
    void searchAndFacesThenSearchAtZero(Rig rig) {
      rig.bind(hostX);
      rig.answerOk(0, hostX, {..._search, 'faces': <String, Object?>{}});
      rig.flush();
      rig.advance(const Duration(seconds: 5));
      rig.refresh(_T.foreground);
      rig.answerOk(1, hostX, _search);
      rig.flush();
    }

    void expectOnlySearchOfferedAndConfirmed(Rig rig) {
      final snapshot = rig.availability.snapshot;
      final search = snapshot.capability('search');
      expect([search.offered, search.confirmed], [true, true]);
      for (final name in ['faces', 'photos']) {
        final c = snapshot.capability(name);
        expect(
          [c.offered, c.confirmed],
          [false, false],
          reason: '$name was never confirmed by this round',
        );
      }
    }

    test('a_reused_success_offers_only_what_it_confirmed_and_at_exactly_2000_ms_a_returning_user_sees_search_offered_and_confirmed_and_nothing_unconfirmed_newly_offered', () {
      withRig((rig) {
        searchAndFacesThenSearchAtZero(rig);
        expectOnlySearchOfferedAndConfirmed(rig);
        final before = rig.availability.snapshot;
        rig.advance(const Duration(milliseconds: 2000));
        final fg = rig.refresh(_T.foreground);
        rig.flush();
        expect(rig.requests, 2, reason: 'reused, nothing sent');
        expect(fg.result!.shared, DiscoveryShared.reused);
        expect(fg.result!.confirms, isTrue);
        expectOnlySearchOfferedAndConfirmed(rig);
        expect(identical(rig.availability.snapshot, before), isTrue);
      });
    });

    test('a_joined_round_leaves_the_snapshot_pending_offers_only_what_was_last_known_and_confirms_nothing_until_it_ends', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, {..._search, 'faces': <String, Object?>{}});
        rig.flush();
        rig.advance(const Duration(seconds: 5));
        rig.refresh(_T.foreground);
        rig.advance(const Duration(milliseconds: 500));
        final pending = rig.availability.snapshot;
        final joined = rig.refresh(_T.foreground);
        rig.flush();
        expect(rig.requests, 2);
        expect(joined.count, 0);
        expect(identical(rig.availability.snapshot, pending), isTrue);
        expect(pending.status, DiscoveryStatus.pending);
        for (final name in ['search', 'faces']) {
          final c = pending.capability(name);
          expect([c.offered, c.confirmed], [true, false], reason: name);
        }
        expect(pending.capability('photos').offered, isFalse);
        rig.answerOk(1, hostX, _search);
        rig.flush();
        expect(joined.result!.shared, DiscoveryShared.joined);
        expect(joined.result!.confirms, isTrue);
        expectOnlySearchOfferedAndConfirmed(rig);
      });
    });

    test('a_finished_429_is_never_reused_so_a_foreground_inside_the_window_sends_a_new_request', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answer(0, 429);
        rig.flush();
        expect(rig.availability.snapshot.status, DiscoveryStatus.failed);
        rig.advance(const Duration(milliseconds: 500));
        final fg = rig.refresh(_T.foreground);
        expect(rig.requests, 2);
        expect(fg.count, 0);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      });
    });

    test('a_missing_or_mismatched_stored_server_wins_over_a_reusable_success_and_a_reusable_failure_with_no_held_marker_and_nothing_offered', () {
      final prep = <void Function(Rig)>[
        _succeededAtZero,
        (r) {
          r.bind(hostX);
          r.answer(0, 500);
          r.flush();
        },
      ];
      for (final before in prep) {
        for (final trigger in [_T.foreground, _T.manualRetry]) {
          withRig((rig) {
            before(rig);
            rig.advance(const Duration(milliseconds: 500));
            rig.removed.add(hostX);
            final out = rig.refresh(trigger);
            rig.flush();
            expect(rig.requests, 1, reason: 'row 6 sends nothing');
            expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
            expect(rig.availability.snapshot.identity, isNull);
            expect(
              rig.availability.snapshot.capability('search').offered,
              isFalse,
            );
            expect(
              out.result!.discardReason,
              DiscoveryDiscard.storedServerChanged,
            );
            expect(out.result!.shared, isNull, reason: 'never reused');
            expect(out.result!.held, isFalse);
            expect(out.result!.confirms, isFalse);
          });
        }
      }
    });

    test('identity_triggers_and_manual_retry_are_never_coalesced', () {
      for (final run in <void Function(Rig)>[
        (r) => r.refresh(_T.manualRetry),
        (r) => r.bind(hostX, trigger: _T.sessionReplacement),
        (r) => r.bind(hostX, account: 'b', trigger: _T.accountChange),
      ]) {
        withRig((rig) {
          _succeededAtZero(rig);
          run(rig);
          expect(rig.requests, 2, reason: 'no clock advance, own request');
        });
      }
    });
  });
}

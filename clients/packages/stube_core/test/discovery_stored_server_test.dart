import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show server;

typedef _T = DiscoveryTrigger;

const _search = {'search': <String, Object?>{}};

void main() {
  group('row 6: no usable stored server', () {
    test('a_bind_with_a_missing_or_mismatched_stored_server_sends_no_request_and_ends_stored_server_changed_idle_and_unbound_never_pending', () {
      for (final lookup in <Server? Function(Uri)>[
        (_) => null,
        (_) => server(origin: hostY, body: docOf(hostY)),
      ]) {
        withRig((rig) {
          rig.onLookup = lookup;
          final events = <DiscoverySnapshot>[];
          rig.availability.snapshots.listen(events.add);
          final out = rig.bind(hostX);
          rig.flush();
          expect(rig.requests, 0);
          expect(
            out.result!.discardReason,
            DiscoveryDiscard.storedServerChanged,
          );
          final snapshot = rig.availability.snapshot;
          expect(snapshot.status, DiscoveryStatus.idle);
          expect(snapshot.identity, isNull);
          expect(snapshot.generation, 1);
          expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
        });
      }
    });

    test('a_bind_that_lands_on_row_6_gives_the_old_sender_identity_changed_and_itself_stored_server_changed', () {
      withRig((rig) {
        final old = rig.bind(hostX);
        rig.removed.add(hostY);
        final next = rig.bind(hostY, trigger: _T.accountChange);
        rig.flush();
        expect(old.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(
          next.result!.discardReason,
          DiscoveryDiscard.storedServerChanged,
        );
        expect(rig.requests, 1);
      });
    });

    test('a_foreground_after_two_seconds_that_finds_no_stored_server_abandons_the_older_in_flight_request_and_the_sender_and_the_foreground_complete_discarded_stored_server_changed_and_the_late_reply_completes_no_one_and_throws_nothing', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        final sender = rig.bind(hostX);
        rig.advance(const Duration(seconds: 3));
        rig.availability.snapshots.listen(events.add);
        rig.removed.add(hostX);
        final out = rig.refresh(_T.foreground);
        expect(out.count, 0, reason: 'listeners run in a later microtask');
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(rig.availability.snapshot.identity, isNull);
        expect(
          rig.requests,
          1,
          reason: 'T(a): nothing sent by the abandoning call',
        );
        rig.flush();
        for (final o in [sender, out]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        }
        expect(rig.requests, 1);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
        expect(() {
          rig.answerOk(0, hostX, _search);
          rig.flush();
        }, returnsNormally);
        expect(sender.count, 1, reason: 'a late reply completes no one');
        expect(out.count, 1);
      });
    });

    test('a_late_reply_after_a_row_6_abandonment_is_stale_never_a_current_failure_and_never_confirms', () {
      for (final status in [200, 500]) {
        withRig((rig) {
          final sender = rig.bind(hostX);
          rig.advance(const Duration(seconds: 3));
          rig.removed.add(hostX);
          rig.refresh(_T.foreground);
          rig.flush();
          final idle = rig.availability.snapshot;
          if (status == 200) {
            rig.answerOk(0, hostX, _search);
          } else {
            rig.answer(0, status);
          }
          rig.flush();
          expect(identical(rig.availability.snapshot, idle), isTrue);
          expect(rig.availability.snapshot.confirmation, isNull);
          expect(rig.availability.snapshot.failure, isNull);
          expect(sender.count, 1);
        });
      }
    });

    test('a_foreground_or_manual_retry_with_nothing_in_flight_finds_a_missing_or_mismatched_stored_server_sends_nothing_and_ends_stored_server_changed_idle_unbound', () {
      final mismatched = server(origin: hostY, body: docOf(hostY));
      for (final lookup in <Server? Function(Uri)>[
        (_) => null,
        (_) => mismatched,
      ]) {
        for (final trigger in [_T.foreground, _T.manualRetry]) {
          withRig((rig) {
            rig.bind(hostX);
            rig.answerOk(0, hostX, _search);
            rig.flush();
            rig.advance(const Duration(seconds: 5));
            rig.onLookup = lookup;
            final events = <DiscoverySnapshot>[];
            rig.availability.snapshots.listen(events.add);
            final out = rig.refresh(trigger);
            rig.flush();
            final reason = '$trigger';
            expect(rig.requests, 1, reason: reason);
            expect(
              out.result!.discardReason,
              DiscoveryDiscard.storedServerChanged,
            );
            expect(out.result!.confirms, isFalse);
            expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
            expect(rig.availability.snapshot.identity, isNull);
            expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
          });
        }
      }
    });

    test('snapshot_is_idle_exactly_when_unbound_and_each_call_ending_idle_from_bound_emits_exactly_one_idle_event', () {
      final calls = <(String, void Function(Rig))>[
        ('row 6 bind', (r) => r.bind(hostY, trigger: _T.accountChange)),
        ('row 6 foreground', (r) => r.refresh(_T.foreground)),
        ('row 6 manual retry', (r) => r.refresh(_T.manualRetry)),
        ('reply-time null', (r) => r.answerOk(1, hostX)),
      ];
      for (final (name, call) in calls) {
        withRig((rig) {
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          rig.bind(hostX);
          rig.answerOk(0, hostX);
          rig.flush();
          rig.advance(const Duration(seconds: 5));
          if (name == 'reply-time null') {
            rig.refresh(_T.foreground);
          }
          rig.removed.addAll([hostX, hostY]);
          final events = <DiscoverySnapshot>[];
          rig.availability.snapshots.listen(events.add);
          call(rig);
          rig.flush();
          expect(events.map((e) => e.status), [
            DiscoveryStatus.idle,
          ], reason: name);
          expect(rig.availability.snapshot.identity, isNull, reason: name);
        });
      }
    });

    test('a_bind_that_does_not_land_on_row_6_is_never_idle', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        rig.bind(hostX);
        rig.answerOk(0, hostX);
        rig.flush();
        expect(events.map((e) => e.status), [
          DiscoveryStatus.pending,
          DiscoveryStatus.succeeded,
        ]);
      });
    });

    test('the_senders_own_round_completes_discarded_stored_server_changed', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.advance(const Duration(seconds: 3));
        rig.removed.add(hostX);
        rig.refresh(_T.foreground);
        expect(sender.count, 0, reason: 'T(a): completes in a later microtask');
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        rig.flush();
        expect(sender.count, 1);
        expect(
          sender.result!.discardReason,
          DiscoveryDiscard.storedServerChanged,
        );
        expect(sender.result!.confirms, isFalse);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(
          sender.count,
          1,
          reason: 'T(b): a late reply completes no second time',
        );
      });
    });

    test(
      'abandoning_calls_leave_the_documented_public_state_before_any_flush',
      () {
        withRig((rig) {
          rig.bind(hostX);
          final generation = rig.availability.snapshot.generation;
          rig.bind(hostX, account: 'b', trigger: _T.accountChange);
          final pending = rig.availability.snapshot;
          expect(pending.status, DiscoveryStatus.pending);
          expect(pending.generation, greaterThan(generation));
          expect(pending.identity!.accountKey, 'b');
          expect(
            rig.requests,
            2,
            reason: 'a bind sends exactly one new request',
          );
          rig.removed.add(hostY);
          final beforeRow6 = rig.availability.snapshot.generation;
          rig.bind(hostY, trigger: _T.accountChange);
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          expect(rig.availability.snapshot.identity, isNull);
          expect(
            rig.availability.snapshot.generation,
            greaterThan(beforeRow6),
            reason: 'a bind that lands on row 6 still advances the generation',
          );
          expect(
            rig.requests,
            2,
            reason: 'a bind landing on row 6 sends nothing',
          );
        });
      },
    );

    test('snapshot_row_6_bind_from_unbound_emits_exactly_one_event_with_the_new_generation_and_no_op_calls_emit_none', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        rig.refresh(_T.foreground);
        rig.flush();
        expect(events, isEmpty);
        rig.removed.add(hostX);
        rig.bind(hostX);
        rig.flush();
        expect(events, hasLength(1));
        expect(events.single.generation, 1);
      });
    });

    test('after_stored_server_changed_nothing_old_is_offered_and_the_next_bind_sends_one_fresh_request_to_the_new_origin', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.removed.add(hostX);
        rig.refresh(_T.foreground);
        rig.flush();
        final idle = rig.availability.snapshot.capability('search');
        expect(idle.kind, CapabilityKind.unknown);
        expect(idle.lastKnown, CapabilityKind.unknown);
        expect(idle.offered || idle.confirmed || idle.member != null, isFalse);
        for (final t in [_T.foreground, _T.manualRetry]) {
          final out = rig.refresh(t);
          rig.flush();
          expect(out.result!.discardReason, DiscoveryDiscard.unbound);
        }
        expect(rig.requests, 1);
        rig.bind(hostY, trigger: _T.sessionReplacement);
        expect(rig.requests, 2);
        expect(rig.wire.sent.last.url.host, 'y.example');
        final pending = rig.availability.snapshot;
        expect(pending.status, DiscoveryStatus.pending);
        expect(
          pending.capability('search').offered,
          isFalse,
          reason: 'nothing of the old server is shown for the new one',
        );
      });
    });

    test('a_bind_after_sign_in_on_an_origin_with_no_matching_registry_server_sends_nothing_and_ends_stored_server_changed', () {
      withRig((rig) {
        final out = rig.bind('https://w.example', trigger: _T.accountChange);
        rig.flush();
        expect(rig.requests, 0);
        expect(out.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
      });
    });

    test('the_key_comes_from_the_stored_origin_and_never_from_the_response_public_url', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostY, _search);
        rig.flush();
        expect(
          rig.availability.snapshot.failure,
          DiscoveryFailureReason.serverIdentityChanged,
        );
        rig.bind(hostY, trigger: _T.accountChange);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.unknown,
          reason: 'nothing is written under the response origin',
        );
      });
    });

    test('store_reads_are_the_preflight_the_pre_send_check_and_one_reply_time_read', () {
      withRig((rig) {
        var reads = 0;
        rig.onLookup = (key) {
          reads++;
          return rig.stored(key);
        };
        rig.bind(hostX);
        expect(reads, 2);
        rig.answerOk(0, hostX);
        rig.flush();
        expect(reads, 3);
      });
    });

    test('two_spellings_of_one_origin_share_one_last_known_entry', () {
      withRig((rig) {
        rig.bind('https://X.example:443');
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.bind('https://x.example/', trigger: _T.sessionReplacement);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.supported,
        );
      });
    });
  });
}

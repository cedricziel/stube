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

    test('a_foreground_that_finds_no_stored_server_abandons_the_in_flight_round_and_its_sender_and_itself_complete_stored_server_changed', () {
      for (final trigger in [_T.foreground, _T.manualRetry]) {
        withRig((rig) {
          final events = <DiscoverySnapshot>[];
          final sender = rig.bind(hostX);
          rig.availability.snapshots.listen(events.add);
          rig.removed.add(hostX);
          final out = rig.refresh(trigger);
          rig.flush();
          for (final o in [sender, out]) {
            expect(o.count, 1);
            expect(
              o.result!.discardReason,
              DiscoveryDiscard.storedServerChanged,
            );
          }
          expect(rig.requests, 1);
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
          rig.answerOk(0, hostX, _search);
          rig.flush();
          expect(sender.count, 1, reason: 'a late reply completes no one');
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          expect(
            rig.availability.snapshot.capability('search').lastKnown,
            CapabilityKind.unknown,
          );
        });
      }
    });

    test('row_6_bind_from_unbound_emits_one_event_with_the_new_generation_and_no_op_calls_emit_none', () {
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

    test('after_stored_server_changed_nothing_is_sent_until_the_next_bind_sends_one_fresh_request', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.removed.add(hostX);
        rig.refresh(_T.foreground);
        rig.flush();
        for (final t in [_T.foreground, _T.manualRetry]) {
          final out = rig.refresh(t);
          rig.flush();
          expect(out.result!.discardReason, DiscoveryDiscard.unbound);
        }
        expect(rig.requests, 1);
        rig.removed.clear();
        rig.bind(hostX, trigger: _T.sessionReplacement);
        expect(rig.requests, 2);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.supported,
          reason:
              'only the key (origin, account) is read, never the old server',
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

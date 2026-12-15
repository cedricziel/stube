import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';

typedef _T = DiscoveryTrigger;

const _search = {
  'search': {
    'source_types': ['photos/asset'],
  },
};

void main() {
  group('triggers and states', () {
    test('every_trigger_fetches_once_and_reaches_a_terminal_status', () {
      for (final trigger in _T.values) {
        withRig((rig) {
          rig.respondOk(_search);
          final isBind = trigger != _T.foreground && trigger != _T.manualRetry;
          late final Outcome out;
          if (isBind) {
            out = rig.bind(hostX, trigger: trigger);
          } else {
            rig.bind(hostX);
            rig.flush();
            out = rig.refresh(trigger);
          }
          rig.flush();
          expect(rig.requests, isBind ? 1 : 2, reason: '$trigger');
          expect(out.count, 1, reason: '$trigger');
          expect(out.result!.confirms, isTrue, reason: '$trigger');
          expect(rig.availability.snapshot.status, DiscoveryStatus.succeeded);
        });
      }
    });

    test('member_present_is_supported_and_absent_is_unsupported_only_after_success', () {
      withRig((rig) {
        rig.bind(hostX);
        expect(
          rig.availability.snapshot.capability('search').kind,
          CapabilityKind.unknown,
        );
        rig.answerOk(0, hostX, _search);
        rig.flush();
        final snapshot = rig.availability.snapshot;
        expect(snapshot.capability('search').kind, CapabilityKind.supported);
        expect(snapshot.capability('mcp').kind, CapabilityKind.unsupported);
      });
    });

    test('a_failure_keeps_last_known_and_is_never_supported', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.answer(1, 500);
        rig.flush();
        final snapshot = rig.availability.snapshot;
        final search = snapshot.capability('search');
        expect(snapshot.failure, DiscoveryFailureReason.unreachable);
        expect(search.kind, CapabilityKind.failed);
        expect(search.lastKnown, CapabilityKind.supported);
        expect(search.offered, isTrue);
        expect(search.confirmed, isFalse);
      });
    });

    test('a_bind_of_an_equal_identity_for_session_replacement_starts_a_new_generation_and_confirms_only_its_own_round', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX);
        rig.flush();
        final first = rig.availability.snapshot.generation;
        rig.bind(hostX, trigger: _T.sessionReplacement);
        final pending = rig.availability.snapshot;
        expect(pending.generation, greaterThan(first));
        expect(pending.confirmation, isNull);
        rig.answerOk(1, hostX);
        rig.flush();
        expect(
          rig.availability.snapshot.confirmation!.generation,
          pending.generation,
        );
      });
    });

    test('before_any_bind_the_coordinator_is_idle_and_foreground_and_manual_retry_send_nothing', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        for (final trigger in [_T.foreground, _T.manualRetry]) {
          final out = rig.refresh(trigger);
          rig.flush();
          expect(out.result!.discardReason, DiscoveryDiscard.unbound);
        }
        expect(rig.requests, 0);
        expect(events, isEmpty);
      });
    });

    test('bind_rejects_an_empty_account_key_and_a_refresh_trigger', () {
      withRig((rig) {
        expect(() => rig.bind(hostX, account: ''), throwsArgumentError);
        expect(
          () => rig.bind(hostX, trigger: _T.foreground),
          throwsArgumentError,
        );
        expect(rig.requests, 0);
      });
    });
  });

  group('identity and generation', () {
    test('reply_after_account_change_is_discarded_and_does_not_confirm_the_new_account', () {
      withRig((rig) {
        final a = rig.bind(hostX, account: 'a');
        final b = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        expect(a.count, 0, reason: 'listeners run in a later microtask');
        rig.flush();
        expect(a.result!.discardReason, DiscoveryDiscard.identityChanged);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(a.count, 1);
        expect(b.count, 0);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.pending);
        expect(snapshot.confirmation, isNull);
        rig.answerOk(1, hostX);
        rig.flush();
        expect(b.result!.confirms, isTrue);
      });
    });

    test('a_discarded_result_carries_its_own_rounds_generation_and_never_confirms_the_new_account', () {
      withRig((rig) {
        final a = rig.bind(hostX, account: 'a');
        final first = rig.availability.snapshot.generation;
        final b = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        final second = rig.availability.snapshot.generation;
        rig.flush();
        expect(a.result!.generation, first);
        expect(a.result!.generation, lessThan(second));
        expect(a.result!.confirms, isFalse);
        rig.answerOk(1, hostX, _search);
        rig.flush();
        expect(b.result!.generation, second);
        expect(b.result!.confirms, isTrue);
        expect(a.result!.confirms, isFalse, reason: 'it can never confirm B');
        expect(rig.availability.snapshot.confirmation!.generation, second);
      });
    });

    test('a_discarded_reply_writes_neither_state_nor_last_known', () {
      withRig((rig) {
        rig.bind(hostX, account: 'a');
        rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.bind(hostX, account: 'a', trigger: _T.accountChange);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.unknown,
        );
      });
    });

    test(
      'last_known_is_keyed_by_origin_and_account_and_never_read_across_either',
      () {
        withRig((rig) {
          rig.bind(hostX);
          rig.answerOk(0, hostX, _search);
          rig.flush();
          CapabilityKind after(String origin, String account) {
            rig.bind(origin, account: account, trigger: _T.accountChange);
            return rig.availability.snapshot.capability('search').lastKnown;
          }

          expect(after(hostX, 'b'), CapabilityKind.unknown);
          expect(after(hostY, 'a'), CapabilityKind.unknown);
          expect(after(hostX, 'a'), CapabilityKind.supported);
        });
      },
    );

    test('a_reply_after_the_stored_server_was_removed_is_discarded_and_the_coordinator_is_idle', () {
      withRig((rig) {
        final out = rig.bind(hostX);
        rig.removed.add(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        final snapshot = rig.availability.snapshot;
        expect(out.result!.discardReason, DiscoveryDiscard.storedServerChanged);
        expect(snapshot.status, DiscoveryStatus.idle);
        expect(snapshot.capability('search').lastKnown, CapabilityKind.unknown);
      });
    });

    test('the_coordinator_rechecks_generation_and_request_id_right_after_await_fetch_discovery_so_a_synchronous_bind_y_after_x_went_missing_is_not_unbound_by_the_stale_x_result', () {
      withRig((rig) {
        var xReads = 0;
        late final Outcome x;
        final events = <DiscoverySnapshot>[];
        rig.onLookup = (key) {
          if (key == Uri.parse(hostX) && ++xReads == 2) {
            rig.bind(hostY, trigger: _T.accountChange);
            return null;
          }
          return rig.stored(key);
        };
        rig.availability.snapshots.listen(events.add);
        x = rig.bind(hostX);
        expect(xReads, 1, reason: 'the fetch reads before it sends');
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(xReads, 2, reason: 'one reply-time read, never again');
        expect(x.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(rig.requests, 2);
        expect(rig.wire.sent[1].url.host, 'y.example');
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.pending);
        expect(snapshot.identity!.origin, Uri.parse(hostY));
        expect(events.where((e) => e.status == DiscoveryStatus.idle), isEmpty);
      });
    });
  });
}

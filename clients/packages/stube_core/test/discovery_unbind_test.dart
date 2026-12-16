import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';

typedef _T = DiscoveryTrigger;

const _search = {'search': <String, Object?>{}};

void _signedIn(Rig rig, {String account = 'a'}) {
  rig.bind(hostX, account: account);
  rig.answerOk(rig.held.length - 1, hostX, _search);
  rig.flush();
}

void _expectNothingReadable(Rig rig) {
  final snapshot = rig.availability.snapshot;
  final search = snapshot.capability('search');
  expect(snapshot.status, DiscoveryStatus.idle);
  expect(snapshot.identity, isNull);
  expect(snapshot.confirmation, isNull);
  expect(search.kind, CapabilityKind.unknown);
  expect(search.lastKnown, CapabilityKind.unknown);
  expect(search.offered || search.confirmed || search.member != null, isFalse);
}

void main() {
  for (final reason in DiscoveryUnbind.values) {
    test(
      '${reason == DiscoveryUnbind.signOut ? 'sign_out' : 'confirmed_switch'}_unbinds_and_nothing_is_offered_or_sent',
      () {
        withRig((rig) {
          _signedIn(rig);
          final events = <DiscoverySnapshot>[];
          rig.availability.snapshots.listen(events.add);
          rig.availability.unbind(reason: reason);
          rig.flush();
          _expectNothingReadable(rig);
          expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
          for (final t in [_T.foreground, _T.manualRetry]) {
            final out = rig.refresh(t);
            rig.flush();
            expect(out.result!.discardReason, DiscoveryDiscard.unbound);
          }
          expect(rig.requests, 1);
          expect(events, hasLength(1), reason: 'row 1 is a no-op');
        });
      },
    );
  }

  test('snapshot_is_idle_exactly_when_unbound_and_each_call_ending_idle_from_bound_emits_exactly_one_idle_event__unbind_half', () {
    for (final reason in DiscoveryUnbind.values) {
      withRig((rig) {
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        _signedIn(rig);
        expect(rig.availability.snapshot.status, DiscoveryStatus.succeeded);
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        rig.availability.unbind(reason: reason);
        rig.flush();
        expect(events.map((e) => e.status), [
          DiscoveryStatus.idle,
        ], reason: '$reason: exactly one idle event');
        expect(rig.availability.snapshot.identity, isNull);
        rig.availability.unbind(reason: reason);
        rig.flush();
        expect(
          events,
          hasLength(1),
          reason: '$reason: unbound again is silent',
        );
      });
    }
  });

  test('sign_out_with_the_stored_server_gone_still_clears_availability', () {
    withRig((rig) {
      _signedIn(rig);
      rig.removed.add(hostX);
      final sent = rig.requests;
      final lookups = rig.lookups.length;
      final events = <DiscoverySnapshot>[];
      rig.availability.snapshots.listen(events.add);
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      rig.flush();
      _expectNothingReadable(rig);
      expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
      expect(rig.requests, sent);
      expect(rig.lookups, hasLength(lookups));
    });
  });

  test('confirmed_switch_unbinds_until_the_new_account_is_bound', () {
    withRig((rig) {
      _signedIn(rig);
      rig.availability.unbind(reason: DiscoveryUnbind.confirmedSwitch);
      final afterUnbind = rig.requests;
      rig.refresh(_T.foreground);
      rig.flush();
      final beforeBind = rig.requests;
      rig.bind(hostY, trigger: _T.confirmedSwitch);
      expect([afterUnbind, beforeBind, rig.requests], [1, 1, 2]);
      expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      expect(rig.availability.snapshot.generation, 2);
    });
  });

  for (final reason in DiscoveryUnbind.values) {
    test(
      reason == DiscoveryUnbind.signOut
          ? 'unbinding_discards_the_in_flight_reply_and_resets_to_idle'
          : 'reply_after_confirmed_switch_is_discarded',
      () {
        withRig((rig) {
          final sender = rig.bind(hostX);
          final requests = rig.requests;
          rig.availability.unbind(reason: reason);
          expect(
            rig.availability.snapshot.status,
            DiscoveryStatus.idle,
            reason: 'T(a): public state at once',
          );
          expect(rig.availability.snapshot.identity, isNull);
          expect(rig.requests, requests);
          expect(
            sender.count,
            0,
            reason: 'completion runs in a later microtask',
          );
          rig.flush();
          expect(sender.result!.discardReason, DiscoveryDiscard.unbound);
          expect(() {
            rig.answerOk(0, hostX, _search);
            rig.flush();
          }, returnsNormally);
          expect(sender.count, 1, reason: 'T(b): no second completion');
          _expectNothingReadable(rig);
          expect(rig.requests, requests);
        });
      },
    );
  }

  test('the_senders_own_round_completes_discarded_unbound', () {
    withRig((rig) {
      final sender = rig.bind(hostX);
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      rig.flush();
      expect(sender.count, 1);
      expect(sender.result!.discardReason, DiscoveryDiscard.unbound);
      expect(sender.result!.confirms, isFalse);
      expect(sender.result!.generation, 1, reason: 'its own round');
    });
  });

  test('no_stale_account_state_survives_sign_out_and_no_pending_result_of_the_old_account_confirms_the_next', () {
    withRig((rig) {
      _signedIn(rig);
      final retry = rig.refresh(_T.manualRetry);
      final events = <DiscoverySnapshot>[];
      rig.availability.snapshots.listen(events.add);
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      rig.availability.forgetAccount('a');
      final next = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
      rig.flush();
      expect(retry.result!.discardReason, DiscoveryDiscard.unbound);
      final pending = rig.availability.snapshot;
      expect(pending.identity!.accountKey, 'b');
      expect(pending.confirmation, isNull);
      expect(pending.capability('search').lastKnown, CapabilityKind.unknown);
      expect(pending.capability('search').offered, isFalse);
      rig.answerOk(1, hostX, _search);
      rig.flush();
      expect(retry.count, 1);
      expect(
        next.count,
        0,
        reason: 'the old replies never complete the new bind',
      );
      expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
      expect(rig.availability.snapshot.confirmation, isNull);
      expect(
        events.map((e) => e.confirmation).whereType<DiscoveryConfirmation>(),
        isEmpty,
        reason: 'no event after sign-out carries the old confirmation',
      );
      rig.answerOk(2, hostX);
      rig.flush();
      expect(next.result!.confirms, isTrue);
      expect(rig.availability.snapshot.confirmation!.identity.accountKey, 'b');
    });
  });

  test('unbinding_an_unbound_coordinator_is_a_no_op_that_emits_nothing', () {
    withRig((rig) {
      final events = <DiscoverySnapshot>[];
      rig.availability.snapshots.listen(events.add);
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      rig.flush();
      expect(events, isEmpty);
    });
  });

  test('forgetting_an_account_drops_its_last_known', () {
    withRig((rig) {
      _signedIn(rig);
      _signedIn(rig, account: 'b');
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      rig.availability.forgetAccount('a');
      CapabilityKind lastKnown(String account) {
        rig.bind(hostX, account: account, trigger: _T.accountChange);
        return rig.availability.snapshot.capability('search').lastKnown;
      }

      expect(lastKnown('a'), CapabilityKind.unknown);
      expect(lastKnown('b'), CapabilityKind.supported);
    });
  });

  test('a_bind_after_sign_in_starts_a_new_generation_and_a_round', () {
    withRig((rig) {
      _signedIn(rig);
      final before = rig.availability.snapshot.generation;
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      final out = rig.bind(hostX, trigger: _T.accountChange);
      expect(rig.availability.snapshot.generation, greaterThan(before));
      rig.answerOk(1, hostX);
      rig.flush();
      expect(out.result!.confirms, isTrue);
    });
  });
}

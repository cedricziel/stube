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
    test('${reason.name}_unbinds_and_nothing_is_offered_or_sent', () {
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
    });
  }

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

  test('an_in_flight_reply_arriving_while_unbound_is_discarded', () {
    withRig((rig) {
      final sender = rig.bind(hostX);
      rig.availability.unbind(reason: DiscoveryUnbind.signOut);
      expect(sender.count, 0, reason: 'completion runs in a later microtask');
      rig.flush();
      expect(sender.result!.discardReason, DiscoveryDiscard.unbound);
      rig.answerOk(0, hostX, _search);
      rig.flush();
      expect(sender.count, 1);
      _expectNothingReadable(rig);
      expect(rig.requests, 1);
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

  test('forgetting_an_account_drops_its_last_known_and_keeps_others', () {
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

  test('a_bind_after_sign_in_starts_a_new_generation_and_a_round_whose_own_success_confirms', () {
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

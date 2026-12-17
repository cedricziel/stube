import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show reply;

typedef _T = DiscoveryTrigger;

const _photos = {
  'search': {
    'source_types': ['photos/asset'],
  },
};
const _other = {
  'search': {
    'source_types': ['files/file'],
  },
};

final _x = DiscoveryIdentity(origin: Uri.parse(hostX), accountKey: 'a');
final _y = DiscoveryIdentity(origin: Uri.parse(hostY), accountKey: 'b');

bool _sends(Rig rig, DiscoveryIdentity identity) =>
    photosSearchSupported(rig.availability.snapshot, identity);

void main() {
  test(
    'photos_search_ignores_a_discarded_result_and_reads_the_current_snapshot',
    () {
      withRig((rig) {
        final first = rig.bind(hostX);
        final second = rig.bind(hostY, account: 'b');
        rig.flush();
        expect(first.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(_sends(rig, _x) || _sends(rig, _y), isFalse);

        rig.answerOk(0, hostX, _photos);
        rig.flush();
        expect(
          _sends(rig, _x),
          isFalse,
          reason: 'the discarded round lists it',
        );
        expect(
          _sends(rig, _y),
          isFalse,
          reason: 'the current round is pending',
        );

        rig.answerOk(1, hostY, _photos);
        rig.flush();
        expect(second.result!.confirms, isTrue);
        expect(_sends(rig, _y), isTrue);
        expect(_sends(rig, _x), isFalse);
        expect(
          _sends(rig, DiscoveryIdentity(origin: _y.origin, accountKey: 'a')),
          isFalse,
        );
      });
    },
  );

  test('photos_search_ignores_a_superseded_completion_including_a_manual_retry_joiner', () {
    withRig((rig) {
      rig.bind(hostX);
      final joiner = rig.refresh(_T.manualRetry);
      rig.advance(const Duration(seconds: 3));
      rig.refresh(_T.foreground);
      rig.flush();
      expect(rig.requests, 2);
      expect(joiner.result!.discardReason, DiscoveryDiscard.superseded);
      expect(_sends(rig, _x), isFalse);

      rig.answerOk(0, hostX, _photos);
      rig.flush();
      expect(_sends(rig, _x), isFalse, reason: 'the superseded round lists it');

      rig.answerOk(1, hostX, _photos);
      rig.flush();
      expect(_sends(rig, _x), isTrue);
    });
  });

  test('photos_search_ignores_a_discarded_or_held_result_and_reads_the_current_snapshot', () {
    withRig((rig) {
      rig.bind(hostX);
      rig.bind(hostX, trigger: _T.sessionReplacement);
      rig.answerOk(1, hostX, _photos);
      rig.held[0].complete(reply(429, '', {'retry-after': '1'}));
      rig.flush();
      expect(_sends(rig, _x), isTrue, reason: 'a dropped 429 changes nothing');

      rig.advance(const Duration(milliseconds: 500));
      final held = rig.refresh(_T.foreground);
      rig.flush();
      expect(held.result!.heldUntil, isNotNull);
      expect(held.result!.confirms, isFalse);
      expect(_sends(rig, _x), isTrue, reason: 'a held result is not a verdict');
    });

    withRig((rig) {
      rig.bind(hostX);
      rig.held[0].complete(reply(429, '', {'retry-after': '1'}));
      rig.flush();
      expect(_sends(rig, _x), isFalse);
      final held = rig.refresh(_T.manualRetry);
      rig.flush();
      expect(held.result!.heldUntil, isNotNull);
      expect(_sends(rig, _x), isFalse);
    });
  });

  test('search_sends_nothing_while_unbound_or_before_any_bind', () {
    withRig((rig) {
      expect(_sends(rig, _x), isFalse, reason: 'before any bind');
      rig.bind(hostX);
      expect(_sends(rig, _x), isFalse, reason: 'pending');
      rig.answerOk(0, hostX, _other);
      rig.flush();
      expect(
        _sends(rig, _x),
        isFalse,
        reason: 'same version, no photos source',
      );
    });
    for (final reason in DiscoveryUnbind.values) {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, _photos);
        rig.flush();
        expect(_sends(rig, _x), isTrue);
        rig.availability.unbind(reason: reason);
        rig.flush();
        expect(_sends(rig, _x), isFalse, reason: '$reason');
      });
    }
  });
}

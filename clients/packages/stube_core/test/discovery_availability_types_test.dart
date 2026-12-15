import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _search = {
  'search': {
    'source_types': ['photos/asset'],
  },
};

DiscoveryIdentity _id([
  String origin = 'https://x.example',
  String key = 'a',
]) => DiscoveryIdentity(origin: Uri.parse(origin), accountKey: key);

DiscoverySnapshot _snapshot(
  DiscoveryStatus status, {
  Map<String, Map<String, Object?>>? capabilities,
  Map<String, Map<String, Object?>>? lastKnown,
}) => DiscoverySnapshot(
  identity: status == DiscoveryStatus.idle ? null : _id(),
  generation: 1,
  status: status,
  capabilities: capabilities,
  lastKnown: lastKnown,
);

void main() {
  group('DiscoveryIdentity', () {
    test('two_spellings_of_one_origin_are_one_identity', () {
      expect(
        _id('HTTPS://X.Example:443/path?q'),
        equals(_id('https://x.example')),
      );
      expect(_id().hashCode, _id('https://X.example/').hashCode);
      expect(_id(), isNot(_id('https://x.example', 'b')));
      expect(_id(), isNot(_id('https://y.example')));
    });
  });

  group('CapabilityAvailability', () {
    test('member_present_is_supported_and_absent_is_unsupported_only_after_success', () {
      final snapshot = _snapshot(
        DiscoveryStatus.succeeded,
        capabilities: _search,
      );
      final search = snapshot.capability('search');
      expect(search.kind, CapabilityKind.supported);
      expect(search.offered && search.confirmed, isTrue);
      expect(search.member, _search['search']);
      for (final name in ['mcp', 'name', 'links']) {
        expect(snapshot.capability(name).kind, CapabilityKind.unsupported);
        expect(snapshot.capability(name).offered, isFalse);
      }
    });

    test('pending_and_idle_are_unknown_and_confirmed_is_false', () {
      for (final status in [DiscoveryStatus.idle, DiscoveryStatus.pending]) {
        final search = _snapshot(status).capability('search');
        expect(search.kind, CapabilityKind.unknown);
        expect(search.confirmed, isFalse);
        expect(search.offered, isFalse);
      }
    });

    test('last_known_supported_stays_offered_but_never_confirmed_while_pending_or_failed', () {
      for (final status in [DiscoveryStatus.pending, DiscoveryStatus.failed]) {
        final search = _snapshot(
          status,
          lastKnown: _search,
        ).capability('search');
        expect(search.lastKnown, CapabilityKind.supported);
        expect(search.offered, isTrue);
        expect(search.confirmed, isFalse);
        expect(search.member, _search['search']);
      }
    });

    test(
      'a_failure_never_newly_offers_and_last_known_unsupported_stays_hidden',
      () {
        final unknown = _snapshot(DiscoveryStatus.failed).capability('search');
        expect(unknown.kind, CapabilityKind.failed);
        expect(unknown.lastKnown, CapabilityKind.unknown);
        expect(unknown.offered, isFalse);
        final absent = _snapshot(
          DiscoveryStatus.failed,
          lastKnown: const {},
        ).capability('search');
        expect(absent.lastKnown, CapabilityKind.unsupported);
        expect(absent.offered, isFalse);
      },
    );
  });

  group('DiscoveryResult', () {
    test('only_a_non_discarded_success_confirms', () {
      DiscoveryResult of(DiscoveryStatus s, [DiscoveryDiscard? d]) =>
          DiscoveryResult(_snapshot(s), 1, discardReason: d);
      expect(of(DiscoveryStatus.succeeded).confirms, isTrue);
      expect(of(DiscoveryStatus.failed).confirms, isFalse);
      expect(of(DiscoveryStatus.pending).confirms, isFalse);
      final discarded = of(DiscoveryStatus.succeeded, DiscoveryDiscard.unbound);
      expect(discarded.discarded, isTrue);
      expect(discarded.confirms, isFalse);
    });
  });
}

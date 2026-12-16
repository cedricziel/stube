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
  confirmation: status == DiscoveryStatus.succeeded
      ? DiscoveryConfirmation(_id(), 1)
      : null,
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

  group('DiscoverySnapshot immutability', () {
    test('the_snapshot_copies_its_maps_and_never_aliases_the_callers', () {
      final source = <String, Map<String, Object?>>{
        'search': {
          'types': ['photos/asset'],
          'nested': {'a': 1},
        },
      };
      final known = <String, Map<String, Object?>>{
        'search': {'x': 1},
      };
      final snapshot = _snapshot(
        DiscoveryStatus.succeeded,
        capabilities: source,
        lastKnown: known,
      );
      source['search']!['types'] = ['changed'];
      (source['search']!['nested']! as Map<String, Object?>)['a'] = 2;
      source['extra'] = {};
      known.clear();
      final search = snapshot.capability('search');
      expect(snapshot.capabilities!.keys, ['search']);
      expect(search.member!['types'], ['photos/asset']);
      expect((search.member!['nested']! as Map)['a'], 1);
      expect(snapshot.lastKnown!.keys, ['search']);
    });

    test('maps_and_nested_lists_are_unmodifiable', () {
      final snapshot = _snapshot(
        DiscoveryStatus.succeeded,
        capabilities: {
          'search': {
            'types': ['a'],
            'nested': {'a': 1},
          },
        },
        lastKnown: {'search': {}},
      );
      final member = snapshot.capability('search').member!;
      expect(() => snapshot.capabilities!['x'] = {}, throwsUnsupportedError);
      expect(() => snapshot.lastKnown!['x'] = {}, throwsUnsupportedError);
      expect(() => member['x'] = 1, throwsUnsupportedError);
      expect(() => (member['types']! as List).add(1), throwsUnsupportedError);
      expect(() => (member['nested']! as Map)['b'] = 1, throwsUnsupportedError);
    });

    test('copying_a_capability_nested_50000_levels_deep_does_not_overflow_the_stack', () {
      Object? deep = 1;
      for (var i = 0; i < 50000; i++) {
        deep = <String, Object?>{'a': deep};
      }
      final snapshot = _snapshot(
        DiscoveryStatus.succeeded,
        capabilities: {'search': deep! as Map<String, Object?>},
      );
      expect(snapshot.capability('search').kind, CapabilityKind.supported);
    });
  });

  group('DiscoveryResult', () {
    DiscoveryResult of(
      DiscoveryStatus s, {
      DiscoveryDiscard? discard,
      DiscoveryShared? shared,
      DateTime? heldUntil,
      int generation = 1,
    }) => DiscoveryResult(
      _snapshot(s),
      generation,
      discardReason: discard,
      shared: shared,
      heldUntil: heldUntil,
    );

    test('only_a_same_generation_non_discarded_non_held_success_confirms', () {
      expect(of(DiscoveryStatus.succeeded).confirms, isTrue);
      for (final s in [DiscoveryStatus.failed, DiscoveryStatus.pending]) {
        expect(of(s).confirms, isFalse, reason: '$s');
      }
      expect(
        of(
          DiscoveryStatus.succeeded,
          discard: DiscoveryDiscard.unbound,
        ).confirms,
        isFalse,
      );
      expect(
        of(DiscoveryStatus.succeeded, heldUntil: DateTime.utc(2026)).confirms,
        isFalse,
        reason:
            'a held result never leads to a send, even on a succeeded snapshot',
      );
      expect(
        of(DiscoveryStatus.succeeded, generation: 2).confirms,
        isFalse,
        reason: 'a result of another generation never confirms this snapshot',
      );
    });

    test(
      'joined_and_reused_successes_confirm_and_a_reused_failure_does_not',
      () {
        for (final shared in DiscoveryShared.values) {
          final ok = of(DiscoveryStatus.succeeded, shared: shared);
          expect(ok.shared, shared);
          expect(ok.confirms, isTrue);
          expect(ok.held, isFalse);
        }
        expect(
          of(DiscoveryStatus.failed, shared: DiscoveryShared.reused).confirms,
          isFalse,
        );
      },
    );

    test(
      'held_is_heldUntil_set_and_a_held_result_is_neither_discarded_nor_shared',
      () {
        final until = DateTime.utc(2026, 1, 1, 0, 0, 1);
        final held = of(DiscoveryStatus.succeeded, heldUntil: until);
        expect(held.held, isTrue);
        expect(held.heldUntil, until);
        expect(held.discarded, isFalse);
        expect(held.shared, isNull);
        expect(of(DiscoveryStatus.succeeded).held, isFalse);
        expect(
          () => of(
            DiscoveryStatus.succeeded,
            heldUntil: until,
            shared: DiscoveryShared.joined,
          ),
          throwsA(isA<AssertionError>()),
        );
      },
    );
  });
}

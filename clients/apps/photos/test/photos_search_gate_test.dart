// The app's search-availability gate (photos-online-search group 7, task 7.3), without a screen:
// which trigger's result it acts on, what a held, failed, discarded or recovering result does, and
// that it keeps no query, results or page state.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_search_gate.dart';
import 'package:photos/photos_search_retry_after.dart';
import 'package:stube_core/stube_core.dart';

final _identity = DiscoveryIdentity(
  origin: Uri.parse('https://home.example.org'),
  accountKey: 'account-a',
);

DiscoverySnapshot _snapshot(
  DiscoveryStatus status, {
  int generation = 1,
  DateTime? retryAt,
  bool listed = true,
}) {
  final succeeded = status == DiscoveryStatus.succeeded;
  return DiscoverySnapshot(
    identity: _identity,
    generation: generation,
    status: status,
    retryAt: retryAt,
    confirmation: succeeded
        ? DiscoveryConfirmation(_identity, generation)
        : null,
    capabilities: succeeded
        ? {
            'search': {
              'source_types': [if (listed) 'photos/asset'],
            },
          }
        : null,
  );
}

DiscoveryResult _confirms({int generation = 1}) => DiscoveryResult(
  _snapshot(DiscoveryStatus.succeeded, generation: generation),
  generation,
);

void main() {
  final soon = DateTime.utc(2030, 1, 1, 12);

  test('photos_search_gate_keys_on_bind_and_unbind_tokens_and_never_compares_generations', () {
    final gate = PhotosSearchGate();
    // The generations in the results mean nothing to the gate: only the token and `confirms`.
    for (final (snapshotGeneration, resultGeneration) in [
      (1, 1),
      (7, 7),
      (2, 9),
      (9, 2),
    ]) {
      final trigger = gate.begin();
      final result = DiscoveryResult(
        _snapshot(DiscoveryStatus.succeeded, generation: snapshotGeneration),
        resultGeneration,
      );
      expect(
        gate.apply(trigger, result, listed: true),
        result.confirms
            ? PhotosSearchGateOutcome.recovered
            : PhotosSearchGateOutcome.failed,
        reason: '$snapshotGeneration/$resultGeneration',
      );
    }

    final before = gate.begin();
    gate.reset(); // a bind or an unbind
    expect(gate.isCurrent(before), isFalse);
    expect(
      gate.apply(before, _confirms(), listed: true),
      PhotosSearchGateOutcome.ignored,
    );
  });

  test('photos_search_a_result_from_before_a_bind_or_unbind_is_ignored_by_token_and_sends_nothing', () {
    final gate = PhotosSearchGate();
    final old = gate.begin();
    gate.reset();
    var notified = 0;
    gate.addListener(() => notified++);
    for (final result in [
      _confirms(),
      DiscoveryResult(_snapshot(DiscoveryStatus.failed), 1),
      DiscoveryResult(_snapshot(DiscoveryStatus.succeeded), 1, heldUntil: soon),
    ]) {
      expect(
        gate.apply(old, result, listed: true),
        PhotosSearchGateOutcome.ignored,
      );
    }
    expect(notified, 0, reason: 'nothing derives from it');
    expect(gate.cannotConfirm, isFalse);
    expect(gate.heldUntil, isNull);
  });

  test('photos_search_gate_clears_on_a_bind_or_unbind_and_keeps_no_query_or_results', () {
    final gate = PhotosSearchGate();
    gate.apply(
      gate.begin(),
      DiscoveryResult(_snapshot(DiscoveryStatus.succeeded), 1, heldUntil: soon),
      listed: true,
    );
    expect((gate.cannotConfirm, gate.heldUntil), (true, soon));
    expect(gate.sequence, 1);

    gate.reset();
    expect(
      (gate.cannotConfirm, gate.heldUntil, gate.sequence),
      (false, null, 0),
    );
    // The gate holds a flag, a time and a sequence; nothing else: a query, results and page
    // state live with the screen.
  });

  test('photos_search_gate_ignores_an_older_trigger_result_by_token_delivered_after_a_newer_confirmation', () {
    final gate = PhotosSearchGate();
    final older = gate.begin();
    final newer = gate.begin();
    expect(
      gate.apply(newer, _confirms(), listed: true),
      PhotosSearchGateOutcome.recovered,
    );
    expect(
      gate.apply(
        older,
        DiscoveryResult(_snapshot(DiscoveryStatus.failed), 1),
        listed: true,
      ),
      PhotosSearchGateOutcome.ignored,
    );
    expect(gate.cannotConfirm, isFalse, reason: 'the newer state is kept');
  });

  test('photos_search_gate_ignores_an_older_trigger_result_delivered_first_and_applies_the_newer', () {
    final gate = PhotosSearchGate();
    final older = gate.begin();
    final newer = gate.begin();
    expect(
      gate.apply(older, _confirms(), listed: true),
      PhotosSearchGateOutcome.ignored,
    );
    expect(gate.cannotConfirm, isFalse);
    expect(
      gate.apply(
        newer,
        DiscoveryResult(
          _snapshot(DiscoveryStatus.succeeded),
          1,
          heldUntil: soon,
        ),
        listed: true,
      ),
      PhotosSearchGateOutcome.held,
    );
    expect((gate.cannotConfirm, gate.heldUntil), (true, soon));
  });

  test('photos_search_a_stale_callback_is_ignored_entirely_and_nothing_derives_from_it', () {
    // Whatever its kind, an older trigger's result, and one from before a bind or unbind, is not
    // read: the gate is as it was, nothing is notified and nothing recovers or sends.
    final results = <String, DiscoveryResult>{
      'confirming': _confirms(),
      'unlisted': DiscoveryResult(
        _snapshot(DiscoveryStatus.succeeded, listed: false),
        1,
      ),
      'held': DiscoveryResult(
        _snapshot(DiscoveryStatus.succeeded),
        1,
        heldUntil: soon,
      ),
      'failed': DiscoveryResult(
        _snapshot(DiscoveryStatus.failed, retryAt: soon),
        1,
      ),
      'discarded': DiscoveryResult(
        _snapshot(DiscoveryStatus.pending),
        1,
        discardReason: DiscoveryDiscard.superseded,
      ),
    };
    for (final MapEntry(:key, :value) in results.entries) {
      final gate = PhotosSearchGate();
      var notified = 0;
      gate.addListener(() => notified++);
      // The gate already says "cannot confirm" until a time, from the latest trigger.
      final older = gate.begin();
      final latest = gate.begin();
      expect(
        gate.apply(
          latest,
          DiscoveryResult(
            _snapshot(DiscoveryStatus.succeeded),
            1,
            heldUntil: soon,
          ),
          listed: true,
        ),
        PhotosSearchGateOutcome.held,
      );
      final changes = notified;

      expect(
        gate.apply(older, value, listed: true),
        PhotosSearchGateOutcome.ignored,
        reason: '$key from an older trigger',
      );
      expect((gate.cannotConfirm, gate.heldUntil), (true, soon), reason: key);
      expect(notified, changes, reason: '$key: nothing is notified');

      gate.reset();
      expect(
        gate.apply(latest, value, listed: true),
        PhotosSearchGateOutcome.ignored,
        reason: '$key from before a bind or unbind',
      );
      expect((gate.cannotConfirm, gate.heldUntil), (false, null), reason: key);
    }
  });

  test('photos_search_gate_owns_the_trigger_sequence_across_back_and_closed_foregrounds_and_advances_before_the_refresh', () {
    final gate = PhotosSearchGate();
    expect(gate.sequence, 0);
    final first = gate.begin();
    expect(
      gate.sequence,
      1,
      reason: 'it advanced before any refresh could return a result',
    );
    expect(first.sequence, 1);
    // A screen that opens and closes between triggers touches none of it.
    final second = gate.begin();
    final third = gate.begin();
    expect(
      [first.sequence, second.sequence, third.sequence, gate.sequence],
      [1, 2, 3, 3],
    );
    expect(gate.isCurrent(third), isTrue);
    expect(gate.isCurrent(first), isFalse);
  });

  test('photos_search_recovers_only_when_confirms_and_photos_asset_is_listed_for_the_current_identity', () {
    final gate = PhotosSearchGate();
    expect(
      gate.apply(gate.begin(), _confirms(), listed: true),
      PhotosSearchGateOutcome.recovered,
    );
    expect(
      gate.apply(gate.begin(), _confirms(), listed: false),
      PhotosSearchGateOutcome.unlisted,
      reason: 'confirms alone is not enough',
    );
    for (final result in [
      DiscoveryResult(_snapshot(DiscoveryStatus.failed), 1),
      DiscoveryResult(_snapshot(DiscoveryStatus.pending), 1),
      DiscoveryResult(_snapshot(DiscoveryStatus.succeeded, generation: 2), 1),
    ]) {
      expect(
        gate.apply(gate.begin(), result, listed: true),
        PhotosSearchGateOutcome.failed,
        reason:
            'a result that does not confirm never recovers: ${result.snapshot.status}',
      );
      expect(gate.cannotConfirm, isTrue);
    }
  });

  test('photos_search_a_discarded_result_is_never_applied_and_never_sends', () {
    final gate = PhotosSearchGate();
    gate.apply(
      gate.begin(),
      DiscoveryResult(_snapshot(DiscoveryStatus.succeeded), 1, heldUntil: soon),
      listed: true,
    );
    for (final reason in DiscoveryDiscard.values) {
      expect(
        gate.apply(
          gate.begin(),
          DiscoveryResult(
            _snapshot(DiscoveryStatus.succeeded),
            1,
            discardReason: reason,
          ),
          listed: true,
        ),
        PhotosSearchGateOutcome.discarded,
        reason: '$reason',
      );
      expect(
        (gate.cannotConfirm, gate.heldUntil),
        (true, soon),
        reason: 'the gate is as it was; the screen reads the binding, not the result',
      );
    }
  });

  test('photos_search_held_time_source_is_the_stored_held_until_copied_from_the_held_result_or_the_snapshot_retry_at', () {
    final gate = PhotosSearchGate();
    gate.apply(
      gate.begin(),
      DiscoveryResult(_snapshot(DiscoveryStatus.succeeded), 1, heldUntil: soon),
      listed: true,
    );
    expect(gate.heldUntil, soon, reason: 'from the held trigger\'s own result');

    final later = soon.add(const Duration(minutes: 3));
    gate.apply(
      gate.begin(),
      DiscoveryResult(_snapshot(DiscoveryStatus.failed, retryAt: later), 1),
      listed: true,
    );
    expect(gate.heldUntil, later, reason: 'from the snapshot\'s retryAt');

    gate.apply(
      gate.begin(),
      DiscoveryResult(_snapshot(DiscoveryStatus.failed), 1),
      listed: true,
    );
    expect(gate.cannotConfirm, isTrue);
    expect(gate.heldUntil, isNull, reason: 'no usable Retry-After: no time');
  });

  test('a_held_time_is_clamped_before_it_is_shown', () {
    final now = DateTime.utc(2030, 1, 1, 12);
    expect(photosSearchHeldUntilToShow(null, now), isNull);
    expect(
      photosSearchHeldUntilToShow(now.subtract(const Duration(hours: 1)), now),
      isNull,
      reason: 'a time that has passed says nothing',
    );
    expect(photosSearchHeldUntilToShow(now, now), isNull);
    final soonEnough = now.add(const Duration(minutes: 2));
    expect(photosSearchHeldUntilToShow(soonEnough, now), soonEnough);
    expect(
      photosSearchHeldUntilToShow(DateTime.utc(9999), now),
      now.add(photosSearchRetryAfterCap),
      reason: 'an absurd wait is read as the cap',
    );
  });
}

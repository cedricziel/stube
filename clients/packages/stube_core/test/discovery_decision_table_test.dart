import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show reply;

typedef _T = DiscoveryTrigger;

/// One cell of the design's decision table: the state before, the trigger, and what must follow.
class _Cell {
  const _Cell(
    this.name,
    this.before,
    this.act, {
    required this.sent,
    required this.status,
    this.discard,
  });

  final String name;
  final void Function(Rig rig) before;
  final Outcome Function(Rig rig) act;
  final int sent;
  final DiscoveryStatus status;
  final DiscoveryDiscard? discard;
}

void _succeeded(Rig rig) {
  rig.respondOk();
  rig.bind(hostX);
  rig.flush();
  rig.advance(const Duration(seconds: 5));
  rig.respond = null;
}

void _removed(Rig rig) {
  _succeeded(rig);
  rig.removed.add(hostX);
}

Outcome _bind(Rig rig) => rig.bind(hostX, trigger: _T.sessionReplacement);

final _cells = [
  _Cell(
    'decision_table_row_1_foreground',
    (_) {},
    (r) => r.refresh(_T.foreground),
    sent: 0,
    status: DiscoveryStatus.idle,
    discard: DiscoveryDiscard.unbound,
  ),
  _Cell(
    'decision_table_row_1_manual_retry',
    (_) {},
    (r) => r.refresh(_T.manualRetry),
    sent: 0,
    status: DiscoveryStatus.idle,
    discard: DiscoveryDiscard.unbound,
  ),
  _Cell(
    'decision_table_row_6_bind',
    (r) => r.removed.add(hostX),
    _bind,
    sent: 0,
    status: DiscoveryStatus.idle,
    discard: DiscoveryDiscard.storedServerChanged,
  ),
  _Cell(
    'decision_table_row_6_foreground',
    _removed,
    (r) => r.refresh(_T.foreground),
    sent: 0,
    status: DiscoveryStatus.idle,
    discard: DiscoveryDiscard.storedServerChanged,
  ),
  _Cell(
    'decision_table_row_6_manual_retry',
    _removed,
    (r) => r.refresh(_T.manualRetry),
    sent: 0,
    status: DiscoveryStatus.idle,
    discard: DiscoveryDiscard.storedServerChanged,
  ),
  _Cell(
    'decision_table_row_7_bind',
    _succeeded,
    _bind,
    sent: 1,
    status: DiscoveryStatus.pending,
  ),
  _Cell(
    'decision_table_row_7_foreground',
    _succeeded,
    (r) => r.refresh(_T.foreground),
    sent: 1,
    status: DiscoveryStatus.pending,
  ),
  _Cell(
    'decision_table_row_7_manual_retry',
    _succeeded,
    (r) => r.refresh(_T.manualRetry),
    sent: 1,
    status: DiscoveryStatus.pending,
  ),
];

void main() {
  for (final cell in _cells) {
    test(cell.name, () {
      withRig((rig) {
        cell.before(rig);
        final before = rig.requests;
        final out = cell.act(rig);
        rig.flush();
        expect(rig.requests - before, cell.sent);
        expect(rig.availability.snapshot.status, cell.status);
        final result = out.result;
        if (cell.sent == 1) {
          expect(out.count, 0, reason: 'a sender waits for its own reply');
          rig.answerOk(rig.held.length - 1, hostX);
          rig.flush();
          expect(out.result!.confirms, isTrue);
          expect(out.result!.discarded, isFalse);
        } else {
          expect(out.count, 1);
          expect(result!.discardReason, cell.discard);
          expect(result.confirms, isFalse);
        }
      });
    });
  }

  group('U column', () {
    void unbind(Rig rig) =>
        rig.availability.unbind(reason: DiscoveryUnbind.signOut);

    void expectUnbound(Rig rig, {required int sent}) {
      expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
      expect(rig.availability.snapshot.identity, isNull);
      expect(rig.requests, sent);
    }

    test('decision_table_row_1_unbind', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        unbind(rig);
        rig.flush();
        expectUnbound(rig, sent: 0);
        expect(events, isEmpty, reason: 'a no-op');
      });
    });

    test('decision_table_row_2_unbind', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        unbind(rig);
        rig.flush();
        expect(sender.result!.discardReason, DiscoveryDiscard.unbound);
        expectUnbound(rig, sent: 1);
      });
    });

    test('decision_table_row_2_unbind_with_a_joined_manual_retry', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        final retry = rig.refresh(_T.manualRetry);
        unbind(rig);
        expectUnbound(rig, sent: 1);
        expect([sender.count, retry.count], [0, 0], reason: 'T(a)');
        rig.flush();
        for (final o in [sender, retry]) {
          expect(o.count, 1);
          expect(o.result!.discardReason, DiscoveryDiscard.unbound);
        }
      });
    });

    test('decision_table_row_6_unbind', () {
      withRig((rig) {
        rig.respondOk();
        rig.bind(hostX);
        rig.flush();
        expect(rig.availability.snapshot.status, DiscoveryStatus.succeeded);
        expect(rig.availability.snapshot.confirmation, isNotNull);
        rig.removed.add(hostX);
        final sent = rig.requests;
        final lookups = rig.lookups.length;
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        unbind(rig);
        rig.flush();
        expectUnbound(rig, sent: sent);
        expect(rig.availability.snapshot.confirmation, isNull);
        expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
        expect(
          rig.lookups,
          hasLength(lookups),
          reason: 'unbind never looks up',
        );
      });
    });

    test('decision_table_row_6_unbind_while_unbound_by_row_6_is_row_1', () {
      withRig((rig) {
        rig.removed.add(hostX);
        rig.bind(hostX);
        rig.flush();
        final lookups = rig.lookups.length;
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        unbind(rig);
        expectUnbound(rig, sent: 0);
        expect(events, isEmpty, reason: 'row 6 already left it unbound');
        expect(rig.lookups, hasLength(lookups));
      });
    });

    test('decision_table_row_7_unbind', () {
      withRig((rig) {
        _succeeded(rig);
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        unbind(rig);
        rig.flush();
        expectUnbound(rig, sent: 1);
        expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
      });
    });
  });

  group('rows 2, 4 and 5', () {
    void inFlight(Rig rig) => rig.bind(hostX);
    void succeededAtZero(Rig rig) {
      rig.bind(hostX);
      rig.answerOk(0, hostX);
      rig.flush();
    }

    void failedAtZero(Rig rig) {
      rig.bind(hostX);
      rig.answer(0, 500);
      rig.flush();
    }

    // name, state before, gap before the trigger, trigger, requests it sends, shared result.
    final cells =
        <
          (
            String,
            void Function(Rig),
            int,
            Outcome Function(Rig),
            int,
            DiscoveryShared?,
          )
        >[
          (
            'row_2_foreground',
            inFlight,
            1,
            (r) => r.refresh(_T.foreground),
            0,
            DiscoveryShared.joined,
          ),
          (
            'row_2_manual_retry',
            inFlight,
            10,
            (r) => r.refresh(_T.manualRetry),
            0,
            DiscoveryShared.joined,
          ),
          ('row_2_bind', inFlight, 1, _bind, 1, null),
          (
            'row_4_foreground',
            succeededAtZero,
            1,
            (r) => r.refresh(_T.foreground),
            0,
            DiscoveryShared.reused,
          ),
          (
            'row_4_manual_retry',
            succeededAtZero,
            1,
            (r) => r.refresh(_T.manualRetry),
            1,
            null,
          ),
          ('row_4_bind', succeededAtZero, 1, _bind, 1, null),
          (
            'row_5_foreground',
            failedAtZero,
            1,
            (r) => r.refresh(_T.foreground),
            0,
            DiscoveryShared.reused,
          ),
          (
            'row_5_manual_retry',
            failedAtZero,
            1,
            (r) => r.refresh(_T.manualRetry),
            1,
            null,
          ),
          ('row_5_bind', failedAtZero, 1, _bind, 1, null),
        ];
    for (final (name, before, gap, act, sent, shared) in cells) {
      test('decision_table_$name', () {
        withRig((rig) {
          before(rig);
          rig.advance(Duration(seconds: gap));
          final held = rig.held.length;
          final requests = rig.requests;
          final out = act(rig);
          rig.flush();
          expect(rig.requests - requests, sent);
          if (sent == 1) {
            expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
            rig.answerOk(held, hostX);
            rig.flush();
            expect(out.result!.confirms, isTrue);
            expect(out.result!.shared, isNull);
          } else if (shared == DiscoveryShared.joined) {
            expect(out.count, 0, reason: 'a joiner waits for the round');
            expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
            rig.answerOk(held - 1, hostX);
            rig.flush();
            expect(out.result!.shared, shared);
            expect(out.result!.confirms, isTrue);
          } else {
            expect(out.result!.shared, shared);
            expect(out.result!.discarded, isFalse);
            final ok = name.startsWith('row_4');
            expect(out.result!.confirms, ok);
            expect(
              rig.availability.snapshot.status,
              ok ? DiscoveryStatus.succeeded : DiscoveryStatus.failed,
            );
          }
        });
      });
    }

    for (final (row, before) in [('4', succeededAtZero), ('5', failedAtZero)]) {
      test('decision_table_row_${row}_unbind', () {
        withRig((rig) {
          before(rig);
          rig.availability.unbind(reason: DiscoveryUnbind.signOut);
          expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
          expect(rig.requests, 1);
        });
      });
    }
  });

  group('row 3', () {
    void limited(Rig rig) {
      rig.bind(hostX);
      rig.held[0].complete(reply(429, '', {'retry-after': '60'}));
      rig.flush();
    }

    final until = t0.add(const Duration(seconds: 60));

    for (final trigger in [_T.foreground, _T.manualRetry]) {
      test(
        'decision_table_row_3_${trigger == _T.foreground ? 'foreground' : 'manual_retry'}',
        () {
          withRig((rig) {
            limited(rig);
            rig.advance(const Duration(seconds: 5));
            final before = rig.availability.snapshot;
            final out = rig.refresh(trigger);
            rig.flush();
            expect(rig.requests, 1);
            expect(out.result!.heldUntil, until);
            expect(out.result!.discarded || out.result!.confirms, isFalse);
            expect(out.result!.shared, isNull);
            expect(identical(rig.availability.snapshot, before), isTrue);
          });
        },
      );
    }

    test('decision_table_row_3_bind', () {
      withRig((rig) {
        limited(rig);
        final out = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        rig.flush();
        expect(rig.requests, 1);
        expect(out.result!.heldUntil, until);
        expect(out.result!.confirms, isFalse);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, until);
        expect(snapshot.confirmation, isNull);
      });
    });

    test('decision_table_row_3_unbind', () {
      withRig((rig) {
        limited(rig);
        rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        rig.availability.unbind(reason: DiscoveryUnbind.signOut);
        rig.flush();
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        expect(events.map((e) => e.status), [DiscoveryStatus.idle]);
        expect(rig.requests, 1);
      });
    });
  });
}

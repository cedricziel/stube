import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';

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
}

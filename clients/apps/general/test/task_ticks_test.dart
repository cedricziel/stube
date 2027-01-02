import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/task_ticks.dart';

typedef _Task = ({String id, bool done});

void main() {
  late List<(String id, String key)> sent;
  late Completer<void> gate;
  Object? failure;
  var keys = 0;

  TaskTicks<_Task> ticks() => TaskTicks(
    idOf: (row) => row.id,
    isDone: (row) => row.done,
    newKey: () => 'key${keys++}',
    send: (row, key) async {
      sent.add((row.id, key));
      await gate.future;
      if (failure case final error?) throw error;
      return (id: row.id, done: !row.done);
    },
    refusal: (_, error) => error is String ? error : null,
    unchanged: (_) async => true,
    read: () async {},
  );

  setUp(() {
    sent = [];
    gate = Completer();
    failure = null;
    keys = 0;
  });

  for (final (name, end) in [
    ('dropped', (TaskTicks<_Task> ticks) => ticks.drop()),
    ('disposed', (TaskTicks<_Task> ticks) => ticks.dispose()),
  ]) {
    test('nothing more is sent once they are $name', () async {
      failure = 'gone';
      final ended = ticks()
        ..press((id: 'milk', done: false))
        ..press((id: 'eggs', done: false));
      end(ended);
      gate.complete();
      await pumpEventQueue();
      expect(sent, [('milk', 'key0')]);
      expect(ended.refused, isEmpty);
    });
  }

  test(
    'the next page sends what was left alone, and only when asked',
    () async {
      final earlier = ticks()
        ..press((id: 'milk', done: false))
        ..press((id: 'eggs', done: false));
      final next = ticks()..takeOver(earlier.unsent);
      earlier.dispose();
      gate.complete();
      await pumpEventQueue();
      expect(sent, [('milk', 'key0')]);
      // The late answer belongs to the earlier page.
      expect(next.lost?.row.id, 'milk');
      expect(next.waiting, 1);

      next.retry();
      await pumpEventQueue();
      expect(sent, [('milk', 'key0'), ('milk', 'key0'), ('eggs', 'key1')]);
      expect(next.unsent, isEmpty);
      next.dispose();
    },
  );
}

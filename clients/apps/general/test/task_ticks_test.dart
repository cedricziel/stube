import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/task_ticks.dart';

typedef _Task = ({String id, bool done});

void main() {
  late List<(String id, String key)> sent;
  late List<(String id, String? why)> unseen;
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
    unseen: (row, why) => unseen.add((row.id, why)),
  );

  setUp(() {
    sent = [];
    unseen = [];
    gate = Completer();
    failure = null;
    keys = 0;
  });

  test('what waits is sent after the page closed', () async {
    ticks()
      ..press((id: 'milk', done: false))
      ..press((id: 'eggs', done: false))
      ..dispose();
    gate.complete();
    await pumpEventQueue();
    expect(sent, [('milk', 'key0'), ('eggs', 'key1')]);
    expect(unseen, isEmpty);
  });

  for (final (name, error, why, count) in [
    ('a refusal', 'gone', 'gone', 2),
    ('a lost answer', TimeoutException(null), null, 1),
  ]) {
    test('$name after the page closed is said', () async {
      failure = error;
      ticks()
        ..press((id: 'milk', done: false))
        ..press((id: 'eggs', done: false))
        ..dispose();
      gate.complete();
      await pumpEventQueue();
      expect(sent, hasLength(count));
      expect(unseen.first, ('milk', why));
      expect(unseen, hasLength(count));
    });
  }

  test('the next page sends what was left only when asked', () async {
    final earlier = ticks()
      ..press((id: 'milk', done: false))
      ..press((id: 'eggs', done: false));
    final next = ticks()..takeOver(earlier.unsent);
    expect(next.lost?.row.id, 'milk');
    expect(next.waiting, 1);
    expect(sent, hasLength(1));

    gate.complete();
    next.retry();
    await pumpEventQueue();
    expect(sent.toSet(), {('milk', 'key0'), ('eggs', 'key1')});
    expect(next.unsent, isEmpty);
    next.dispose();
  });
}

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/read_count.dart';

void main() {
  var now = DateTime(2026);
  var reads = 0;
  late Completer<int?> answer;
  late ReadCount count;

  setUp(() {
    now = DateTime(2026);
    reads = 0;
    count = ReadCount(now: () => now);
  });

  Future<void> refresh() => count.refresh(() {
    reads++;
    answer = Completer<int?>();
    return answer.future;
  });

  test('reads at most once a minute', () async {
    unawaited(refresh());
    answer.complete(2);
    await pumpEventQueue();
    now = now.add(const Duration(seconds: 59));
    unawaited(refresh());
    expect(reads, 1);
    expect(count.value, 2);
    now = now.add(const Duration(seconds: 1));
    unawaited(refresh());
    expect(reads, 2);
  });

  test(
    'a failed read keeps the count and does not use up the minute',
    () async {
      unawaited(refresh());
      answer.complete(2);
      await pumpEventQueue();
      now = now.add(const Duration(minutes: 1));
      unawaited(refresh());
      answer.complete(null);
      await pumpEventQueue();
      expect(count.value, 2);
      unawaited(refresh());
      expect(reads, 3);
    },
  );

  test('a report outdates a read begun before it', () async {
    final read = refresh();
    count.report(1);
    answer.complete(5);
    await read;
    expect(count.value, 1);
    count.report(null);
    expect(count.value, 0);
  });

  test('clear drops the count, a read under way and the wait', () async {
    final read = refresh();
    count
      ..report(4)
      ..clear();
    answer.complete(5);
    await read;
    expect(count.value, 0);
    unawaited(refresh());
    expect(reads, 2);
  });

  test('a read that need not wait runs within the minute', () async {
    unawaited(refresh());
    answer.complete(2);
    await pumpEventQueue();
    unawaited(count.refresh(() async => 3, throttled: false));
    await pumpEventQueue();
    expect(count.value, 3);
  });

  test('an earlier read never overwrites a later one', () async {
    final first = Completer<int?>();
    final read = count.refresh(() => first.future);
    await count.refresh(() async => 7, throttled: false);
    first.complete(5);
    await read;
    expect(count.value, 7);
  });
}

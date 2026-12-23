// Retry all when the queue fails after it moved some files: what was moved goes on, and the
// failure is still the caller's to see.

import 'package:drift/drift.dart';
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';

import 'foreground_support.dart';

void main() {
  late Harness h;
  late _FailsFor gate;

  setUp(() async {
    gate = _FailsFor();
    h = await Harness.open(
      executor: NativeDatabase.memory().interceptWith(gate),
    );
    h.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      h.bridge.declared[i] = 40 + i;
    }
  });
  tearDown(() => h.dispose());

  test(
    'a_retry_all_that_fails_midway_still_goes_on_with_what_it_moved',
    () async {
      h.loseClaims = true;
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      // A lost blob comes back as a wait first; the engine's own looks take it to held.
      var items = await h.rig.queue.items('b1');
      for (var i = 0; i < 40; i++) {
        if (items.every(
          (x) => x.state == 'held' && x.reason == 'blob_missing',
        )) {
          break;
        }
        await h.engine.resume('b1');
        await h.engine.whenIdle();
        items = await h.rig.queue.items('b1');
      }
      expect(
        items.map((i) => [i.state, i.reason]),
        everyElement(['held', 'blob_missing']),
      );

      h.loseClaims = false;
      gate.failFor = items.last.id;
      await expectLater(h.engine.retryAll('b1'), throwsA(isA<Object>()));
      gate.failFor = null;

      // Nothing here resumes the share: only what retryAll itself did can send the two it moved.
      await h.engine.whenIdle();
      items = await h.rig.queue.items('b1');
      expect(items.map((i) => i.state), [
        'done',
        'done',
        'held',
      ], reason: 'the two it moved were sent; the one it could not move waits');
    },
  );
}

/// Fails the write that touches one item, as a queue that went wrong midway would.
final class _FailsFor extends QueryInterceptor {
  String? failFor;

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (failFor != null && args.contains(failFor)) {
      throw StateError('the queue failed');
    }
    return super.runUpdate(executor, statement, args);
  }
}

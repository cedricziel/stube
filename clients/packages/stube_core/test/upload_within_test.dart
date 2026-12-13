import 'dart:async';

import 'package:stube_core/src/upload/abort.dart';
import 'package:stube_core/src/upload/within.dart';
import 'package:test/test.dart';

import 'support/manual_timers.dart';

void main() {
  late ManualTimers timers;
  late Completer<void> caller;
  late CancelSignal signal;

  setUp(() {
    timers = ManualTimers();
    caller = Completer<void>();
    signal = CancelSignal(caller.future);
  });

  const limit = Duration(seconds: 10);

  Future<Object?> outcome(Future<Object?> wait) =>
      wait.then<Object?>((v) => v, onError: (Object e) => e);

  test('a_wait_that_completes_leaves_no_listener_and_no_timer', () async {
    final work = Completer<int>();
    final wait = outcome(within(work.future, limit, signal, timers.call));
    expect((signal.listening, timers.active), (1, 1));

    work.complete(7);

    expect(await wait, 7);
    expect((signal.listening, timers.active), (0, 0));
  });

  test('a_wait_that_times_out_leaves_no_listener_and_no_timer', () async {
    final work = Completer<int>();
    final wait = outcome(within(work.future, limit, signal, timers.call));

    await timers.advance(limit);

    expect(await wait, isA<WaitTimedOut>());
    expect((signal.listening, timers.active), (0, 0));
    work.complete(1);
    await pumpEventQueue();
  });

  test('a_wait_that_is_cancelled_leaves_no_listener_and_no_timer', () async {
    final work = Completer<int>();
    final wait = outcome(within(work.future, limit, signal, timers.call));

    caller.complete();

    expect(await wait, isA<WaitCancelled>());
    expect((signal.listening, timers.active), (0, 0));
    work.completeError(StateError('late'));
    await pumpEventQueue();
  });

  test('a_wait_that_errors_leaves_no_listener_and_no_timer', () async {
    final work = Completer<int>();
    final wait = outcome(within(work.future, limit, signal, timers.call));

    work.completeError(StateError('store down'));

    expect(await wait, isA<StateError>());
    expect((signal.listening, timers.active), (0, 0));
  });

  test('many_waits_in_a_row_leave_nothing_behind', () async {
    for (var i = 0; i < 20; i++) {
      final work = Completer<int>();
      final wait = outcome(within(work.future, limit, signal, timers.call));
      i.isEven ? work.complete(i) : await timers.advance(limit);
      await wait;
      expect((signal.listening, timers.active), (0, 0), reason: 'wait $i');
    }
  });

  test('a_wait_begun_after_the_cancel_ends_at_once', () async {
    caller.complete();
    await pumpEventQueue();

    final wait = outcome(
      within(Completer<int>().future, limit, signal, timers.call),
    );

    expect(await wait, isA<WaitCancelled>());
    expect((signal.listening, timers.active), (0, 0));
  });
}

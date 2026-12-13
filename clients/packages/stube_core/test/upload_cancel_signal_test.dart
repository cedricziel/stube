import 'dart:async';

import 'package:stube_core/src/upload/abort.dart';
import 'package:test/test.dart';

void main() {
  test('a_signal_keeps_no_listener_for_a_request_that_ended', () async {
    final caller = Completer<void>();
    final signal = CancelSignal(caller.future);

    for (var i = 0; i < 50; i++) {
      RequestAbort(
        cancel: signal,
        deadline: const Duration(seconds: 30),
        grace: const Duration(seconds: 30),
      ).dispose();
    }

    expect(signal.listening, 0);
  });

  test('a_live_request_listens_once_and_hears_the_cancel_once', () async {
    final caller = Completer<void>();
    final signal = CancelSignal(caller.future);
    final abort = RequestAbort(
      cancel: signal,
      deadline: const Duration(seconds: 30),
      grace: const Duration(seconds: 30),
    );
    var heard = 0;
    unawaited(abort.trigger.then((_) => heard++));
    expect(signal.listening, 1);

    caller.complete();
    await pumpEventQueue();
    abort.dispose();

    expect((signal.fired, heard, abort.byCaller), (true, 1, true));
    expect(signal.listening, 0);
  });

  test('a_listener_added_after_the_cancel_is_called_at_once', () async {
    final signal = CancelSignal(Future<void>.value());
    await pumpEventQueue();
    var called = 0;

    signal.listen(() => called++);

    expect((called, signal.listening), (1, 0));
  });

  test('a_signal_without_a_future_never_fires', () {
    final signal = CancelSignal(null);
    expect(signal.fired, isFalse);
  });
}

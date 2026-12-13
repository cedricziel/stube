import 'dart:async';

import 'abort.dart';
import 'timeouts.dart' show UploadTimerFactory;

/// A wait that ran past its deadline.
final class WaitTimedOut implements Exception {
  /// A wait that ran out of time.
  const WaitTimedOut();
}

/// A wait that the caller's cancellation ended.
final class WaitCancelled implements Exception {
  /// A wait that the caller cancelled.
  const WaitCancelled();
}

/// The result of [work], waited for at most [limit] and not past [cancel].
///
/// Throws [WaitTimedOut] or [WaitCancelled] when the wait ends first; what [work] does
/// after that is ignored, its error included.
Future<T> within<T>(
  Future<T> work,
  Duration limit,
  CancelSignal cancel,
  UploadTimerFactory timers,
) {
  final done = Completer<T>();
  void end(Object error) {
    if (!done.isCompleted) done.completeError(error);
  }

  final timer = timers(limit, () => end(const WaitTimedOut()));
  final unlisten = cancel.listen(() => end(const WaitCancelled()));
  work.then(
    (value) {
      if (!done.isCompleted) done.complete(value);
    },
    onError: (Object error, StackTrace stack) {
      if (!done.isCompleted) done.completeError(error, stack);
    },
  );
  return done.future.whenComplete(() {
    timer.cancel();
    unlisten();
  });
}

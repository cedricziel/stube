import 'dart:async';

import 'package:http/http.dart' as http;

import 'timeouts.dart' show UploadTimerFactory;

/// The caller's cancellation for one call, listened to once however many requests and waits
/// the call makes.
///
/// It is a single listener on the caller's future; whoever needs to know [listen]s here and
/// takes the listener away when done, so that nothing builds up over a long call.
final class CancelSignal {
  /// A signal that fires when [future] completes, with a value or with an error.
  CancelSignal(Future<void>? future) {
    future?.then((_) => _fire(), onError: (Object _) => _fire());
  }

  final _listeners = <void Function()>{};

  /// Whether the caller cancelled.
  bool fired = false;

  /// How many listeners are waiting.
  int get listening => _listeners.length;

  /// Calls [listener] when the caller cancels, at once when it already did; the result
  /// takes the listener away.
  void Function() listen(void Function() listener) {
    if (fired) {
      listener();
      return () {};
    }
    _listeners.add(listener);
    return () => _listeners.remove(listener);
  }

  void _fire() {
    fired = true;
    final waiting = _listeners.toList();
    _listeners.clear();
    for (final listener in waiting) {
      listener();
    }
  }
}

/// One request's way out: the caller's cancellation or its deadline.
///
/// [trigger] is the abort trigger of the request; it only ever completes normally. When it
/// fires, a transport that honours it closes the socket and cancels the body. One that does
/// not is waited for [grace] and then given up on: [gaveUp] fails with an
/// [http.RequestAbortedException], which the caller maps to `cancelled` or `timedOut`.
final class RequestAbort {
  /// An abort that fires when [cancel] completes or after [deadline].
  RequestAbort({
    required CancelSignal? cancel,
    required Duration deadline,
    required this.grace,
    this._noProgress,
    this._timers = Timer.new,
  }) {
    _deadline = _timers(deadline, () => _fire(byCaller: false));
    _unlisten = cancel?.listen(() => _fire(byCaller: true));
  }

  /// How long to wait for a fired abort to settle.
  final Duration grace;

  final Duration? _noProgress;
  final UploadTimerFactory _timers;
  final _trigger = Completer<void>();
  final _gaveUp = Completer<Never>();
  Timer? _deadline;
  Timer? _watchdog;
  Timer? _backstop;
  void Function()? _unlisten;
  var _done = false;
  var _bodyHandedOver = false;
  var _byCaller = false;

  /// Completes (normally) when the request is to be aborted.
  Future<void> get trigger => _trigger.future;

  /// Fails with [http.RequestAbortedException] once an abort did not settle in time.
  Future<Never> get gaveUp => _gaveUp.future;

  /// Whether an abort fired.
  bool get fired => _trigger.isCompleted;

  /// Whether the caller, not a deadline, fired the abort.
  bool get byCaller => _byCaller;

  /// Notes that the body moved: the no-progress wait starts (the transport began to pull
  /// the body) or starts again (a chunk went through). It does nothing once the body has
  /// been handed over entirely, or without a no-progress wait.
  void touch() {
    final wait = _noProgress;
    if (wait == null || _done || _bodyHandedOver || _trigger.isCompleted) {
      return;
    }
    _watchdog?.cancel();
    _watchdog = _timers(wait, () => _fire(byCaller: false));
  }

  /// Ends the no-progress wait for good: the last byte of the body is with the transport,
  /// and what remains (the server's answer) is bounded by the deadline alone.
  void bodyHandedOver() {
    _bodyHandedOver = true;
    _watchdog?.cancel();
  }

  void _fire({required bool byCaller}) {
    if (_done || _trigger.isCompleted) return;
    _byCaller = byCaller;
    _trigger.complete();
    _backstop = _timers(grace, () {
      if (!_done && !_gaveUp.isCompleted) {
        _gaveUp.completeError(http.RequestAbortedException());
      }
    });
  }

  /// Ends the request's timers; nothing fires afterwards.
  void dispose() {
    _done = true;
    _deadline?.cancel();
    _watchdog?.cancel();
    _backstop?.cancel();
    _unlisten?.call();
  }
}

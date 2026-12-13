import 'dart:async';

import 'package:http/http.dart' as http;

/// One request's way out: the caller's cancellation or its deadline.
///
/// [trigger] is the abort trigger of the request; it only ever completes normally. When it
/// fires, a transport that honours it closes the socket and cancels the body. One that does
/// not is waited for [grace] and then given up on: [gaveUp] fails with an
/// [http.RequestAbortedException], which the caller maps to `cancelled` or `timedOut`.
final class RequestAbort {
  /// An abort that fires when [cancel] completes or after [deadline].
  RequestAbort({
    required Future<void>? cancel,
    required Duration deadline,
    required this.grace,
    this._noProgress,
  }) {
    _deadline = Timer(deadline, () => _fire(byCaller: false));
    touch();
    cancel?.then((_) => _fire(byCaller: true));
  }

  /// How long to wait for a fired abort to settle.
  final Duration grace;

  final Duration? _noProgress;
  final _trigger = Completer<void>();
  final _gaveUp = Completer<Never>();
  Timer? _deadline;
  Timer? _watchdog;
  Timer? _backstop;
  var _done = false;
  var _byCaller = false;

  /// Completes (normally) when the request is to be aborted.
  Future<void> get trigger => _trigger.future;

  /// Fails with [http.RequestAbortedException] once an abort did not settle in time.
  Future<Never> get gaveUp => _gaveUp.future;

  /// Whether an abort fired.
  bool get fired => _trigger.isCompleted;

  /// Whether the caller, not a deadline, fired the abort.
  bool get byCaller => _byCaller;

  /// Notes that the request moved, which starts the no-progress wait again.
  void touch() {
    final wait = _noProgress;
    if (wait == null || _done || _trigger.isCompleted) return;
    _watchdog?.cancel();
    _watchdog = Timer(wait, () => _fire(byCaller: false));
  }

  void _fire({required bool byCaller}) {
    if (_done || _trigger.isCompleted) return;
    _byCaller = byCaller;
    _trigger.complete();
    _backstop = Timer(grace, () {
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
  }
}

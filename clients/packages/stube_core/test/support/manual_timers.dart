import 'dart:async';

import 'package:test/test.dart';

/// Timers that fire only when the test moves time on, so that no test waits for a clock.
class ManualTimers {
  var _now = Duration.zero;
  final _timers = <_ManualTimer>[];

  /// The factory to give the uploader.
  Timer call(Duration duration, void Function() callback) {
    final timer = _ManualTimer(_now + duration, callback);
    _timers.add(timer);
    return timer;
  }

  /// How many timers are waiting.
  int get active => _timers.where((t) => t.isActive).length;

  /// Moves time on by [by], firing the timers that fall due in order and letting the
  /// program settle after each.
  Future<void> advance(Duration by) async {
    await pumpEventQueue();
    final end = _now + by;
    while (true) {
      final due = _timers.where((t) => t.isActive && t.due <= end).toList()
        ..sort((a, b) => a.due.compareTo(b.due));
      if (due.isEmpty) break;
      final next = due.first;
      _now = next.due;
      next.fire();
      await pumpEventQueue();
    }
    _now = end;
    await pumpEventQueue();
  }
}

class _ManualTimer implements Timer {
  _ManualTimer(this.due, this._callback);

  final Duration due;
  final void Function() _callback;
  var _active = true;
  var _ticks = 0;

  void fire() {
    _active = false;
    _ticks++;
    _callback();
  }

  @override
  void cancel() => _active = false;

  @override
  bool get isActive => _active;

  @override
  int get tick => _ticks;
}

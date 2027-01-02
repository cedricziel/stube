import 'dart:async';

import 'package:flutter/foundation.dart';

enum _TickState { waiting, sent, made, lost }

/// What was asked of a task by its box. It names no page, so that the page after signing in again
/// can send it.
final class TaskTick<T> {
  TaskTick._(this.row, this.key, {required this.to}) : started = DateTime.now();

  /// The same for another page. An answer that the earlier one still gets does not change it.
  TaskTick._left(TaskTick<T> tick)
    : row = tick.row,
      key = tick.key,
      to = tick.to,
      started = tick.started,
      _again = tick._again,
      _state = switch (tick._state) {
        _TickState.sent => _TickState.lost,
        final state => state,
      };

  /// Makes sending it again safe.
  final String key;

  /// What its box shows while nothing went wrong.
  final bool to;

  /// The server forgets the key after a day.
  final DateTime started;

  /// The task as it was, or as the server returned it.
  T row;
  _TickState _state = _TickState.waiting;

  /// It was sent before.
  bool _again = false;
}

/// The boxes of Hub's Tasks. Each tick is taken at once and sent after the one before it,
/// whichever list is open. The list is read once, after the last answer.
class TaskTicks<T> extends ChangeNotifier {
  /// What the page does for its boxes.
  TaskTicks({
    required this.idOf,
    required this.isDone,
    required this.newKey,
    required this.send,
    required this.refusal,
    required this.unchanged,
    required this.read,
    required this.unseen,
  });

  /// The list is read this long after the last answer, so no row moves under the next tick.
  static const rest = Duration(milliseconds: 700);

  /// The ID of a task.
  final String Function(T row) idOf;

  /// Whether a task is done.
  final bool Function(T row) isDone;

  /// A key under which the server makes a change only once.
  final String Function() newKey;

  /// Asks the server for the other state of a task, and answers the task as it is then.
  final Future<T> Function(T row, String key) send;

  /// Why the server refused it. Null when the answer does not say what happened.
  final String? Function(T row, Object error) refusal;

  /// Reads the list, and says whether the task is still as it was.
  final Future<bool> Function(T row) unchanged;

  /// Reads the list after the last answer.
  final Future<void> Function() read;

  /// Says what went wrong after the page closed; without a reason the outcome is unknown.
  final void Function(T row, String? why) unseen;

  List<TaskTick<T>> _all = [];
  Timer? _rest;
  bool _sending = false;
  bool _gone = false;

  /// What the server did not make, and why.
  Map<String, ({T row, String why})> refused = {};

  /// The one whose outcome nobody knows. Nothing after it is sent until it is sent again.
  TaskTick<T>? get lost =>
      _all.where((tick) => tick._state == _TickState.lost).firstOrNull;

  /// What the server did not confirm yet, the lost one included.
  List<TaskTick<T>> get unsent => [
    for (final tick in _all)
      if (tick._state != _TickState.made) tick,
  ];

  /// How many were not sent yet.
  int get waiting =>
      _all.where((tick) => tick._state == _TickState.waiting).length;

  /// More is to come: an answer, or the read after the last one.
  bool get moving => lost == null && (_rest != null || unsent.isNotEmpty);

  TaskTick<T>? _of(String id) =>
      _all.where((tick) => idOf(tick.row) == id).firstOrNull;

  /// What the box of a task shows, if something was asked of it.
  bool? shows(String id) => switch (_of(id)) {
    final tick? => tick._state == _TickState.lost ? !tick.to : tick.to,
    null => null,
  };

  /// Its answer is awaited, or what was done cannot be undone here.
  bool holds(String id) {
    final tick = _of(id);
    return lost != null ||
        tick?._state == _TickState.sent ||
        tick?._state == _TickState.made && isDone(tick!.row) != tick.to;
  }

  /// Ticks a task, or takes that back.
  void press(T row) {
    final id = idOf(row);
    if (holds(id)) return;
    final before = _of(id);
    _all.remove(before);
    refused.remove(id);
    // One that was not sent yet is only taken back.
    if (before?._state != _TickState.waiting) {
      final now = before?.row ?? row;
      _all.add(TaskTick._(now, newKey(), to: !isDone(now)));
    }
    unawaited(_run());
  }

  /// Goes on with what an earlier page left: nothing is sent before the person asks for it.
  void takeOver(List<TaskTick<T>> left) {
    _all = [for (final tick in left) TaskTick._left(tick)];
    if (lost == null) _all.firstOrNull?._state = _TickState.lost;
  }

  /// Sends the one that was [lost] again, and then the others.
  void retry() {
    lost
      ?.._state = _TickState.waiting
      .._again = true;
    unawaited(_run());
  }

  /// What a list that is read from now on says itself.
  Set<TaskTick<T>> made() => {
    for (final tick in _all)
      if (tick._state == _TickState.made) tick,
  };

  /// The list was read, and says what was [made] before.
  void wasRead(Set<TaskTick<T>> made) => _all.removeWhere(made.contains);

  /// Another list opens. What was refused was seen, unless it still waits for the last answer.
  void turn() {
    if (!moving) refused = {};
  }

  /// The person has no access any more, the sign-in or the household is another one, or it is too
  /// late to send the one that was [lost]. Nothing more is sent, and a late answer is not said.
  void drop() {
    _all = [];
    refused = {};
    _rest?.cancel();
    _rest = null;
    _tell();
  }

  void _tell() {
    if (!_gone) notifyListeners();
  }

  Future<void> _run() async {
    _rest?.cancel();
    _rest = null;
    _tell();
    if (_sending) return;
    _sending = true;
    while (lost == null) {
      final next = _all
          .where((tick) => tick._state == _TickState.waiting)
          .firstOrNull;
      if (next == null) break;
      await _send(next);
      _tell();
    }
    _sending = false;
    if (_gone || lost != null || _all.isEmpty && refused.isEmpty) return;
    _rest = Timer(rest, () {
      _rest = null;
      _tell();
      unawaited(read());
    });
    _tell();
  }

  Future<void> _send(TaskTick<T> tick) async {
    tick._state = _TickState.sent;
    _tell();
    try {
      tick
        ..row = await send(tick.row, tick.key)
        .._state = _TickState.made;
    } on Object catch (error) {
      final why = refusal(tick.row, error);
      // Dropped meanwhile.
      if (!_all.contains(tick)) return;
      // Sent twice, a refusal can also mean that the first one is still being made.
      final unknown = why == null || tick._again && await unchanged(tick.row);
      if (!_all.contains(tick)) return;
      if (unknown) {
        tick._state = _TickState.lost;
        if (_gone) unseen(tick.row, null);
        return;
      }
      _all.remove(tick);
      if (_gone) return unseen(tick.row, why);
      refused[idOf(tick.row)] = (row: tick.row, why: why);
    }
  }

  @override
  void dispose() {
    // What waits is still sent.
    _gone = true;
    _rest?.cancel();
    super.dispose();
  }
}

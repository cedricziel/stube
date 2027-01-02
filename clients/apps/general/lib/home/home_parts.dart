import 'dart:async';

import 'package:flutter/foundation.dart';

/// What Home shows below the apps, in the order it is meant to have.
enum HomePart {
  /// What is on today.
  today,

  /// The newest photos.
  photos,

  /// The files changed last.
  files,
}

/// The order of Home's parts. Each waits a moment for those before it, and one that comes later
/// goes after what shows, so nothing moves under a finger.
class HomeParts extends ChangeNotifier {
  /// How long a part waits.
  static const hold = Duration(seconds: 1);

  List<HomePart> _shown = const [];
  Set<HomePart> _has = const {};
  final _awaited = <HomePart>{};
  Timer? _timer;

  /// The parts to show, from top to bottom.
  List<HomePart> get shown => _shown;

  /// Home starts to read. With [moving] the page is new to the eye, so parts that came late
  /// the last time go where they belong.
  void begin({bool moving = true}) {
    _timer?.cancel();
    _awaited
      ..clear()
      ..addAll(HomePart.values.where((part) => !_shown.contains(part)));
    _timer = _awaited.isEmpty
        ? null
        : Timer(hold, () {
            _awaited.clear();
            _place();
          });
    _place(sorted: moving);
  }

  /// These parts have something to show. [answered] has been read, whatever came of it.
  void update(Set<HomePart> has, {HomePart? answered}) {
    _has = has;
    _awaited.remove(answered);
    if (_awaited.isEmpty) _timer?.cancel();
    _place();
  }

  void _place({bool sorted = false}) {
    final next = [..._shown.where(_has.contains)];
    for (final part in HomePart.values) {
      if (_has.contains(part) &&
          !next.contains(part) &&
          !HomePart.values.take(part.index).any(_awaited.contains)) {
        next.add(part);
      }
    }
    if (sorted) next.sort((a, b) => a.index - b.index);
    if (listEquals(next, _shown)) return;
    _shown = next;
    notifyListeners();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }
}

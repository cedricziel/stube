// The engine-backed source of an Imports screen that opened before the engine was published
// (review of the cold-start resume): one stable source per publication, every source it made
// closed exactly once, nothing it did not make touched, and nothing after the screen is gone.

import 'package:flutter/foundation.dart' show ValueNotifier;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/imports_live_source.dart';

final class _Src {
  _Src(this.n);

  final int n;
  int closes = 0;
}

void main() {
  late ValueNotifier<Object?> published;
  late List<_Src> made;
  late List<_Src> closed;
  late List<void Function()> later;
  var available = true;

  ImportsLiveSource<_Src> make0({ValueNotifier<Object?>? on}) =>
      ImportsLiveSource<_Src>(
        published: on ?? published,
        make: () {
          if (!available) return null;
          final s = _Src(made.length + 1);
          made.add(s);
          return s;
        },
        close: (s) async {
          s.closes++;
          closed.add(s);
        },
        afterFrame: later.add,
      );

  void frame() {
    final run = [...later];
    later.clear();
    for (final f in run) {
      f();
    }
  }

  setUp(() {
    published = ValueNotifier<Object?>(null);
    made = [];
    closed = [];
    later = [];
    available = true;
  });

  test('before the publication it offers nothing and makes nothing', () {
    final live = make0();

    expect(live.source.value, isNull);
    expect(made, isEmpty);
    live.dispose();
  });

  test('a composition that is already published is taken at once', () {
    published.value = Object();
    final live = make0();

    expect(live.source.value, same(made.single));
    live.dispose();
  });

  test('the publication switches it to one engine-backed source, once', () {
    final live = make0();
    final seen = <_Src?>[];
    live.source.addListener(() => seen.add(live.source.value));

    published.value = Object();

    expect(made, hasLength(1));
    expect(live.source.value, same(made.single));
    expect(seen, [made.single], reason: 'told once');
    expect(closed, isEmpty);
    live.dispose();
  });

  test(
    'another composition replaces it and the old source is closed exactly once',
    () {
      final live = make0();
      published.value = Object();
      final first = live.source.value!;

      published.value = Object();
      expect(live.source.value, isNot(same(first)));
      expect(
        closed,
        isEmpty,
        reason: 'closed after the frame that stops showing it',
      );
      frame();
      frame();

      expect(closed, [first]);
      expect(first.closes, 1);
      live.dispose();
      expect(
        made.where((s) => s.closes != 1),
        isEmpty,
        reason: 'every source closed once',
      );
    },
  );

  test('the publication taken back retires the source, closed once', () {
    final live = make0();
    published.value = Object();
    final first = live.source.value!;

    published.value = null;
    frame();

    expect(live.source.value, isNull);
    expect(first.closes, 1);
    live.dispose();
    expect(first.closes, 1);
  });

  test(
    'a binding that moved (nothing to make) retires the source, closed once',
    () {
      final live = make0();
      published.value = Object();
      final first = live.source.value!;
      available = false;

      published.value = Object();
      frame();

      expect(live.source.value, isNull);
      expect(first.closes, 1);
      live.dispose();
      expect(first.closes, 1);
    },
  );

  test('a screen that was left before the publication takes nothing and closes nothing', () {
    final live = make0();

    live.dispose();
    published.value = Object();

    expect(made, isEmpty);
    expect(closed, isEmpty);
    expect(live.source.value, isNull);
  });

  test('after the screen is left nothing is made, shown or closed twice', () {
    final live = make0();
    published.value = Object();
    final first = live.source.value!;

    live.dispose();
    live.dispose();
    published.value = Object();
    published.value = null;
    frame();

    expect(made, [first]);
    expect(first.closes, 1);
    expect(live.source.value, isNull);
  });

  test('a retired route stops following at once; leaving it closes the source once', () {
    final live = make0();
    published.value = Object();
    final first = live.source.value!;

    live.stop();
    published.value = Object();
    frame();

    expect(made, [first], reason: 'no update after the route was retired');
    expect(live.source.value, same(first));
    expect(first.closes, 0);
    live.dispose();
    live.dispose();
    expect(first.closes, 1);
  });

  test('it closes only what it made', () {
    final borrowed = _Src(0);
    final live = make0();
    published.value = Object();
    published.value = Object();
    frame();
    published.value = null;
    frame();
    live.dispose();

    expect(closed, isNot(contains(borrowed)));
    expect(closed.every(made.contains), isTrue);
    expect(borrowed.closes, 0);
  });

  test('a session with no import offers nothing, whatever happens', () {
    final live = ImportsLiveSource<_Src>(
      published: null,
      make: () => throw StateError('nothing to make'),
      close: (s) async => s.closes++,
      afterFrame: later.add,
    );

    expect(live.source.value, isNull);
    live.dispose();
  });
}

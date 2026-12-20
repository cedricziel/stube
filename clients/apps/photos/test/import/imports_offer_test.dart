// The one listenable the Imports entry listens to (photos-share-import 4.4c): it follows the
// current holder's offer, lets go of a replaced holder's, and never tells anyone twice for the
// same answer.

import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/imports_offer.dart';

/// A holder's offer that counts who listens to it and for how long.
final class _Source extends ValueNotifier<bool> {
  _Source(super.value);

  int added = 0;
  int removed = 0;
  int get live => added - removed;

  @override
  void addListener(VoidCallback listener) {
    added++;
    super.addListener(listener);
  }

  @override
  void removeListener(VoidCallback listener) {
    removed++;
    super.removeListener(listener);
  }
}

void main() {
  late ImportsOffer offer;
  late int told;

  setUp(() {
    offer = ImportsOffer();
    told = 0;
    offer.addListener(() => told++);
  });

  tearDown(() => offer.dispose());

  test('offers nothing until it follows an offer', () {
    expect(offer.value, isFalse);
    offer.follow(null);
    expect(offer.value, isFalse);
    expect(told, 0);
  });

  test('says what the followed offer says, and tells when it changes', () {
    final a = _Source(false);
    offer.follow(a);
    expect(told, 0, reason: 'false to false is not news');

    a.value = true;
    expect(offer.value, isTrue);
    expect(told, 1);

    a.value = false;
    expect(offer.value, isFalse);
    expect(told, 2);
  });

  test('following the same offer again does nothing: one subscription, no '
      'news', () {
    final a = _Source(true);
    offer.follow(a);
    expect(told, 1);
    expect([a.added, a.removed], [1, 0]);

    offer.follow(a);
    offer.follow(a);

    expect([a.added, a.removed], [1, 0], reason: 'not subscribed again');
    expect(told, 1);
  });

  test('a replaced offer is let go of: its subscription is cancelled and its '
      'later changes are not heard', () {
    final a = _Source(true);
    final b = _Source(false);
    offer.follow(a);
    expect(told, 1);

    offer.follow(b);
    expect(a.live, 0, reason: 'no listener left on the old holder\'s offer');
    expect(b.live, 1);
    expect(offer.value, isFalse);
    expect(told, 2, reason: 'true to false is told once');

    a.value = false;
    a.value = true;
    expect(told, 2, reason: 'the old offer no longer speaks for it');
    expect(offer.value, isFalse);

    b.value = true;
    expect(told, 3);
    expect(offer.value, isTrue);
  });

  test('a replacement that says the same is not news; one that differs is', () {
    final a = _Source(true);
    final b = _Source(true);
    offer.follow(a);
    expect(told, 1);

    offer.follow(b);
    expect(told, 1, reason: 'still offered');
    expect(a.live, 0);

    offer.follow(null);
    expect(offer.value, isFalse);
    expect(told, 2);
    expect(b.live, 0);
  });

  test('disposing lets go of the followed offer', () {
    final a = _Source(false);
    offer.follow(a);
    offer.dispose();
    expect(a.live, 0);
    a.value = true;
    offer.follow(_Source(true));
    // A disposed offer ignores both; dispose again in tearDown must not throw.
  });

  testWidgets('a swap made while building is told after the frame, not during '
      'it, and the listener then shows the new answer', (tester) async {
    final a = _Source(true);
    final b = _Source(false);
    offer.follow(a);
    var swap = false;
    late StateSetter rebuild;
    await tester.pumpWidget(
      MaterialApp(
        home: StatefulBuilder(
          builder: (context, setState) {
            rebuild = setState;
            return Column(
              children: [
                ValueListenableBuilder<bool>(
                  valueListenable: offer,
                  builder: (_, shown, _) =>
                      Text(shown ? 'offered' : 'not offered'),
                ),
                Builder(
                  builder: (context) {
                    if (swap) {
                      swap = false;
                      expect(
                        SchedulerBinding.instance.schedulerPhase,
                        SchedulerPhase.persistentCallbacks,
                      );
                      offer.follow(b);
                    }
                    return const SizedBox();
                  },
                ),
              ],
            );
          },
        ),
      ),
    );
    expect(find.text('offered'), findsOneWidget);
    expect(tester.takeException(), isNull);

    swap = true;
    rebuild(() {});
    await tester.pump();
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(find.text('not offered'), findsOneWidget);
    expect(a.live, 0);
    expect(b.live, 1);
  });
}

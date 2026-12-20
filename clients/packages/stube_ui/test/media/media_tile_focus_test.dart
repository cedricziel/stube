// Keyboard and switch focus for the tiles of the shared media grid: opt in, in reading order,
// one semantics node per tile, a visible ring, and Enter doing what a tap does.

import 'dart:ui' show Tristate;

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

Widget app(Widget child) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(body: child),
);

List<StubeMediaSection> items(int count, {bool failed = false}) =>
    <StubeMediaSection>[
      StubeMediaSection(
        title: '',
        items: <StubeMediaItem>[
          for (var i = 0; i < count; i++)
            StubeMediaItem(id: 'p$i', caption: 'Photo $i', failed: failed),
        ],
      ),
    ];

Finder tileOf(String id) => find.byWidgetPredicate(
  (widget) => widget is StubeMediaTile && widget.item.id == id,
);

/// The id of the tile that holds the primary focus, or null.
String? focusedTile() {
  final context = FocusManager.instance.primaryFocus?.context;
  return context?.findAncestorWidgetOfExactType<StubeMediaTile>()?.item.id;
}

/// The ring a tile draws: the tile's own foreground decoration, in the theme's focus colour.
BoxDecoration? ringOf(WidgetTester tester, String id) {
  final containers = tester.widgetList<Container>(
    find.descendant(of: tileOf(id), matching: find.byType(Container)),
  );
  for (final container in containers) {
    final decoration = container.foregroundDecoration;
    if (decoration is BoxDecoration) return decoration;
  }
  return null;
}

Future<void> tab(WidgetTester tester) async {
  await tester.sendKeyEvent(LogicalKeyboardKey.tab);
  await tester.pump();
}

void main() {
  group('opted out, the default', () {
    testWidgets('tiles_take_no_focus_and_tab_goes_past_them', (tester) async {
      await tester.pumpWidget(app(StubeMediaGrid(sections: items(4))));
      await tab(tester);
      expect(focusedTile(), isNull);
      expect(
        find.descendant(
          of: find.byType(StubeMediaTile),
          matching: find.byType(FocusableActionDetector),
        ),
        findsNothing,
      );
    });

    testWidgets('a_tile_is_not_focusable_in_semantics', (tester) async {
      final handle = tester.ensureSemantics();
      await tester.pumpWidget(app(StubeMediaGrid(sections: items(2))));
      final data = tester.getSemantics(tileOf('p0')).getSemanticsData();
      expect(
        data.flagsCollection.isFocused,
        Tristate.none,
        reason: 'not focusable',
      );
      handle.dispose();
    });
  });

  group('opted in', () {
    testWidgets('grid_keys_resize_focused_tiles', (tester) async {
      final opened = <String>[];
      await tester.pumpWidget(
        app(
          StubeMediaGrid(
            sections: items(9),
            focusableTiles: true,
            onOpen: (item) => opened.add(item.id),
          ),
        ),
      );
      double width() => tester.getSize(tileOf('p0')).width;
      final initial = width();
      await tester.sendKeyEvent(LogicalKeyboardKey.minus);
      await tester.pumpAndSettle();
      expect(width(), initial);
      await tab(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.minus);
      await tester.pumpAndSettle();
      expect(width(), lessThan(initial));
      expect(focusedTile(), 'p0');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
      await tester.sendKeyEvent(LogicalKeyboardKey.equal);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
      await tester.pumpAndSettle();
      expect(width(), initial);
      expect(opened, isEmpty);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(opened, ['p0']);
    });

    testWidgets('screen_reader_adjusts_photos_per_row', (tester) async {
      await tester.pumpWidget(
        app(
          StubeMediaGrid(
            sections: items(8),
            focusableTiles: true,
            canOpen: (item) => item.id != 'p1',
            onOpen: (_) => fail('adjusting the grid opened a photo'),
          ),
        ),
      );
      SemanticsNode control() =>
          tester.getSemantics(find.bySemanticsLabel('Photos per row'));
      Future<void> adjust(SemanticsAction action) async {
        tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
          control().id,
          action,
        );
        await tester.pumpAndSettle();
      }

      expect(control().value, '3');
      expect(
        control().getSemanticsData().hasAction(SemanticsAction.decrease),
        isFalse,
      );
      await adjust(SemanticsAction.increase);
      expect(control().value, '5');
      await adjust(SemanticsAction.increase);
      expect(control().value, '7');
      expect(
        control().getSemanticsData().hasAction(SemanticsAction.increase),
        isFalse,
      );
      await adjust(SemanticsAction.decrease);
      expect(control().value, '5');
      expect(find.bySemanticsLabel(RegExp(r'^Photo \d$')), findsNWidgets(8));
      expect(
        tester
            .getSemantics(tileOf('p1'))
            .getSemanticsData()
            .hasAction(SemanticsAction.tap),
        isFalse,
      );
    });

    testWidgets('tab_reaches_the_tiles_in_reading_order', (tester) async {
      await tester.pumpWidget(
        app(StubeMediaGrid(sections: items(5), focusableTiles: true)),
      );
      final order = <String?>[];
      for (var i = 0; i < 5; i++) {
        await tab(tester);
        order.add(focusedTile());
      }
      expect(order, <String?>['p0', 'p1', 'p2', 'p3', 'p4']);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
      await tab(tester);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
      expect(focusedTile(), 'p3', reason: 'and back again');
    });

    testWidgets('a_keyboard_focused_tile_shows_the_ring_and_only_that_tile', (
      tester,
    ) async {
      await tester.pumpWidget(
        app(StubeMediaGrid(sections: items(3), focusableTiles: true)),
      );
      expect(ringOf(tester, 'p0'), isNull, reason: 'nothing focused yet');
      await tab(tester);
      final ring = ringOf(tester, 'p0');
      expect(ring, isNotNull);
      final border = ring!.border! as Border;
      expect(
        border.top.color,
        Theme.of(tester.element(tileOf('p0'))).focusColor,
        reason: 'the theme token',
      );
      expect(border.top.width, greaterThan(0));
      expect(ringOf(tester, 'p1'), isNull);
      await tab(tester);
      expect(ringOf(tester, 'p0'), isNull, reason: 'it moves with the focus');
      expect(ringOf(tester, 'p1'), isNotNull);
    });

    testWidgets('focus_adds_flags_to_the_one_node_and_no_second_node', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await tester.pumpWidget(
        app(
          StubeMediaGrid(
            sections: items(2),
            focusableTiles: true,
            canOpen: (item) => item.id == 'p0',
            onOpen: (_) {},
          ),
        ),
      );
      final labelled = find.bySemanticsLabel(RegExp(r'^Photo \d$'));
      expect(labelled, findsNWidgets(2), reason: 'one node per tile');
      await tab(tester);
      expect(labelled, findsNWidgets(2), reason: 'focus adds no node');

      final open = tester.getSemantics(tileOf('p0'));
      expect(open.childrenCount, 0);
      final openData = open.getSemanticsData();
      expect(openData.flagsCollection.isFocused, Tristate.isTrue);
      expect(openData.flagsCollection.isButton, isTrue, reason: 'as before');

      final closed = tester.getSemantics(tileOf('p1')).getSemanticsData();
      expect(closed.flagsCollection.isFocused, Tristate.isFalse);
      expect(
        closed.flagsCollection.isButton,
        isFalse,
        reason: 'a tile that cannot open does not announce itself as a button',
      );
      expect(closed.hasAction(SemanticsAction.tap), isFalse);
      handle.dispose();
    });

    testWidgets(
      'enter_does_what_a_tap_does_and_nothing_where_a_tap_does_nothing',
      (tester) async {
        final opened = <String>[];
        final retried = <String>[];
        final selected = <String>[];
        await tester.pumpWidget(
          app(
            StubeMediaGrid(
              sections: <StubeMediaSection>[
                StubeMediaSection(
                  title: '',
                  items: const <StubeMediaItem>[
                    StubeMediaItem(id: 'open', caption: 'Open'),
                    StubeMediaItem(id: 'still', caption: 'Still', video: true),
                    StubeMediaItem(
                      id: 'broken',
                      caption: 'Broken',
                      video: true,
                      failed: true,
                    ),
                  ],
                ),
              ],
              focusableTiles: true,
              canOpen: (item) => item.id == 'open',
              onOpen: (item) => opened.add(item.id),
              onRetry: (item) => retried.add(item.id),
              onTap: (item) => selected.add(item.id),
            ),
          ),
        );
        await tab(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tab(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.sendKeyEvent(LogicalKeyboardKey.space);
        expect(opened, <String>['open']);
        expect(retried, isEmpty, reason: 'a healthy tile that cannot open');
        await tab(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        expect(retried, <String>['broken'], reason: 'its own retry');
        expect(opened, <String>['open']);
        expect(selected, isEmpty);
      },
    );

    testWidgets('in_selection_mode_enter_selects_like_a_tap', (tester) async {
      final selected = <String>[];
      await tester.pumpWidget(
        app(
          StubeMediaGrid(
            sections: items(2),
            focusableTiles: true,
            selectionMode: true,
            onTap: (item) => selected.add(item.id),
          ),
        ),
      );
      await tab(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(selected, <String>['p0']);
    });

    testWidgets(
      'a_focused_tile_that_goes_away_leaves_no_focus_on_a_stale_node',
      (tester) async {
        await tester.pumpWidget(
          app(StubeMediaGrid(sections: items(3), focusableTiles: true)),
        );
        await tab(tester);
        expect(focusedTile(), 'p0');
        await tester.pumpWidget(
          app(
            StubeMediaGrid(
              sections: <StubeMediaSection>[
                StubeMediaSection(
                  title: '',
                  items: const <StubeMediaItem>[
                    StubeMediaItem(id: 'q0', caption: 'Other 0'),
                  ],
                ),
              ],
              focusableTiles: true,
            ),
          ),
        );
        await tester.pump();
        expect(focusedTile(), isNull);
        expect(tileOf('p0'), findsNothing);
      },
    );

    testWidgets(
      'a_tile_that_stays_keeps_its_focus_when_the_items_around_it_change',
      (tester) async {
        await tester.pumpWidget(
          app(StubeMediaGrid(sections: items(3), focusableTiles: true)),
        );
        await tab(tester);
        await tab(tester);
        expect(focusedTile(), 'p1');
        await tester.pumpWidget(
          app(StubeMediaGrid(sections: items(5), focusableTiles: true)),
        );
        expect(focusedTile(), 'p1');
      },
    );
  });
}

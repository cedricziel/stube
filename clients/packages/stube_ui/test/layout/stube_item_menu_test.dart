import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  late List<String> said;
  late FocusNode item;

  setUp(() {
    said = [];
    item = FocusNode();
    addTearDown(item.dispose);
  });

  Future<void> open(
    WidgetTester tester, {
    bool hold = true,
    bool offers = true,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: Scaffold(
        body: Center(
          child: StubeItemMenu(
            label: 'Actions for Summer',
            hold: hold,
            actions: () => [
              if (offers) ...[
                StubeMenuAction(
                  label: 'Share',
                  onSelected: () => said.add('share'),
                ),
                StubeMenuAction(
                  label: 'Leave',
                  destructive: true,
                  onSelected: () => said.add('leave'),
                ),
              ],
            ],
            child: InkWell(
              focusNode: item,
              onTap: () => said.add('open'),
              onLongPress: hold ? null : () => said.add('select'),
              child: const Text('Summer'),
            ),
          ),
        ),
      ),
    ),
  );

  Future<void> rightClick(WidgetTester tester) async {
    await tester.tap(find.text('Summer'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
  }

  testWidgets('a right click opens the actions and runs one', (tester) async {
    await open(tester);

    await rightClick(tester);
    expect(find.text('Leave'), findsOneWidget);
    await tester.tap(find.text('Share'));
    await tester.pumpAndSettle();

    expect(said, ['share']);
    expect(find.text('Leave'), findsNothing);
  });

  testWidgets('the menu opens at the pointer', (tester) async {
    await open(tester);

    final at = tester.getCenter(find.text('Summer'));
    await rightClick(tester);

    final menu = tester.getTopLeft(find.widgetWithText(InkWell, 'Share'));
    expect((menu.dx - at.dx).abs(), lessThan(24));
    expect((menu.dy - at.dy).abs(), lessThan(24));
  });

  for (final (name, press) in [
    (
      'Shift and F10',
      (WidgetTester tester) async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.f10);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      },
    ),
    (
      'the menu key',
      (WidgetTester tester) =>
          tester.sendKeyEvent(LogicalKeyboardKey.contextMenu),
    ),
  ]) {
    testWidgets('$name opens the menu on its first action, and Escape goes '
        'back to the item', (tester) async {
      await open(tester);
      item.requestFocus();
      await tester.pump();

      await press(tester);
      await tester.pumpAndSettle();
      expect(
        Focus.of(tester.element(find.text('Share'))).hasPrimaryFocus,
        isTrue,
      );

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.text('Share'), findsNothing);
      expect(item.hasPrimaryFocus, isTrue);
      expect(said, isEmpty);
    });
  }

  testWidgets('the arrow keys walk the actions and Enter runs one', (
    tester,
  ) async {
    await open(tester);
    await rightClick(tester);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(said, ['leave']);
    expect(item.hasPrimaryFocus, isTrue);
  });

  testWidgets('press and hold opens it, and a tap still opens the item', (
    tester,
  ) async {
    await open(tester);

    await tester.longPress(find.text('Summer'));
    await tester.pumpAndSettle();
    expect(find.text('Share'), findsOneWidget);
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Summer'));

    expect(said, ['open']);
  });

  testWidgets('without hold, press and hold is left to the item', (
    tester,
  ) async {
    await open(tester, hold: false);

    await tester.longPress(find.text('Summer'));
    await tester.pumpAndSettle();

    expect(said, ['select']);
    expect(find.text('Share'), findsNothing);
  });

  testWidgets('with nothing to offer no menu opens', (tester) async {
    await open(tester, offers: false);

    await rightClick(tester);

    expect(find.byType(PopupMenuItem<VoidCallback>), findsNothing);
  });

  testWidgets('a screen reader hears each action on the item itself', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await open(tester);

    final data = tester.getSemantics(find.text('Summer')).getSemanticsData();
    final names = [
      for (final id in data.customSemanticsActionIds ?? const <int>[])
        CustomSemanticsAction.getAction(id)?.label,
    ];
    expect(names, unorderedEquals(['Share', 'Leave']));
    handle.dispose();
  });

  testWidgets('an action that takes something away stands apart in the '
      'danger colour', (tester) async {
    await open(tester);

    await rightClick(tester);

    expect(find.byType(PopupMenuDivider), findsOneWidget);
    final style = DefaultTextStyle.of(tester.element(find.text('Leave'))).style;
    expect(style.color, StubeTheme.light().colorScheme.error);
  });
}

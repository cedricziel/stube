import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

const _lead =
    'Enter the address of your Stube server. Your photos stay on it, and nothing '
    'leaves your home network unless you choose to share it.';

void main() {
  Future<void> pumpPage(
    WidgetTester tester, {
    bool dark = false,
    int paragraphs = 3,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: dark ? StubeTheme.dark() : StubeTheme.light(),
      home: Scaffold(
        body: StubeActionPage(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Heading', style: const TextStyle()),
              for (var i = 0; i < paragraphs; i++) const Text(_lead),
              const Text('End'),
              const SizedBox(
                key: ValueKey('fill'),
                width: double.infinity,
                height: 4,
              ),
            ],
          ),
          actions: <Widget>[
            FilledButton(onPressed: () {}, child: const Text('Main')),
            TextButton(onPressed: () {}, child: const Text('Quiet')),
          ],
        ),
      ),
    ),
  );

  /// A phone [width] by [height] dp whose keyboard covers [keyboard] dp of the bottom.
  void phone(
    WidgetTester tester, {
    double width = 320,
    double height = 640,
    double keyboard = 0,
    double textScale = 1,
  }) {
    tester.view.physicalSize = Size(width, height);
    tester.view.devicePixelRatio = 1;
    tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  StubeTokens tokens(WidgetTester tester) =>
      Theme.of(tester.element(find.byType(StubeActionPage)))
          .extension<StubeTokens>()!;

  for (final dark in [false, true]) {
    for (final scale in [1.0, 2.0]) {
      testWidgets(
        'fits_320dp_${dark ? 'dark' : 'light'}_at_${scale.toInt()}x_with_both_actions_in_reach',
        (tester) async {
          phone(tester, textScale: scale);
          await pumpPage(tester, dark: dark);

          expect(tester.takeException(), isNull, reason: 'no overflow');
          for (final label in ['Main', 'Quiet']) {
            await tester.ensureVisible(find.text(label));
            await tester.pump();
            final rect = tester.getRect(find.text(label));
            expect(rect.left, greaterThanOrEqualTo(0));
            expect(rect.right, lessThanOrEqualTo(320));
            expect(rect.bottom, lessThanOrEqualTo(640));
          }
        },
      );
    }
  }

  testWidgets('at_large_text_the_actions_follow_a_long_body', (tester) async {
    phone(tester, textScale: 2);
    await pumpPage(tester);

    expect(find.byType(SingleChildScrollView), findsOneWidget);
    expect(
      tester.getRect(find.text('Main')).top,
      greaterThan(tester.getRect(find.text('End')).bottom),
    );
  });

  testWidgets('at_large_text_a_short_page_keeps_the_actions_at_the_bottom', (
    tester,
  ) async {
    phone(tester, height: 1200, textScale: 2);
    await pumpPage(tester, paragraphs: 0);

    expect(tester.getRect(find.text('Quiet')).bottom, greaterThan(1100));
  });

  testWidgets('a_field_keeps_its_state_while_the_keyboard_comes_and_goes', (
    tester,
  ) async {
    phone(tester, textScale: 2);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: StubeActionPage(
            body: const Column(children: <Widget>[Text(_lead), TextField()]),
            actions: <Widget>[
              FilledButton(onPressed: () {}, child: const Text('Main')),
              TextButton(onPressed: () {}, child: const Text('Quiet')),
            ],
          ),
        ),
      ),
    );
    final field = find.byType(EditableText);
    await tester.ensureVisible(field);
    await tester.pumpAndSettle();
    await tester.tap(field);
    await tester.enterText(field, 'home');
    final state = tester.state<EditableTextState>(field);

    for (final keyboard in [300.0, 0.0]) {
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
      await tester.pumpAndSettle();

      expect(tester.state<EditableTextState>(field), same(state));
      expect(state.textEditingValue.text, 'home');
      expect(state.widget.focusNode.hasFocus, isTrue);
      expect(tester.testTextInput.hasAnyClients, isTrue);
      if (keyboard > 0) {
        // Pinned over the keyboard, although the page was built without one.
        expect(
          tester.getRect(find.widgetWithText(TextButton, 'Quiet')).bottom,
          lessThanOrEqualTo(640 - keyboard),
        );
      }
      expect(tester.getRect(field).top, greaterThanOrEqualTo(0));
      expect(
        tester.getRect(field).bottom,
        lessThanOrEqualTo(640 - keyboard),
        reason: 'what is typed stays above the keyboard',
      );
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('only_the_body_is_attached_to_the_primary_scroll_controller', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    phone(tester);
    await pumpPage(tester, paragraphs: 8);

    final controller = PrimaryScrollController.of(
      tester.element(find.byType(StubeActionPage)),
    );
    expect(controller.positions, hasLength(1));
  });

  testWidgets('actions_stay_above_the_keyboard_and_the_body_scrolls', (
    tester,
  ) async {
    phone(tester, keyboard: 300, textScale: 2);
    await pumpPage(tester, paragraphs: 8);

    expect(tester.takeException(), isNull);
    for (final button in [
      find.widgetWithText(FilledButton, 'Main'),
      find.widgetWithText(TextButton, 'Quiet'),
    ]) {
      expect(tester.getRect(button).bottom, lessThanOrEqualTo(640 - 300));
      expect(tester.getRect(button).top, greaterThanOrEqualTo(0));
    }
    final last = find.text('End');
    expect(tester.getRect(last).bottom, greaterThan(640 - 300));
    await tester.ensureVisible(last);
    await tester.pump();
    expect(tester.getRect(last).bottom, lessThanOrEqualTo(640 - 300));
  });

  testWidgets('actions_are_as_wide_as_the_column_large_and_a_48dp_target', (
    tester,
  ) async {
    phone(tester);
    await pumpPage(tester);
    final t = tokens(tester);

    for (final button in [
      find.widgetWithText(FilledButton, 'Main'),
      find.widgetWithText(TextButton, 'Quiet'),
    ]) {
      expect(tester.getSize(button).width, 320 - 2 * t.space6);
      final visible = find.descendant(
        of: button,
        matching: find.byType(Material),
      );
      expect(
        tester.getSize(visible.first).height,
        greaterThanOrEqualTo(t.controlLg),
        reason: 'the button itself is a large control',
      );
      expect(
        tester.getSize(button).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
        reason: 'and its tap target is at least 48 dp',
      );
    }

    phone(tester, width: 900, height: 700);
    await tester.pump();
    expect(
      tester.getSize(find.widgetWithText(FilledButton, 'Main')).width,
      t.breakpointCompact,
    );
    expect(
      tester.getSize(find.byKey(const ValueKey('fill'))).width,
      t.breakpointCompact,
      reason: 'the body column is no wider either',
    );
  });

  testWidgets(
    'many_actions_below_large_text_scroll_in_a_region_of_at_most_half_the_page',
    (tester) async {
      phone(tester, textScale: 1.4);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: StubeActionPage(
              body: const Text('Body'),
              actions: <Widget>[
                FilledButton(onPressed: () {}, child: const Text('Main')),
                for (var i = 0; i < 5; i++)
                  TextButton(
                    onPressed: () {},
                    child: Text('Open someone on https://home.example.org $i'),
                  ),
              ],
            ),
          ),
        ),
      );

      expect(tester.takeException(), isNull, reason: 'no overflow');
      final page = tester.getSize(find.byType(StubeActionPage)).height;
      final scrolls = find.descendant(
        of: find.byType(StubeActionPage),
        matching: find.byType(SingleChildScrollView),
      );
      final body = scrolls.first;
      final region = scrolls.last;
      expect(
        tester.getSize(region).height,
        lessThanOrEqualTo(page / 2),
        reason: 'the action region never takes more than half the page',
      );
      expect(
        tester.getSize(body).height,
        greaterThanOrEqualTo(page / 2 - 1),
        reason: 'and the body keeps the other half',
      );
      final position = tester
          .state<ScrollableState>(
            find.descendant(of: region, matching: find.byType(Scrollable)),
          )
          .position;
      expect(position.maxScrollExtent, greaterThan(0), reason: 'it scrolls');

      final last = find.textContaining('example.org 4');
      await tester.ensureVisible(last);
      await tester.pump();
      expect(tester.getRect(last).bottom, lessThanOrEqualTo(640));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a_theme_with_its_own_button_size_cannot_shrink_the_actions', (
    tester,
  ) async {
    phone(tester);
    final base = StubeTheme.light();
    final shrunk = ButtonStyle(
      minimumSize: const WidgetStatePropertyAll(Size(0, 20)),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      foregroundColor: WidgetStatePropertyAll(base.colorScheme.tertiary),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: base.copyWith(
          filledButtonTheme: FilledButtonThemeData(style: shrunk),
          textButtonTheme: TextButtonThemeData(style: shrunk),
        ),
        home: Scaffold(
          body: StubeActionPage(
            body: const Text('Body'),
            actions: <Widget>[
              FilledButton(onPressed: () {}, child: const Text('Main')),
              TextButton(onPressed: () {}, child: const Text('Quiet')),
            ],
          ),
        ),
      ),
    );
    final t = tokens(tester);

    for (final (button, label) in [
      (find.widgetWithText(FilledButton, 'Main'), 'Main'),
      (find.widgetWithText(TextButton, 'Quiet'), 'Quiet'),
    ]) {
      expect(
        tester
            .getSize(
              find
                  .descendant(of: button, matching: find.byType(Material))
                  .first,
            )
            .height,
        greaterThanOrEqualTo(t.controlLg),
        reason: 'the page sets the size, not the theme',
      );
      expect(
        tester.getSize(button).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
        reason: 'with its tap area',
      );
      expect(tester.getSize(button).width, 320 - 2 * t.space6);
      expect(
        DefaultTextStyle.of(tester.element(find.text(label))).style.color,
        base.colorScheme.tertiary,
        reason: 'the theme still supplies everything but the size',
      );
    }
  });
}

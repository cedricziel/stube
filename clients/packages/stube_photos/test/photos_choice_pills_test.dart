import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/src/photos_choice_pills.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  const names = ['All of my own', 'Shared', 'Hidden'];

  Future<void> show(
    WidgetTester tester, {
    String selected = 'Mine',
    ScrollController? page,
    double textScale = 1,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 568);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    var chosen = selected;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: ListView(
            controller: page,
            children: [
              const SizedBox(height: 100),
              StatefulBuilder(
                builder: (context, setState) => PhotosChoicePills<String>(
                  choices: names,
                  selected: chosen,
                  label: (name) => name,
                  onSelected: (name) => setState(() => chosen = name),
                ),
              ),
              const SizedBox(height: 1000),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  void expectInView(WidgetTester tester, String name) {
    final pill = tester.getRect(find.widgetWithText(ChoiceChip, name));
    expect(pill.left, greaterThanOrEqualTo(0), reason: name);
    expect(pill.right, lessThanOrEqualTo(320), reason: name);
  }

  testWidgets('large_text_wraps_every_pill_into_view', (tester) async {
    await show(tester, textScale: 2);

    for (final name in names) {
      expectInView(tester, name);
    }
  });

  testWidgets('the_chosen_pill_is_in_view_when_the_text_gets_smaller', (
    tester,
  ) async {
    await show(tester, selected: 'Hidden', textScale: 2);

    tester.platformDispatcher.textScaleFactorTestValue = 1;
    await tester.pumpAndSettle();

    expectInView(tester, 'Hidden');
  });

  testWidgets('a_chosen_pill_is_scrolled_fully_into_view', (tester) async {
    await show(tester);
    final second = find.widgetWithText(ChoiceChip, 'Shared');
    expect(tester.getRect(second).right, greaterThan(320));

    await tester.tapAt(tester.getRect(second).centerLeft + const Offset(24, 0));
    await tester.pumpAndSettle();

    expectInView(tester, 'Shared');
  });

  testWidgets('a_pill_chosen_from_the_start_is_in_view', (tester) async {
    await show(tester, selected: 'Hidden');

    expectInView(tester, 'Hidden');
  });

  testWidgets('scrolling_the_pills_leaves_the_page_where_it_is', (
    tester,
  ) async {
    final page = ScrollController();
    addTearDown(page.dispose);
    await show(tester, page: page);
    page.jumpTo(40);
    await tester.pump();
    final second = find.widgetWithText(ChoiceChip, 'Shared');

    await tester.tapAt(tester.getRect(second).centerLeft + const Offset(24, 0));
    await tester.pumpAndSettle();

    expect(page.offset, 40);
  });
}

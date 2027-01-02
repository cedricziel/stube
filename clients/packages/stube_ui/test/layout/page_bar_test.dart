import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

const _labels = ['Share', 'Edit', 'Favourites', 'Refresh'];

Future<List<String>> _show(
  WidgetTester tester, {
  required double width,
  double textScale = 1,
  bool favourites = false,
  VoidCallback? onBack,
}) async {
  tester.view.physicalSize = Size(width, 600);
  tester.view.devicePixelRatio = 1;
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final ran = <String>[];
  await tester.pumpWidget(
    app(
      Scaffold(
        appBar: StubePageBar(
          title: 'A summer by the lake with everyone from the family',
          subtitle: '12 items',
          backLabel: 'Back to Albums',
          onBack: onBack,
          actions: [
            for (final label in _labels)
              StubeBarAction(
                label: label,
                icon: const Icon(Icons.circle_outlined),
                selectedIcon: const Icon(Icons.circle),
                selected: label == 'Favourites' ? favourites : null,
                onPressed: label == 'Refresh' ? null : () => ran.add(label),
              ),
          ],
        ),
      ),
    ),
  );
  return ran;
}

void main() {
  testWidgets('page_bar_shows_every_action_that_fits', (tester) async {
    await _show(tester, width: 600);
    for (final label in _labels) {
      expect(find.byTooltip(label), findsOneWidget);
    }
    expect(find.byTooltip('More actions'), findsNothing);
  });

  testWidgets('page_bar_moves_the_last_actions_into_the_menu', (tester) async {
    final ran = await _show(tester, width: 320);
    expect(find.byTooltip('Share'), findsOneWidget);
    expect(find.byTooltip('Favourites'), findsNothing);
    final title = tester.getSize(find.textContaining('A summer by the lake'));
    expect(title.width, greaterThanOrEqualTo(140));

    await tester.tap(find.byTooltip('More actions'));
    await tester.pumpAndSettle();
    final off = tester.widget<PopupMenuItem<VoidCallback>>(
      find.widgetWithText(PopupMenuItem<VoidCallback>, 'Refresh'),
    );
    expect(off.enabled, isFalse);
    await tester.tap(find.text('Favourites'));
    await tester.pumpAndSettle();
    expect(ran, ['Favourites']);
  });

  testWidgets('page_bar_keeps_a_rare_action_in_the_menu', (tester) async {
    await tester.pumpWidget(
      app(
        Scaffold(
          appBar: StubePageBar(
            title: 'Hillside',
            backLabel: 'Back',
            onBack: () {},
            actions: [
              for (final label in ['Refresh', 'Leave'])
                StubeBarAction(
                  label: label,
                  icon: const Icon(Icons.circle),
                  menuOnly: label == 'Leave',
                  onPressed: () {},
                ),
            ],
          ),
        ),
      ),
    );
    expect(find.byTooltip('Refresh'), findsOneWidget);
    expect(find.byTooltip('Leave'), findsNothing);
    await tester.tap(find.byTooltip('More actions'));
    await tester.pumpAndSettle();
    expect(find.text('Leave'), findsOneWidget);
    expect(find.text('Refresh'), findsNothing);
  });

  testWidgets('page_bar_grows_for_a_long_title_in_large_text', (tester) async {
    await _show(tester, width: 320, textScale: 3);
    expect(tester.takeException(), isNull);
    expect(
      tester.getSize(find.byType(AppBar)).height,
      greaterThan(kToolbarHeight),
    );
    expect(find.text('12 items'), findsOneWidget);
  });

  testWidgets('bar_title_that_stays_whole_gets_smaller', (tester) async {
    Future<double> widthOf({required bool whole}) async {
      await tester.pumpWidget(
        app(
          Center(
            child: SizedBox(
              width: 60,
              child: StubeBarTitle(
                title: 'Apr 5, 2026',
                titleLabel: 'Sunday, April 5, 2026',
                subtitle: '12:00',
                whole: whole,
              ),
            ),
          ),
        ),
      );
      return tester.getSize(find.text('Apr 5, 2026')).width;
    }

    expect(await widthOf(whole: false), 60, reason: 'cut');
    expect(await widthOf(whole: true), greaterThan(60), reason: 'scaled');
    final shown = tester.getRect(find.text('Apr 5, 2026'));
    expect(shown.width, lessThanOrEqualTo(60.1));
    expect(find.bySemanticsLabel('Sunday, April 5, 2026'), findsOneWidget);
  });

  testWidgets('page_bar_back_arrow_says_where_it_leads', (tester) async {
    var left = 0;
    await _show(tester, width: 400, onBack: () => left++);
    await tester.tap(find.byTooltip('Back to Albums'));
    expect(left, 1);

    await _show(tester, width: 400);
    final arrow = tester.widget<IconButton>(
      find.ancestor(
        of: find.byWidgetPredicate(
          (w) => w is StubeIcon && w.name == 'chevron-left',
        ),
        matching: find.byType(IconButton),
      ),
    );
    expect(arrow.onPressed, isNull);
  });

  testWidgets('page_bar_shows_a_selected_action', (tester) async {
    await _show(tester, width: 600, favourites: true);
    expect(find.byIcon(Icons.circle), findsOneWidget);
  });
}

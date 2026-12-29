import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  var ran = <String>[];

  List<StubeSelectionAction> actions() => [
    for (final (label, visible, short) in const [
      ('Share', 'Share', 'Share'),
      ('Add to album', 'Add to album', 'Add'),
      ('Remove from album', 'Remove', 'Remove'),
      ('Save ZIP to Files', 'Save ZIP', 'ZIP'),
    ])
      StubeSelectionAction(
        label: label,
        visibleLabel: visible,
        shortLabel: short,
        icon: Icons.star,
        onPressed: () => ran.add(label),
      ),
  ];

  Future<void> pump(WidgetTester tester, double width, double scale) async {
    ran = [];
    tester.view.physicalSize = Size(width, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(scale)),
          child: child!,
        ),
        home: Scaffold(
          bottomNavigationBar: StubeSelectionActions(actions: actions()),
        ),
      ),
    );
  }

  for (final (width, scale) in [(320.0, 1.0), (320.0, 2.0), (393.0, 2.0)]) {
    testWidgets('one_row_at_${width.round()}_and_${scale.round()}x', (
      tester,
    ) async {
      await pump(tester, width, scale);
      expect(tester.takeException(), isNull);
      final tops = {
        for (final element in find.byType(Icon).evaluate())
          tester.getTopLeft(find.byElementPredicate((e) => e == element)).dy,
      };
      expect(tops, hasLength(1));
      // What the row cannot hold is under More, and all of it still works.
      if (find.text('More').evaluate().isNotEmpty) {
        await tester.tap(find.text('More'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Save ZIP to Files'));
      } else {
        expect(scale, 1.0);
        await tester.tap(find.text('ZIP'));
      }
      await tester.pumpAndSettle();
      expect(ran, ['Save ZIP to Files']);
    });
  }

  testWidgets('short_words_keep_their_full_names', (tester) async {
    final semantics = tester.ensureSemantics();
    await pump(tester, 393, 2);
    expect(find.text('Add to album'), findsNothing);
    expect(find.bySemanticsLabel('Add to album'), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('the_frame_gives_its_bars_to_a_selecting_page', (tester) async {
    tester.view.physicalSize = const Size(393, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    var selecting = false;
    late StateSetter set;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeScaffold(
          onSelected: (_) {},
          destinations: [
            StubeDestination(
              label: 'Library',
              title: 'Library',
              icon: 'photos',
              page: StatefulBuilder(
                builder: (context, setState) {
                  set = setState;
                  return selecting
                      ? StubeSelectionBar(
                          label: '2 selected',
                          onClose: () => setState(() => selecting = false),
                        )
                      : const Text('photos');
                },
              ),
            ),
            const StubeDestination(
              label: 'Albums',
              icon: 'album',
              page: Text('albums'),
            ),
          ],
        ),
      ),
    );
    expect(find.byType(NavigationBar), findsOneWidget);
    set(() => selecting = true);
    await tester.pumpAndSettle();
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.byType(AppBar), findsOneWidget);
    await tester.tap(find.byTooltip('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('photos'), findsOneWidget);
  });
}

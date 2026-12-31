import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

List<StubeDestination> destinations(int count) => <StubeDestination>[
  for (var i = 0; i < count; i++)
    StubeDestination(label: 'App $i', icon: 'grid', page: Text('Page $i')),
];

void main() {
  keepAliveTests();
  testWidgets('scaffold_shows_more_after_four_destinations', (tester) async {
    // A phone: narrower than the rail's breakpoint.
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final chosen = <int>[];
    var current = 0;
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) => StubeScaffold(
            destinations: destinations(6),
            current: current,
            onSelected: (index) {
              chosen.add(index);
              setState(() => current = index);
            },
          ),
        ),
      ),
    );

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('More'), findsOneWidget);
    expect(find.text('App 0'), findsOneWidget);
    expect(find.text('App 2'), findsOneWidget);
    // The fourth slot is "More"; the rest live behind it.
    expect(find.text('App 3'), findsNothing);
    expect(find.text('App 5'), findsNothing);

    await tester.tap(find.text('More'));
    await tester.pumpAndSettle();

    expect(find.text('All apps'), findsOneWidget);
    await tester.tap(find.text('App 4'));
    await tester.pumpAndSettle();

    expect(chosen, <int>[4]);
    expect(find.text('Page 4'), findsOneWidget);
  });

  testWidgets('a count behind More shows on More and in its list', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final semantics = tester.ensureSemantics();
    final count = ValueNotifier(0);
    addTearDown(count.dispose);
    await tester.pumpWidget(
      app(
        StubeScaffold(
          current: 0,
          onSelected: (_) {},
          destinations: [
            ...destinations(4),
            StubeDestination(
              label: 'Photos',
              icon: 'photos',
              page: const SizedBox.shrink(),
              newCount: count,
            ),
          ],
        ),
      ),
    );
    expect(find.byType(Badge), findsNothing);
    count.value = 2;
    await tester.pump();
    expect(find.bySemanticsLabel(RegExp('2 new')), findsOneWidget);
    await tester.tap(find.text('More'));
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.widgetWithText(ListTile, 'Photos'),
        matching: find.text('2'),
      ),
      findsOneWidget,
    );
    semantics.dispose();
  });

  testWidgets('scaffold_gives_its_bar_up_without_remounting_the_page', (
    tester,
  ) async {
    final page = GlobalKey();
    Widget scaffold({required bool showBar}) => app(
      StubeScaffold(
        showBar: showBar,
        onSelected: (_) {},
        destinations: [
          StubeDestination(
            label: 'Albums',
            icon: 'grid',
            page: SizedBox.expand(key: page),
          ),
          ...destinations(1),
        ],
      ),
    );
    await tester.pumpWidget(scaffold(showBar: true));
    expect(find.byType(AppBar), findsOneWidget);
    final before = page.currentContext;

    await tester.pumpWidget(scaffold(showBar: false));
    expect(find.byType(AppBar), findsNothing);
    expect(page.currentContext, same(before));
    expect(tester.getTopLeft(find.byKey(page)).dy, 0);
  });

  testWidgets('the_bar_follows_the_scrolling_of_its_own_destination', (
    tester,
  ) async {
    var current = 0;
    Widget page(int index) => TickerMode(
      enabled: index == current,
      child: ListView(
        key: ValueKey<int>(index),
        children: const [SizedBox(height: 3000)],
      ),
    );
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) {
            final pages = IndexedStack(
              key: const ValueKey<String>('pages'),
              index: current,
              children: [page(0), page(1)],
            );
            return StubeScaffold(
              current: current,
              onSelected: (index) => setState(() => current = index),
              destinations: [
                StubeDestination(label: 'Library', icon: 'photos', page: pages),
                StubeDestination(label: 'Albums', icon: 'folder', page: pages),
              ],
            );
          },
        ),
      ),
    );
    double bar() => tester
        .widget<Material>(
          find
              .descendant(
                of: find.byType(AppBar),
                matching: find.byType(Material),
              )
              .first,
        )
        .elevation;
    Future<void> open(String label) async {
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
    }

    final atTop = bar();
    await open('Albums');
    await tester.drag(find.byType(ListView), const Offset(0, -300));
    await tester.pumpAndSettle();
    final scrolled = bar();
    expect(scrolled, isNot(atTop));

    await open('Library');
    expect(bar(), atTop);
    await open('Albums');
    expect(bar(), scrolled);
    await tester.drag(find.byType(ListView), const Offset(0, 600));
    await tester.pumpAndSettle();
    expect(bar(), atTop);
  });

  testWidgets('scaffold_shows_every_destination_up_to_four', (tester) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(StubeScaffold(destinations: destinations(4), onSelected: (_) {})),
    );

    expect(find.text('More'), findsNothing);
    expect(find.text('App 3'), findsOneWidget);
  });

  testWidgets('scaffold_uses_rail_above_600dp', (tester) async {
    tester.view.physicalSize = const Size(800, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(
      app(StubeScaffold(destinations: destinations(3), onSelected: (_) {})),
    );

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.text('App 2'), findsOneWidget);

    tester.view.physicalSize = const Size(400, 800);
    await tester.pumpWidget(
      app(StubeScaffold(destinations: destinations(3), onSelected: (_) {})),
    );

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.byType(NavigationRail), findsNothing);
  });
  for (final scale in [1.0, 2.0]) {
    testWidgets('scaffold_shows_the_subtitle_while_it_has_a_value_at_$scale', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 700);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final subtitle = ValueNotifier<String?>(null);
      addTearDown(subtitle.dispose);
      await tester.pumpWidget(
        MediaQuery(
          data: MediaQueryData(textScaler: TextScaler.linear(scale)),
          child: MaterialApp(
            theme: StubeTheme.light(),
            home: StubeScaffold(
              onSelected: (_) {},
              current: 0,
              destinations: <StubeDestination>[
                StubeDestination(
                  label: 'Library',
                  title: 'Library',
                  subtitle: subtitle,
                  icon: 'photos',
                  page: const Text('Page 0'),
                ),
                const StubeDestination(
                  label: 'Albums',
                  icon: 'folder',
                  page: Text('Page 1'),
                ),
              ],
            ),
          ),
        ),
      );
      final bar = find.byType(AppBar);
      Finder inBar(String text) =>
          find.descendant(of: bar, matching: find.text(text));
      final height = tester.getSize(bar).height;
      expect(inBar('Library'), findsOneWidget);

      subtitle.value = 'September 2026';
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(tester.getSize(bar).height, height);
      expect(inBar('Library'), findsOneWidget);
      final shown = tester.getRect(inBar('September 2026'));
      expect(shown.top, greaterThan(tester.getRect(inBar('Library')).top));
      expect(tester.getRect(bar).contains(shown.topLeft), isTrue);
      expect(shown.bottom, lessThanOrEqualTo(tester.getRect(bar).bottom));

      subtitle.value = null;
      await tester.pump();
      expect(inBar('September 2026'), findsNothing);
    });
  }
  for (final (name, theme) in <(String, ThemeData)>[
    ('day', StubeTheme.light()),
    ('evening', StubeTheme.dark()),
  ]) {
    testWidgets('scaffold_shows_the_current_destination_title_in_$name', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(400, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final semantics = tester.ensureSemantics();
      var current = 0;
      await tester.pumpWidget(
        MaterialApp(
          theme: theme,
          home: StatefulBuilder(
            builder: (context, setState) => StubeScaffold(
              current: current,
              onSelected: (index) => setState(() => current = index),
              destinations: const <StubeDestination>[
                StubeDestination(
                  label: 'Library',
                  title: 'Library',
                  icon: 'photos',
                  page: Text('Page 0'),
                ),
                StubeDestination(
                  label: 'Albums',
                  icon: 'folder',
                  page: Text('Page 1'),
                ),
              ],
              actions: const <Widget>[Icon(Icons.circle)],
            ),
          ),
        ),
      );

      final bar = find.byType(AppBar);
      final title = find.descendant(of: bar, matching: find.text('Library'));
      expect(title, findsOneWidget);
      expect(
        DefaultTextStyle.of(tester.element(title)).style.fontSize,
        theme.textTheme.titleLarge!.fontSize,
        reason: 'the page-title role, no size of its own',
      );
      expect(
        tester.getSemantics(title).getSemanticsData().flagsCollection.isHeader,
        isTrue,
      );
      expect(
        find.descendant(of: bar, matching: find.byIcon(Icons.circle)),
        findsOneWidget,
      );
      expect(tester.getSize(bar).height, kToolbarHeight);
      expect(
        tester.getTopLeft(title).dx,
        theme.extension<StubeTokens>()!.space5,
        reason: 'the title lines up with the page insets',
      );

      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Albums'),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: bar, matching: find.byType(Text)),
        findsNothing,
      );
      expect(tester.getSize(bar).height, kToolbarHeight);
      semantics.dispose();
    });
  }

  testWidgets('scaffold_without_destination_titles_keeps_an_empty_bar', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(800, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(StubeScaffold(destinations: destinations(3), onSelected: (_) {})),
    );

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.byType(Text)),
      findsNothing,
    );
    expect(tester.widget<AppBar>(find.byType(AppBar)).title, isNull);
  });

  testWidgets('scaffold_offers_back_only_for_the_destination_that_has_one', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(800, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    var back = 0;
    var current = 0;
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) => StubeScaffold(
            current: current,
            onSelected: (index) => setState(() => current = index),
            destinations: <StubeDestination>[
              StubeDestination(
                label: 'Files',
                icon: 'grid',
                page: const Text('A file'),
                onBack: () => back++,
              ),
              const StubeDestination(
                label: 'Settings',
                icon: 'settings',
                page: Text('Rows'),
              ),
            ],
          ),
        ),
      ),
    );

    await tester.tap(find.byTooltip('Back'));
    expect(back, 1);

    await tester.tap(find.text('Settings'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Back'), findsNothing);
  });

  testWidgets('scaffold_shows_the_destination_title_beside_the_rail', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(800, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(
        StubeScaffold(
          onSelected: (_) {},
          destinations: const <StubeDestination>[
            StubeDestination(
              label: 'Library',
              title: 'Library',
              icon: 'photos',
              page: Text('Page 0'),
            ),
          ],
        ),
      ),
    );

    expect(
      find.descendant(of: find.byType(AppBar), matching: find.text('Library')),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: find.byType(NavigationRail),
        matching: find.text('Library'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a_long_upload_tray_keeps_the_page_and_last_task_reachable', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 568);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(
        MediaQuery(
          data: const MediaQueryData(
            size: Size(320, 568),
            textScaler: TextScaler.linear(2),
          ),
          child: StubeScaffold(
            destinations: destinations(2),
            onSelected: (_) {},
            aboveNavigation: StubeProgressTray(
              label: 'Tasks in progress',
              rows: [
                for (var i = 1; i <= 16; i++)
                  StubeProgressRow(label: 'Upload $i', done: i, total: 20),
              ],
            ),
          ),
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    expect(find.text('Page 0').hitTestable(), findsOneWidget);
    await tester.ensureVisible(find.text('Upload 16'));
    await tester.pumpAndSettle();
    expect(find.text('Upload 16').hitTestable(), findsOneWidget);
    expect(find.text('Page 0').hitTestable(), findsOneWidget);
    expect(find.text('App 1').hitTestable(), findsOneWidget);
  });

  testWidgets('a_tray_sits_above_the_bar_and_stays_across_destinations', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    var current = 0;
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) => StubeScaffold(
            destinations: destinations(2),
            current: current,
            onSelected: (index) => setState(() => current = index),
            aboveNavigation: const Text('Tray'),
          ),
        ),
      ),
    );

    expect(
      tester.getBottomLeft(find.text('Tray')).dy,
      lessThanOrEqualTo(tester.getTopLeft(find.byType(NavigationBar)).dy),
      reason: 'the tray is above the navigation bar',
    );
    expect(
      tester.getBottomLeft(find.text('Page 0')).dy,
      lessThanOrEqualTo(tester.getTopLeft(find.text('Tray')).dy),
      reason: 'the page ends where the tray begins',
    );

    await tester.tap(find.text('App 1'));
    await tester.pump();
    expect(find.text('Page 1'), findsOneWidget);
    expect(find.text('Tray'), findsOneWidget);
  });

  testWidgets('a_tray_sits_at_the_foot_of_the_window_beside_the_rail', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(900, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(
        StubeScaffold(
          destinations: destinations(2),
          onSelected: (_) {},
          aboveNavigation: const Text('Tray'),
        ),
      ),
    );

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.text('Tray'), findsOneWidget);
    expect(
      tester.getBottomLeft(find.text('Page 0')).dy,
      lessThanOrEqualTo(tester.getTopLeft(find.text('Tray')).dy),
    );
  });

  testWidgets('a_page_keeps_its_state_when_a_tray_appears', (tester) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    var withTray = false;
    late StateSetter set;
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) {
            set = setState;
            return StubeScaffold(
              destinations: <StubeDestination>[
                const StubeDestination(
                  label: 'Files',
                  icon: 'folder',
                  page: _Counter(),
                ),
                const StubeDestination(
                  label: 'Settings',
                  icon: 'settings',
                  page: Text('Settings page'),
                ),
              ],
              onSelected: (_) {},
              aboveNavigation: withTray ? const Text('Tray') : null,
            );
          },
        ),
      ),
    );
    await tester.tap(find.text('Taps 0'));
    await tester.pump();
    set(() => withTray = true);
    await tester.pump();

    expect(find.text('Tray'), findsOneWidget);
    expect(find.text('Taps 1'), findsOneWidget);
  });
}

class _Counter extends StatefulWidget {
  const _Counter();

  @override
  State<_Counter> createState() => _CounterState();
}

class _CounterState extends State<_Counter> {
  int taps = 0;

  @override
  Widget build(BuildContext context) => TextButton(
    onPressed: () => setState(() => taps++),
    child: Text('Taps $taps'),
  );
}

void keepAliveTests() {
  Future<void> pump(WidgetTester tester, {required bool keepAlive}) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    var current = 0;
    await tester.pumpWidget(
      app(
        StatefulBuilder(
          builder: (context, setState) => StubeScaffold(
            destinations: <StubeDestination>[
              StubeDestination(
                label: 'Files',
                icon: 'folder',
                page: const _Counter(),
                keepAlive: keepAlive,
              ),
              const StubeDestination(
                label: 'Settings',
                icon: 'settings',
                page: Text('Settings page'),
              ),
            ],
            current: current,
            onSelected: (index) => setState(() => current = index),
          ),
        ),
      ),
    );
  }

  testWidgets('kept_destination_keeps_its_state_while_another_is_open', (
    tester,
  ) async {
    await pump(tester, keepAlive: true);
    await tester.tap(find.text('Taps 0'));
    await tester.pump();

    await tester.tap(find.text('Settings'));
    await tester.pump();

    expect(find.text('Settings page'), findsOneWidget);
    expect(
      find.text('Taps 1'),
      findsNothing,
      reason: 'a kept page is hidden, not shown, while another is open',
    );
    expect(find.text('Taps 1', skipOffstage: false), findsOneWidget);

    await tester.tap(find.text('Files'));
    await tester.pump();

    expect(find.text('Taps 1'), findsOneWidget);
  });

  testWidgets('a_kept_page_survives_a_change_of_the_language', (tester) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final counts = ValueNotifier(2);
    addTearDown(counts.dispose);
    Future<void> show(StubeLanguage language, List<String> labels) =>
        tester.pumpWidget(
          app(
            StubeLanguageScope(
              language: language,
              child: StubeTranslated(
                child: StubeScaffold(
                  destinations: [
                    for (final (index, label) in labels.indexed)
                      StubeDestination(
                        id: '$index',
                        label: label,
                        icon: 'grid',
                        keepAlive: index == 0,
                        newCount: index == 4 ? counts : null,
                        page: index == 0
                            ? const StubeUntranslated(child: _Counter())
                            : Text('Page $index'),
                      ),
                  ],
                  onSelected: (_) {},
                ),
              ),
            ),
          ),
        );
    await show(StubeLanguage.english, ['Files', 'B', 'C', 'D', 'Settings']);
    await tester.tap(find.text('Taps 0'));
    await tester.pump();

    await show(StubeLanguage.german, [
      'Dateien',
      'B',
      'C',
      'D',
      'Einstellungen',
    ]);
    await tester.pump();

    expect(find.text('Taps 1'), findsOneWidget);
    expect(
      StubeTranslated.languageOf(tester.element(find.byType(_Counter))),
      StubeLanguage.english,
    );
    expect(
      Localizations.localeOf(tester.element(find.byType(_Counter)))
          .languageCode,
      'en',
    );
    expect(find.bySemanticsLabel(RegExp('2 neu')), findsOneWidget);
    await tester.tap(find.text('Mehr'));
    await tester.pumpAndSettle();
    expect(find.text('Alle Apps'), findsOneWidget);
    expect(find.widgetWithText(ListTile, 'Einstellungen'), findsOneWidget);
  });

  testWidgets('a_destination_that_is_not_kept_is_dropped_when_left', (
    tester,
  ) async {
    await pump(tester, keepAlive: false);
    await tester.tap(find.text('Taps 0'));
    await tester.pump();

    await tester.tap(find.text('Settings'));
    await tester.pump();
    expect(find.text('Taps 1', skipOffstage: false), findsNothing);

    await tester.tap(find.text('Files'));
    await tester.pump();
    expect(find.text('Taps 0'), findsOneWidget);
  });
}

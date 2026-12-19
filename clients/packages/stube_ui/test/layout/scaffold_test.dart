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

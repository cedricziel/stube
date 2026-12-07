import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

List<StubeDestination> destinations(int count) => <StubeDestination>[
  for (var i = 0; i < count; i++)
    StubeDestination(label: 'App $i', icon: 'grid', page: Text('Page $i')),
];

void main() {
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
}

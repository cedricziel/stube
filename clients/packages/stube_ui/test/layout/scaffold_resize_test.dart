import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

const phone = Size(400, 800);
const ipadWide = Size(1024, 768);

void resize(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
}

List<StubeDestination> destinations(int count, {Widget Function(int)? page}) =>
    <StubeDestination>[
      for (var i = 0; i < count; i++)
        StubeDestination(
          label: 'App $i',
          icon: 'grid',
          page: page?.call(i) ?? Text('Page $i'),
        ),
    ];

/// A page with its own back stack: Home, with Detail pushed on top, holding a button and a counter.
class NestedPage extends StatefulWidget {
  const NestedPage({super.key});

  @override
  State<NestedPage> createState() => NestedPageState();
}

class NestedPageState extends State<NestedPage> {
  final navigator = GlobalKey<NavigatorState>();
  final detailFocus = FocusNode(debugLabel: 'detail');
  int taps = 0;

  @override
  void dispose() {
    detailFocus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Navigator(
    key: navigator,
    onGenerateRoute: (settings) => MaterialPageRoute<void>(
      settings: settings,
      builder: (context) => settings.name == 'detail'
          ? Center(
              child: TextButton(
                focusNode: detailFocus,
                onPressed: () => setState(() => taps++),
                child: Text('Detail taps $taps'),
              ),
            )
          : const Text('Home'),
    ),
    initialRoute: 'home',
  );
}

Widget frame({
  required List<StubeDestination> destinations,
  int current = 0,
  ValueChanged<int>? onSelected,
  List<Widget> actions = const <Widget>[],
}) => app(
  StubeScaffold(
    destinations: destinations,
    current: current,
    onSelected: onSelected ?? (_) {},
    actions: actions,
  ),
);

Finder inBar(String label) =>
    find.descendant(of: find.byType(NavigationBar), matching: find.text(label));

void main() {
  testWidgets(
    'same_ipad_window_crossing_breakpoint_keeps_route_focus_and_back_stack',
    (tester) async {
      resize(tester, ipadWide);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        frame(destinations: destinations(3, page: (_) => const NestedPage())),
      );
      final page = tester.state<NestedPageState>(find.byType(NestedPage));
      page.navigator.currentState!.pushNamed('detail');
      await tester.pumpAndSettle();
      page.detailFocus.requestFocus();
      await tester.pump();
      await tester.tap(find.textContaining('Detail taps'));
      await tester.pump();
      expect(find.byType(NavigationRail), findsOneWidget);
      expect(find.text('Detail taps 1'), findsOneWidget);

      for (final size in <Size>[phone, ipadWide, phone, ipadWide]) {
        resize(tester, size);
        await tester.pumpAndSettle();

        expect(
          tester.state<NestedPageState>(find.byType(NestedPage)),
          same(page),
          reason: 'the page is not remounted',
        );
        expect(find.text('Detail taps 1'), findsOneWidget);
        expect(find.text('Home'), findsNothing, reason: 'still on the detail');
        expect(
          page.detailFocus.hasPrimaryFocus,
          isTrue,
          reason: 'focus stays on the same control',
        );
        expect(
          find.byType(size.width < 600 ? NavigationBar : NavigationRail),
          findsOneWidget,
        );
      }

      // Back follows the history that was there before the resizes.
      expect(page.navigator.currentState!.canPop(), isTrue);
      page.navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(find.text('Home'), findsOneWidget);
      expect(page.navigator.currentState!.canPop(), isFalse);
    },
  );

  testWidgets('compact_iphone_keeps_more_navigation', (tester) async {
    resize(tester, phone);
    addTearDown(tester.view.reset);
    final chosen = <int>[];
    var current = 5;
    await tester.pumpWidget(
      StatefulBuilder(
        builder: (context, setState) => frame(
          destinations: destinations(6),
          current: current,
          onSelected: (index) {
            chosen.add(index);
            setState(() => current = index);
          },
        ),
      ),
    );

    expect(find.byType(NavigationRail), findsNothing);
    expect(inBar('More'), findsOneWidget);
    expect(
      tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
      3,
      reason: 'a destination behind More highlights More',
    );
    expect(find.text('Page 5'), findsOneWidget);

    await tester.tap(inBar('More'));
    await tester.pumpAndSettle();
    expect(find.text('All apps'), findsOneWidget);
    expect(
      tester
          .widget<ListTile>(
            find.ancestor(
              of: find.text('App 5'),
              matching: find.byType(ListTile),
            ),
          )
          .selected,
      isTrue,
    );
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('App 1'),
      ),
    );
    await tester.pumpAndSettle();

    expect(chosen, <int>[1]);
    expect(find.text('Page 1'), findsOneWidget);
    expect(find.text('All apps'), findsNothing);
  });

  testWidgets('focus_in_the_page_is_not_taken_by_a_resize', (tester) async {
    resize(tester, ipadWide);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      frame(
        destinations: destinations(
          3,
          page: (_) => const TextField(key: Key('field')),
        ),
      ),
    );
    await tester.tap(find.byKey(const Key('field')));
    await tester.pump();
    final field = tester
        .widget<EditableText>(find.byType(EditableText))
        .focusNode;
    expect(field.hasPrimaryFocus, isTrue);

    resize(tester, phone);
    await tester.pumpAndSettle();
    expect(field.hasPrimaryFocus, isTrue);
  });
}

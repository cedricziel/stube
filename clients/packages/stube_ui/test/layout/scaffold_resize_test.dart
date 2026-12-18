import 'package:flutter/services.dart';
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

FocusNode nodeOf(WidgetTester tester, Finder finder) =>
    Focus.of(tester.element(finder.first));

Finder inRail(String label) => find.descendant(
  of: find.byType(NavigationRail),
  matching: find.text(label),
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

  group('focus', () {
    testWidgets('focused_destination_follows_the_breakpoint', (tester) async {
      resize(tester, ipadWide);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(frame(destinations: destinations(6)));
      nodeOf(tester, inRail('App 1')).requestFocus();
      await tester.pump();

      resize(tester, phone);
      await tester.pumpAndSettle();
      expect(nodeOf(tester, inBar('App 1')).hasPrimaryFocus, isTrue);

      resize(tester, ipadWide);
      await tester.pumpAndSettle();
      expect(nodeOf(tester, inRail('App 1')).hasPrimaryFocus, isTrue);

      // A destination the phone keeps behind More focuses More, and More focuses it back.
      nodeOf(tester, inRail('App 4')).requestFocus();
      await tester.pump();
      resize(tester, phone);
      await tester.pumpAndSettle();
      expect(nodeOf(tester, inBar('More')).hasPrimaryFocus, isTrue);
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

    testWidgets('escape_restores_focus_after_resize', (tester) async {
      resize(tester, phone);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(frame(destinations: destinations(6)));

      nodeOf(tester, inBar('More')).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(find.text('All apps'), findsOneWidget);

      resize(tester, ipadWide);
      await tester.pumpAndSettle();
      expect(find.byType(NavigationRail), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();

      expect(find.text('All apps'), findsNothing);
      expect(
        nodeOf(tester, inRail('App 0')).hasPrimaryFocus,
        isTrue,
        reason: 'the rail has no More, so the current destination takes focus',
      );
    });

    testWidgets('escape_restores_focus_to_more_without_a_resize', (
      tester,
    ) async {
      resize(tester, phone);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(frame(destinations: destinations(6)));
      nodeOf(tester, inBar('More')).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();

      expect(find.text('All apps'), findsNothing);
      expect(nodeOf(tester, inBar('More')).hasPrimaryFocus, isTrue);
    });
  });

  group('input', () {
    testWidgets('primary_actions_work_without_hover', (tester) async {
      resize(tester, ipadWide);
      addTearDown(tester.view.reset);
      final chosen = <int>[];
      var account = 0;
      await tester.pumpWidget(
        frame(
          destinations: destinations(6),
          onSelected: chosen.add,
          actions: <Widget>[
            IconButton(
              tooltip: 'Account',
              onPressed: () => account++,
              icon: const Icon(Icons.person),
            ),
          ],
        ),
      );

      // Touch only: no pointer ever hovers, and every control shows its own name.
      for (var i = 0; i < 6; i++) {
        expect(inRail('App $i'), findsOneWidget);
      }
      await tester.tap(inRail('App 4'));
      await tester.tap(find.byIcon(Icons.person));
      expect(chosen, <int>[4]);
      expect(account, 1);

      // Keyboard only: Enter and Space activate the focused control.
      nodeOf(tester, inRail('App 2')).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      nodeOf(tester, inRail('App 3')).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      expect(chosen, <int>[4, 2, 3]);

      resize(tester, phone);
      await tester.pumpAndSettle();
      await tester.tap(inBar('More'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(StubeSheet),
          matching: find.text('App 5'),
        ),
      );
      await tester.pumpAndSettle();
      expect(chosen.last, 5);
    });

    testWidgets('adaptive_layout_at_200_percent_text_keeps_visible_controls', (
      tester,
    ) async {
      addTearDown(tester.view.reset);
      for (final (size, count) in <(Size, int)>[
        (phone, 4),
        (phone, 6),
        (ipadWide, 6),
        // A short wide window: the rail cannot show six labels at once.
        (const Size(1024, 420), 6),
      ]) {
        resize(tester, size);
        final chosen = <int>[];
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context)
                  .copyWith(textScaler: const TextScaler.linear(2)),
              child: child!,
            ),
            home: StubeScaffold(
              destinations: destinations(count),
              onSelected: chosen.add,
              actions: const <Widget>[Icon(Icons.person)],
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(
          tester.takeException(),
          isNull,
          reason: '$size with $count destinations at 200 percent',
        );

        final shown = size.width < 600 ? (count > 4 ? 3 : count) : count;
        final nav = size.width < 600 ? 'App' : 'App';
        for (var i = 0; i < shown; i++) {
          await tester.ensureVisible(find.text('$nav $i'));
          await tester.pump();
          expect(
            find.text('$nav $i').hitTestable(),
            findsOneWidget,
            reason: 'App $i is reachable at $size',
          );
        }
        if (size.width < 600 && count > 4) {
          expect(find.text('More').hitTestable(), findsOneWidget);
        }
        expect(find.byIcon(Icons.person).hitTestable(), findsOneWidget);
        expect(find.text('Page 0').hitTestable(), findsOneWidget);

        await tester.tap(find.text('App ${shown - 1}'));
        expect(chosen, <int>[shown - 1]);
      }
    });
  });
}

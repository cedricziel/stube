import 'package:flutter/rendering.dart' show SemanticsNode;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

const phone = Size(390, 844);
const mac = Size(1300, 850);

/// Counts how often the page is made, and holds a button to focus.
class _Page extends StatefulWidget {
  const _Page(this.name);

  final String name;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  static int made = 0;

  @override
  void initState() {
    super.initState();
    made++;
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      TextButton(onPressed: () {}, child: Text(widget.name)),
      TextButton(onPressed: () {}, child: const Text('Below')),
    ],
  );
}

Widget frame({
  bool showBar = true,
  Widget? tray,
  bool titled = true,
  bool action = true,
  int current = 0,
  Brightness brightness = Brightness.light,
}) => MaterialApp(
  theme: brightness == Brightness.dark ? StubeTheme.dark() : StubeTheme.light(),
  home: StubeScaffold(
    showBar: showBar,
    current: current,
    onSelected: (_) {},
    aboveNavigation: tray,
    actions: [
      if (action)
        IconButton(
          tooltip: 'Find',
          onPressed: () {},
          icon: const StubeIcon('search'),
        ),
    ],
    destinations: [
      StubeDestination(
        label: 'Dateien',
        icon: 'folder',
        titled: titled,
        keepAlive: true,
        page: const _Page('Page'),
      ),
      const StubeDestination(
        label: 'Settings',
        title: 'All settings',
        icon: 'settings',
        page: Text('Rows'),
      ),
    ],
  ),
);

void size(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

final rail = find.byType(NavigationRail);
final bar = find.byType(AppBar);

Finder inBar(Finder matching) => find.descendant(of: bar, matching: matching);

void main() {
  for (final brightness in Brightness.values) {
    testWidgets('the_rail_stays_put_on_every_page ${brightness.name}', (
      tester,
    ) async {
      size(tester, mac);
      await tester.pumpWidget(frame(brightness: brightness));
      final place = tester.getRect(rail);
      final first = tester.getRect(find.text('Dateien').first);
      expect(place.top, 0);
      expect(place.bottom, mac.height);
      expect(tester.getRect(bar).top, 0);
      expect(tester.getRect(bar).left, greaterThanOrEqualTo(place.right));
      expect(tester.getRect(bar).right, mac.width);

      await tester.pumpWidget(frame(brightness: brightness, showBar: false));
      expect(bar, findsNothing);
      expect(tester.getRect(rail), place);
      expect(tester.getRect(find.text('Dateien')), first);
      expect(tester.getTopLeft(find.byType(_Page)).dy, 0);

      await tester.pumpWidget(
        frame(brightness: brightness, tray: const Text('Tray')),
      );
      expect(tester.getRect(rail), place);
      expect(
        tester.getTopLeft(find.text('Tray')).dx,
        greaterThanOrEqualTo(place.right),
      );
    });
  }

  testWidgets('a_wide_bar_names_the_page_unless_the_page_does', (tester) async {
    size(tester, mac);
    await tester.pumpWidget(frame());
    expect(inBar(find.text('Dateien')), findsOneWidget);

    await tester.pumpWidget(frame(titled: false));
    expect(inBar(find.byType(Text)), findsNothing);

    await tester.pumpWidget(frame(current: 1));
    expect(inBar(find.text('All settings')), findsOneWidget);
    expect(inBar(find.text('Settings')), findsNothing);
  });

  testWidgets('a_wide_window_leaves_out_an_empty_bar', (tester) async {
    _PageState.made = 0;
    size(tester, mac);
    tester.view.padding = const FakeViewPadding(top: 24);
    await tester.pumpWidget(frame(titled: false));
    expect(bar, findsOneWidget);
    final page = tester.element(find.byType(_Page));

    await tester.pumpWidget(frame(titled: false, action: false));
    expect(bar, findsNothing);
    expect(tester.element(find.byType(_Page)), same(page));
    expect(_PageState.made, 1);
    // The page still starts below the status bar.
    expect(tester.getTopLeft(find.byType(_Page)).dy, 24);
    expect(MediaQuery.paddingOf(page).top, 0);

    await tester.pumpWidget(frame(action: false));
    expect(bar, findsOneWidget);

    size(tester, phone);
    await tester.pumpWidget(frame(titled: false, action: false));
    expect(bar, findsOneWidget);
  });

  testWidgets('a_phone_keeps_its_bar_without_a_name', (tester) async {
    size(tester, phone);
    await tester.pumpWidget(frame());
    expect(inBar(find.byType(Text)), findsNothing);
    expect(
      tester.getRect(bar),
      Rect.fromLTWH(0, 0, phone.width, kToolbarHeight),
    );
    expect(tester.getTopLeft(find.byType(_Page)).dy, kToolbarHeight);
  });

  testWidgets('a_phone_page_keeps_clear_of_the_bars_only_once', (tester) async {
    size(tester, phone);
    tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
    await tester.pumpWidget(frame());
    final page = tester.element(find.byType(_Page));
    expect(MediaQuery.paddingOf(page), EdgeInsets.zero);
    expect(tester.getTopLeft(find.byType(_Page)).dy, kToolbarHeight + 47);

    await tester.pumpWidget(frame(showBar: false));
    expect(MediaQuery.paddingOf(page).top, 47);
    expect(tester.getTopLeft(find.byType(_Page)).dy, 0);
  });

  testWidgets('a_page_is_made_once_across_widths_bars_and_trays', (
    tester,
  ) async {
    _PageState.made = 0;
    size(tester, mac);
    await tester.pumpWidget(frame());
    for (final next in [phone, mac]) {
      for (final showBar in [false, true]) {
        for (final tray in [const Text('Tray'), null]) {
          tester.view.physicalSize = next;
          await tester.pumpWidget(frame(showBar: showBar, tray: tray));
          await tester.pumpAndSettle();
        }
      }
    }
    expect(_PageState.made, 1);
  });

  testWidgets('focus_on_the_bar_survives_a_resize', (tester) async {
    size(tester, mac);
    await tester.pumpWidget(frame());
    final button = inBar(find.byType(IconButton));
    final node = Focus.of(tester.element(find.byType(StubeIcon).last));
    expect(button, findsOneWidget);
    node.requestFocus();
    await tester.pump();
    for (final next in [phone, mac]) {
      tester.view.physicalSize = next;
      await tester.pumpAndSettle();
      expect(node.hasPrimaryFocus, isTrue);
    }
  });

  testWidgets('tab_goes_through_the_rail_then_the_bar_then_the_page', (
    tester,
  ) async {
    size(tester, mac);
    await tester.pumpWidget(frame());
    final seen = <String>[];
    for (var i = 0; i < 5; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final focus = tester.getRect(
        find.byElementPredicate(
          (e) => e == FocusManager.instance.primaryFocus!.context,
        ),
      );
      seen.add(
        focus.center.dx < tester.getRect(rail).right
            ? 'rail'
            : focus.center.dy < kToolbarHeight
            ? 'bar'
            : 'page',
      );
    }
    expect(seen, ['rail', 'rail', 'bar', 'page', 'page']);
  });

  testWidgets('a_screen_reader_reads_the_rail_then_the_bar_then_the_page', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    size(tester, mac);
    await tester.pumpWidget(frame());
    final read = tester.semantics
        .simulatedAccessibilityTraversal()
        .map((SemanticsNode node) => node.label.split('\n').first)
        .where((label) => label.isNotEmpty)
        .toList();
    expect(read, ['Dateien', 'Settings', 'Dateien', 'Page', 'Below']);
    semantics.dispose();
  });

  testWidgets('beside_the_rail_a_page_has_no_room_for_a_notch', (tester) async {
    size(tester, const Size(844, 390));
    tester.view.padding = const FakeViewPadding(
      left: 47,
      right: 47,
      bottom: 21,
    );
    await tester.pumpWidget(frame());
    final page = tester.element(find.byType(_Page));
    expect(MediaQuery.paddingOf(page).left, 0);
    expect(MediaQuery.paddingOf(page).right, 47);
    expect(tester.getRect(rail).left, 0);
    expect(tester.getTopLeft(find.text('Settings')).dx, greaterThan(47));
  });
}

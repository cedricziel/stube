import 'dart:ui' show Tristate;

import 'package:flutter/foundation.dart'
    show ValueListenable, ValueNotifier, debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_tab.dart';
import 'support/vertical_scrollable.dart';

Widget _app({
  VoidCallback? onAccount,
  String accountName = 'Alex',
  ValueListenable<bool>? searchOffered,
  void Function({required bool focusQuery})? onSearch,
}) => MaterialApp(
  theme: StubeTheme.light(),
  home: PhotosLibraryNavigation(
    library: ListView.builder(
      itemCount: 100,
      itemBuilder: (_, i) => SizedBox(height: 80, child: Text('Photo $i')),
    ),
    albums: const Center(child: Text('Albums slot')),
    accountName: accountName,
    onAccount: onAccount ?? () {},
    searchOffered: searchOffered,
    onSearch: onSearch ?? ({required focusQuery}) {},
  ),
);

void _sizeView(
  WidgetTester tester,
  Size size, {
  double textScale = 1,
  FakeViewPadding padding = FakeViewPadding.zero,
}) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  tester.view.padding = padding;
  tester.view.viewPadding = padding;
  tester.platformDispatcher.textScaleFactorTestValue = textScale;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearAllTestValues);
}

void main() {
  testWidgets('photos_library_is_default_destination', (tester) async {
    _sizeView(tester, const Size(390, 844));
    await tester.pumpWidget(_app());

    expect(find.text('Photo 0'), findsOneWidget);
    expect(find.text('Albums slot'), findsNothing);
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 0);
  });

  testWidgets('photos_library_and_albums_are_adjacent', (tester) async {
    _sizeView(tester, const Size(390, 844));
    await tester.pumpWidget(_app());

    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    final labels = [
      for (final d in bar.destinations) (d as NavigationDestination).label,
    ];
    expect(labels, ['Library', 'Albums']);
  });

  testWidgets('photos_library_has_no_inactive_actions', (tester) async {
    _sizeView(tester, const Size(390, 844));
    final offered = ValueNotifier(false);
    await tester.pumpWidget(_app(searchOffered: offered));

    // Not offered: the account avatar alone, as before.
    expect(find.text('More'), findsNothing);
    expect(find.byType(NavigationDestination), findsNWidgets(2));
    expect(tester.widget<AppBar>(find.byType(AppBar)).actions, hasLength(1));
    expect(find.bySubtype<ButtonStyleButton>(), findsOneWidget);
    expect(find.byType(IconButton), findsOneWidget);
    expect(searchTab(), findsNothing);

    // Offered: Search joins the bottom bar, and the app bar keeps the account alone.
    offered.value = true;
    await tester.pump();
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(
      [for (final d in bar.destinations) (d as NavigationDestination).label],
      ['Library', 'Albums', 'Search'],
    );
    expect(tester.widget<AppBar>(find.byType(AppBar)).actions, hasLength(1));
    expect(find.byType(IconButton), findsOneWidget);
    expect(find.byTooltip('Account'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
  });

  testWidgets('photos_search_in_the_bar_opens_and_keeps_the_page', (
    tester,
  ) async {
    _sizeView(tester, const Size(390, 844));
    final opened = <bool>[];
    await tester.pumpWidget(
      _app(
        searchOffered: ValueNotifier(true),
        onSearch: ({required focusQuery}) => opened.add(focusQuery),
      ),
    );

    await tester.tap(find.text('Search'));
    await tester.pump();
    expect(opened, [false]);
    var bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 0);
    expect(find.text('Photo 0'), findsOneWidget);

    // From Albums too, without leaving Albums.
    await tester.tap(find.text('Albums'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Search'));
    await tester.pump();
    expect(opened, [false, false]);
    bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 1);
  });

  testWidgets('photos_library_title_is_large', (tester) async {
    _sizeView(tester, const Size(390, 844));
    await tester.pumpWidget(_app());

    final title = find.descendant(
      of: find.byType(AppBar),
      matching: find.text('Library'),
    );
    final style = DefaultTextStyle.of(tester.element(title)).style;
    final text = Theme.of(tester.element(title)).textTheme;
    expect(style.fontSize, text.displaySmall!.fontSize);
  });

  testWidgets('photos_library_account_avatar_has_accessible_name', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await tester.pumpWidget(_app(accountName: 'alex'));

    expect(find.text('A'), findsOneWidget);
    expect(find.bySemanticsLabel('Account, alex'), findsOneWidget);
    final size = tester.getSize(find.byType(IconButton));
    expect(size.shortestSide, greaterThanOrEqualTo(48));
    expect(find.byTooltip('Account'), findsOneWidget);
    handle.dispose();
  });

  testWidgets('photos_library_account_avatar_blank_name_falls_back', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await tester.pumpWidget(_app(accountName: '  '));

    expect(find.byType(StubeIcon), findsWidgets);
    expect(find.bySemanticsLabel('Account'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^Account, ')), findsNothing);
    handle.dispose();
  });

  for (final (name, theme) in <(String, ThemeData)>[
    ('day', StubeTheme.light()),
    ('evening', StubeTheme.dark()),
  ]) {
    testWidgets('photos_library_title_shares_the_bar_with_account_in_$name', (
      tester,
    ) async {
      _sizeView(tester, const Size(390, 844));
      final semantics = tester.ensureSemantics();
      var opened = 0;
      await tester.pumpWidget(
        MaterialApp(
          theme: theme,
          home: PhotosLibraryNavigation(
            library: const Text('Library slot'),
            albums: const Text('Albums slot'),
            accountName: 'Alex',
            onAccount: () => opened++,
          ),
        ),
      );

      final bar = find.byType(AppBar);
      final title = find.descendant(of: bar, matching: find.text('Library'));
      expect(title, findsOneWidget);
      final account = find.descendant(
        of: bar,
        matching: find.byTooltip('Account'),
      );
      expect(account, findsOneWidget);
      expect(
        tester.getSemantics(title).getSemanticsData().flagsCollection.isHeader,
        isTrue,
      );
      expect(
        tester.getRect(title).right,
        lessThanOrEqualTo(tester.getRect(account).left),
        reason: 'the title leads; Account stays at the trailing edge',
      );
      expect(tester.getSize(account).width, greaterThanOrEqualTo(48));
      expect(tester.getSize(account).height, greaterThanOrEqualTo(48));
      expect(tester.getSize(bar).height, greaterThan(kToolbarHeight));
      expect(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Library'),
        ),
        findsOneWidget,
      );
      await tester.tap(account);
      expect(opened, 1);
      semantics.dispose();
    });
  }

  testWidgets('photos_albums_has_its_title_in_the_bar', (tester) async {
    _sizeView(tester, const Size(390, 844));
    await tester.pumpWidget(_app());

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Albums'),
      ),
    );
    await tester.pumpAndSettle();

    final bar = find.byType(AppBar);
    expect(
      find.descendant(of: bar, matching: find.text('Albums')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: bar, matching: find.text('Library')),
      findsNothing,
    );
    expect(
      find.descendant(of: bar, matching: find.byTooltip('Account')),
      findsOneWidget,
    );
    expect(tester.getSize(bar).height, kToolbarHeight);

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Library'),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: bar, matching: find.text('Library')),
      findsOneWidget,
    );
  });

  testWidgets('photos_library_title_and_navigation_fit_at_320dp_and_2x_text', (
    tester,
  ) async {
    _sizeView(tester, const Size(320, 640), textScale: 2);
    await tester.pumpWidget(_app());

    final title = find.descendant(
      of: find.byType(AppBar),
      matching: find.text('Library'),
    );
    final account = find.byTooltip('Account');
    expect(title, findsOneWidget);
    expect(tester.getSize(account).width, greaterThanOrEqualTo(48));
    expect(tester.getSize(account).height, greaterThanOrEqualTo(48));
    expect(
      tester.getRect(title).right,
      lessThanOrEqualTo(tester.getRect(account).left),
    );
    final bar = find.byType(NavigationBar);
    for (final label in ['Library', 'Albums']) {
      final tab = find.descendant(of: bar, matching: find.text(label));
      expect(tab, findsOneWidget);
      expect(tester.getRect(tab).bottom, lessThanOrEqualTo(640));
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('photos_library_account_avatar_opens_existing_picker', (
    tester,
  ) async {
    var opened = 0;
    await tester.pumpWidget(_app(onAccount: () => opened++));

    await tester.tap(find.byType(IconButton));
    await tester.pump();

    expect(opened, 1);
  });

  testWidgets('photos_library_switches_to_albums_and_back', (tester) async {
    await tester.pumpWidget(_app());

    await tester.tap(find.text('Albums'));
    await tester.pumpAndSettle();
    expect(find.text('Albums slot'), findsOneWidget);
    expect(find.text('Photo 0'), findsNothing);

    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    expect(find.text('Photo 0'), findsOneWidget);
    expect(find.text('Albums slot'), findsNothing);
  });

  testWidgets('photos_library_keeps_position_after_albums_round_trip', (
    tester,
  ) async {
    await tester.pumpWidget(_app());
    await tester.drag(find.byType(ListView), const Offset(0, -1000));
    await tester.pumpAndSettle();
    final libraryScroll = find.descendant(
      of: find.byType(ListView),
      matching: verticalScrollable,
    );
    final before = tester.state<ScrollableState>(libraryScroll).position.pixels;
    expect(before, greaterThan(500));

    await tester.tap(find.text('Albums'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();

    final after = tester.state<ScrollableState>(libraryScroll).position.pixels;
    expect(after, before);
    expect(find.text('Photo 0'), findsNothing);
  });

  testWidgets('page_down_from_account_targets_only_the_active_destination', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    _sizeView(tester, const Size(390, 844));
    ScrollController? libraryController;
    ScrollController? albumsController;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosLibraryNavigation(
          library: Builder(
            builder: (context) {
              libraryController = PrimaryScrollController.of(context);
              return ListView.builder(
                primary: true,
                itemCount: 80,
                itemBuilder: (_, index) =>
                    SizedBox(height: 80, child: Text('Library row $index')),
              );
            },
          ),
          albums: Builder(
            builder: (context) {
              albumsController = PrimaryScrollController.of(context);
              return ListView.builder(
                primary: true,
                itemCount: 80,
                itemBuilder: (_, index) =>
                    SizedBox(height: 80, child: Text('Album row $index')),
              );
            },
          ),
          accountName: 'Alex',
          onAccount: () {},
        ),
      ),
    );

    Future<void> focusAccount() async {
      final account = find.byTooltip('Account');
      for (var index = 0; index < 12; index++) {
        if (tester.getSemantics(account).flagsCollection.isFocused ==
            Tristate.isTrue) {
          return;
        }
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
      }
      expect(
        tester.getSemantics(account).flagsCollection.isFocused,
        Tristate.isTrue,
      );
    }

    await focusAccount();
    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();
    final libraryOffset = libraryController!.position.pixels;
    expect(libraryOffset, greaterThan(0));
    expect(albumsController, isNot(same(libraryController)));
    expect(albumsController!.position.pixels, 0);

    await tester.tap(find.text('Albums'));
    await tester.pumpAndSettle();
    await focusAccount();
    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pumpAndSettle();
    final albumsOffset = albumsController!.position.pixels;
    expect(albumsOffset, greaterThan(0));
    expect(libraryController!.position.pixels, libraryOffset);
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();
    expect(libraryController!.position.pixels, libraryOffset);
    expect(albumsController!.position.pixels, albumsOffset);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'photos_library_navigation_compact_320dp_large_text_with_insets',
    (tester) async {
      _sizeView(
        tester,
        const Size(320, 640),
        textScale: 2,
        padding: const FakeViewPadding(top: 47, bottom: 34),
      );
      var opened = 0;
      Size? seenSize;
      double? seenScale;
      EdgeInsets? seenPadding;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) {
            seenSize = MediaQuery.sizeOf(context);
            seenScale = MediaQuery.textScalerOf(context).scale(10) / 10;
            seenPadding = MediaQuery.paddingOf(context);
            return child!;
          },
          home: PhotosLibraryNavigation(
            library: const Center(child: Text('Library slot')),
            albums: const Center(child: Text('Albums slot')),
            accountName: 'Alex',
            onAccount: () => opened++,
          ),
        ),
      );

      expect(seenSize, const Size(320, 640));
      expect(seenScale, 2.0);
      expect(seenPadding!.top, 47);
      expect(seenPadding!.bottom, 34);
      expect(tester.takeException(), isNull);

      await tester.tap(find.byType(IconButton));
      expect(opened, 1);
      await tester.tap(find.text('Albums'));
      await tester.pumpAndSettle();
      expect(find.text('Albums slot'), findsOneWidget);
      await tester.tap(find.text('Library'));
      await tester.pumpAndSettle();
      expect(find.text('Library slot'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('photos_library_navigation_wide_uses_rail', (tester) async {
    _sizeView(tester, const Size(800, 600));
    var opened = 0;
    await tester.pumpWidget(_app(onAccount: () => opened++));

    final rail = find.byType(NavigationRail);
    expect(rail, findsOneWidget);
    expect(
      find.descendant(of: rail, matching: find.text('Library')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: rail, matching: find.text('Albums')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.text('Library')),
      findsOneWidget,
    );
    await tester.tap(find.byType(IconButton));
    expect(opened, 1);
    expect(tester.takeException(), isNull);
  });
}

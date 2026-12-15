import 'dart:ui' show Tristate;

import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_ui/stube_ui.dart';

Widget _app({VoidCallback? onAccount, String accountName = 'Alex'}) =>
    MaterialApp(
      theme: StubeTheme.light(),
      home: PhotosLibraryNavigation(
        library: ListView.builder(
          itemCount: 100,
          itemBuilder: (_, i) => SizedBox(height: 80, child: Text('Photo $i')),
        ),
        albums: const Center(child: Text('Albums slot')),
        accountName: accountName,
        onAccount: onAccount ?? () {},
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
    await tester.pumpWidget(_app());

    expect(find.text('More'), findsNothing);
    expect(find.byType(NavigationDestination), findsNWidgets(2));
    final appBar = tester.widget<AppBar>(find.byType(AppBar));
    expect(appBar.actions, hasLength(1));
    expect(find.bySubtype<ButtonStyleButton>(), findsOneWidget);
    expect(find.byType(IconButton), findsOneWidget);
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
    final before = tester
        .state<ScrollableState>(find.byType(Scrollable))
        .position
        .pixels;
    expect(before, greaterThan(500));

    await tester.tap(find.text('Albums'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Library'));
    await tester.pumpAndSettle();

    final after = tester
        .state<ScrollableState>(find.byType(Scrollable))
        .position
        .pixels;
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

    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.text('Library'), findsOneWidget);
    expect(find.text('Albums'), findsOneWidget);
    await tester.tap(find.byType(IconButton));
    expect(opened, 1);
    expect(tester.takeException(), isNull);
  });
}

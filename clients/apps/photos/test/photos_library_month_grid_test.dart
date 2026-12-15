import 'dart:convert';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_grid.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('photos_library_grid_390dp_has_three_square_columns', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      app(PhotosLibraryMonthGrid(bucketKey: '2026-04', items: _assets(6))),
    );

    final tiles = find.byType(StubeMediaTile);
    expect(tester.widgetList(tiles).length, greaterThanOrEqualTo(3));
    final first = tiles.at(0);
    final second = tiles.at(1);
    final third = tiles.at(2);
    final firstTopLeft = tester.getTopLeft(first);
    final firstSize = tester.getSize(first);
    expect(firstTopLeft.dx, 20);
    expect(firstSize.width, closeTo(114, 0.1));
    expect(firstSize.width, closeTo(firstSize.height, 0.01));
    expect(tester.getTopLeft(second).dx - firstTopLeft.dx - firstSize.width, 4);
    expect(
      tester.getTopLeft(third).dx - firstTopLeft.dx,
      greaterThan(2 * firstSize.width),
    );
    expect(
      tester.getTopLeft(third).dx - firstTopLeft.dx,
      closeTo(2 * (firstSize.width + 4), 0.01),
    );
    expect(
      tester.getTopLeft(tiles.at(3)).dy - firstTopLeft.dy - firstSize.height,
      4,
    );
    expect(
      tester
          .getSemantics(first)
          .getSemanticsData()
          .hasAction(SemanticsAction.tap),
      isFalse,
    );
    semantics.dispose();
  });

  testWidgets(
    'photos_library_grid_resets_dense_month_transition_but_keeps_same_month_offset',
    (tester) async {
      Widget grid(String bucket, int scrollIdentity, int count) =>
          PhotosLibraryMonthGrid(
            bucketKey: bucket,
            items: _assets(count),
            scrollIdentity: scrollIdentity,
          );

      await tester.pumpWidget(app(grid('2026-07', 0, 60)));
      var scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      var position = tester.state<ScrollableState>(scrollable.first).position;
      position.jumpTo(360);
      await tester.pumpAndSettle();
      expect(position.pixels, greaterThan(0));

      await tester.pumpWidget(app(grid('2026-06', 1, 60)));
      await tester.pumpAndSettle();
      scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      position = tester.state<ScrollableState>(scrollable.first).position;
      expect(
        position.pixels,
        0,
        reason: 'a month change starts at its heading',
      );

      position.jumpTo(280);
      await tester.pumpAndSettle();
      await tester.pumpWidget(app(grid('2026-06', 1, 59)));
      await tester.pumpAndSettle();
      scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      position = tester.state<ScrollableState>(scrollable.first).position;
      expect(
        position.pixels,
        closeTo(280, 0.1),
        reason: 'same-month accepted updates retain the viewport',
      );
    },
  );

  testWidgets(
    'photos_library_grid_320dp_two_columns_compacts_heading_and_keeps_last_row_reachable_above_inset',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      tester.view.padding = const FakeViewPadding(bottom: 48);
      tester.view.viewPadding = const FakeViewPadding(bottom: 48);
      addTearDown(tester.view.reset);
      final items = _assets(90);
      var olderRequests = 0;
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(
            bucketKey: '2026-04',
            items: items,
            onLoadOlder: () => olderRequests++,
          ),
          locale: const Locale('en', 'GB'),
          textScale: 2,
        ),
      );

      final albumsDestination = find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Albums'),
      );
      await tester.tap(albumsDestination);
      await tester.pumpAndSettle();
      final mediaQuery = MediaQuery.of(
        tester.element(find.byType(NavigationBar)),
      );
      expect(mediaQuery.padding.bottom, 24);
      expect(mediaQuery.viewPadding.bottom, 24);
      expect(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.byType(SafeArea),
        ),
        findsOneWidget,
      );
      expect(find.text('Albums'), findsAtLeastNWidgets(2));
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Library'),
        ),
      );
      await tester.pumpAndSettle();

      final grid = find.byType(PhotosLibraryMonthGrid);
      final heading = tester.widget<Text>(
        find.byKey(const ValueKey('photos-library-month-heading')),
      );
      expect(
        heading.style,
        Theme.of(tester.element(grid)).textTheme.titleMedium,
      );
      expect(
        find.byWidgetPredicate(
          (widget) =>
              widget is StubeMediaTile && widget.item.id == _assetId(89),
        ),
        findsNothing,
      );
      expect(
        tester.widgetList(find.byType(StubeMediaTile)).length,
        lessThan(items.length),
      );
      final initialTiles = find.byType(StubeMediaTile);
      final first = initialTiles.at(0);
      final second = initialTiles.at(1);
      final firstTopLeft = tester.getTopLeft(first);
      final firstSize = tester.getSize(first);
      expect(
        tester.getTopLeft(second).dx - firstTopLeft.dx - firstSize.width,
        4,
      );
      expect(firstSize.width, closeTo(138, 0.1));
      expect(firstSize.width, closeTo(firstSize.height, 0.01));

      final scrollable = find.descendant(
        of: grid,
        matching: find.byType(Scrollable),
      );
      final scrollState = tester.state<ScrollableState>(scrollable.first);
      await tester.drag(
        scrollable.first,
        Offset(0, -scrollState.position.maxScrollExtent - 100),
      );
      await tester.pumpAndSettle();
      expect(olderRequests, 1);

      final lastTile = find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == _assetId(89),
      );
      expect(lastTile, findsOneWidget);
      final tileSize = tester.getSize(lastTile);
      expect(tileSize.width, closeTo(tileSize.height, 0.01));
      final viewportRect = tester.getRect(scrollable.first);
      final navTop = tester.getTopLeft(find.byType(NavigationBar)).dy;
      expect(viewportRect.bottom, lessThanOrEqualTo(navTop));
      for (final index in [88, 89]) {
        final lastRowTile = find.byWidgetPredicate(
          (widget) =>
              widget is StubeMediaTile && widget.item.id == _assetId(index),
        );
        final tileRect = tester.getRect(lastRowTile);
        expect(tileRect.top, greaterThanOrEqualTo(viewportRect.top));
        expect(tileRect.bottom, lessThanOrEqualTo(viewportRect.bottom));
        expect(tileRect.bottom, lessThanOrEqualTo(navTop));
      }
      final olderButton = find.byKey(
        const ValueKey('photos-library-older-action'),
      );
      expect(olderButton, findsOneWidget);
      expect(
        tester.getTopLeft(olderButton).dy,
        greaterThan(tester.getRect(lastTile).bottom),
      );
      expect(find.text('Library'), findsOneWidget);
      expect(find.text('Friday, 10 April 2026'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_older_callback_requires_user_scroll_and_runs_once_per_gesture',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      var olderRequests = 0;
      void loadOlder() => olderRequests++;

      Widget buildGrid({VoidCallback? onLoadOlder}) => app(
        PhotosLibraryMonthGrid(
          bucketKey: '2026-04',
          items: _assets(60),
          onLoadOlder: onLoadOlder,
        ),
        textScale: 2,
      );

      await tester.pumpWidget(buildGrid(onLoadOlder: loadOlder));
      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      expect(position.maxScrollExtent, greaterThan(0));

      position.jumpTo(position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(
        olderRequests,
        0,
        reason: 'layout and programmatic jumps do not load',
      );

      position.jumpTo(0);
      await tester.pumpAndSettle();
      await tester.drag(
        scrollable.first,
        Offset(0, -position.maxScrollExtent - 100),
      );
      await tester.pumpAndSettle();
      expect(olderRequests, 1);

      final viewport = tester.getRect(scrollable.first);
      for (final index in [58, 59]) {
        final tile = find.byWidgetPredicate(
          (widget) =>
              widget is StubeMediaTile && widget.item.id == _assetId(index),
        );
        expect(tile, findsOneWidget);
        final tileRect = tester.getRect(tile);
        expect(tileRect.top, greaterThanOrEqualTo(viewport.top));
        expect(tileRect.bottom, lessThanOrEqualTo(viewport.bottom));
      }

      await tester.pump();
      expect(
        olderRequests,
        1,
        reason: 'rebuilds at the boundary are coalesced',
      );

      await tester.drag(scrollable.first, const Offset(0, 180));
      await tester.pumpAndSettle();
      await tester.drag(
        scrollable.first,
        Offset(0, -position.maxScrollExtent - 100),
      );
      await tester.pumpAndSettle();
      expect(
        olderRequests,
        2,
        reason: 'leaving the boundary permits another request',
      );

      await tester.pumpWidget(buildGrid());
      expect(
        find.byKey(const ValueKey('photos-library-older-action')),
        findsNothing,
      );
      position.jumpTo(0);
      await tester.pumpAndSettle();
      await tester.drag(
        scrollable.first,
        Offset(0, -position.maxScrollExtent - 100),
      );
      await tester.pumpAndSettle();
      expect(olderRequests, 2, reason: 'null means this is the oldest month');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_exposes_older_action_to_keyboard_and_semantics_when_content_fits',
    (tester) async {
      tester.view.physicalSize = const Size(640, 1600);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      var actions = 0;
      void loadOlder() => actions++;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          supportedLocales: const [Locale('en', 'US')],
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: const TextScaler.linear(2)),
            child: child!,
          ),
          home: Scaffold(
            body: PhotosLibraryMonthGrid(
              bucketKey: '2026-04',
              items: _assets(1),
              onLoadOlder: loadOlder,
            ),
          ),
        ),
      );

      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      expect(
        tester
            .state<ScrollableState>(scrollable.first)
            .position
            .maxScrollExtent,
        0,
      );
      final olderButton = find.byKey(
        const ValueKey('photos-library-older-action'),
      );
      expect(olderButton, findsOneWidget);
      final semantics = tester.ensureSemantics();
      expect(
        tester
            .getSemantics(olderButton)
            .getSemanticsData()
            .hasAction(SemanticsAction.tap),
        isTrue,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(actions, 1);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_library_grid_only_loads_older_for_clamped_drag_not_later_programmatic_scroll',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      var olderRequests = 0;
      void loadOlder() => olderRequests++;
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(
            bucketKey: '2026-04',
            items: _assets(60),
            onLoadOlder: loadOlder,
          ),
          textScale: 2,
        ),
      );

      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      position.jumpTo(position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(olderRequests, 0, reason: 'programmatic reach does not load');

      await tester.drag(scrollable.first, const Offset(0, -120));
      await tester.pumpAndSettle();
      expect(olderRequests, 1, reason: 'a real drag at the clamped end loads');

      position.jumpTo(0);
      await tester.pumpAndSettle();
      final gesture = await tester.startGesture(
        tester.getCenter(scrollable.first),
      );
      await gesture.moveBy(const Offset(0, -50));
      await tester.pump();
      final programmaticScroll = position.animateTo(
        position.maxScrollExtent,
        duration: const Duration(seconds: 1),
        curve: Curves.linear,
      );
      await tester.pumpAndSettle();
      await programmaticScroll;
      await gesture.up();
      await tester.pumpAndSettle();
      expect(
        olderRequests,
        1,
        reason: 'an interrupted drag does not queue work',
      );

      expect(olderRequests, 1, reason: 'programmatic animation is not a drag');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_short_2x_content_allows_pull_to_refresh_without_loading_older',
    (tester) async {
      tester.view.physicalSize = const Size(640, 1600);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      var refreshes = 0;
      var olderRequests = 0;
      await tester.pumpWidget(
        app(
          RefreshIndicator(
            onRefresh: () async => refreshes++,
            child: PhotosLibraryMonthGrid(
              bucketKey: '2026-04',
              items: _assets(1),
              onLoadOlder: () => olderRequests++,
            ),
          ),
          textScale: 2,
        ),
      );

      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      expect(position.maxScrollExtent, 0);
      expect(
        find.byKey(const ValueKey('photos-library-older-action')),
        findsOneWidget,
      );
      await tester.drag(scrollable.first, const Offset(0, 180));
      await tester.pumpAndSettle();

      expect(refreshes, 1);
      expect(olderRequests, 0, reason: 'short content has no older boundary');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_ignores_older_callback_replaced_during_a_drag',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      var oldRequests = 0;
      var newRequests = 0;
      void oldCallback() => oldRequests++;
      void newCallback() => newRequests++;

      Widget buildGrid(VoidCallback? onLoadOlder) => app(
        PhotosLibraryMonthGrid(
          bucketKey: '2026-04',
          items: _assets(60),
          onLoadOlder: onLoadOlder,
        ),
        textScale: 2,
      );

      await tester.pumpWidget(buildGrid(oldCallback));
      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      final gesture = await tester.startGesture(
        tester.getCenter(scrollable.first),
      );
      await gesture.moveBy(const Offset(0, -80));
      await tester.pump();
      await tester.pumpWidget(buildGrid(newCallback));
      await gesture.moveBy(Offset(0, -position.maxScrollExtent - 200));
      await tester.pump();
      await gesture.up();
      await tester.pumpAndSettle();

      expect(oldRequests, 0);
      expect(
        newRequests,
        0,
        reason: 'the new callback did not own this gesture',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_formats_local_days_in_active_locale_without_timezone_conversion',
    (tester) async {
      final items = <PhotosTimelineBucketItem>[
        _asset(1, '2026-04-10T23:45:00-11:00'),
        _asset(2, '2026-04-10T08:30:00'),
        _asset(3, '2026-04-09T23:59:00Z'),
      ];
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
          locale: const Locale('fr', 'FR'),
        ),
      );

      expect(find.text('avril 2026'), findsOneWidget);
      expect(find.text('vendredi 10 avril 2026'), findsOneWidget);
      expect(find.text('jeudi 9 avril 2026'), findsOneWidget);
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .map((tile) => tile.item.id),
        [_assetId(1), _assetId(2), _assetId(3)],
      );
    },
  );

  testWidgets(
    'photos_library_grid_uses_loader_thumbnails_and_demands_only_visible_tiles',
    (tester) async {
      tester.view.physicalSize = const Size(390, 400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final image = MemoryImage(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
        ),
      );
      final demanded = <String>{};
      final items = <PhotosTimelineBucketItem>[
        for (var index = 0; index < 30; index++)
          _asset(
            index,
            '2026-04-${(10 - index ~/ 10).toString().padLeft(2, '0')}T12:00:00',
          ),
      ];
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(
            bucketKey: '2026-04',
            items: items,
            imageForAsset: (asset) => asset.id == _assetId(0) ? image : null,
            onThumbnailDemand: (asset) => demanded.add(asset.id),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final firstTile = tester.widget<StubeMediaTile>(
        find.byWidgetPredicate(
          (widget) => widget is StubeMediaTile && widget.item.id == _assetId(0),
        ),
      );
      expect(identical(firstTile.item.thumb, image), isTrue);
      final firstViewportIds = _visibleTileIds(tester);
      expect(demanded, firstViewportIds);
      expect(
        demanded.any((id) => int.parse(id.split('-').last, radix: 16) > 10),
        isFalse,
      );

      tester.view.physicalSize = const Size(390, 844);
      await tester.pump();
      await tester.pumpAndSettle();
      final resizedViewportIds = _visibleTileIds(tester);
      expect(resizedViewportIds.length, greaterThan(firstViewportIds.length));
      expect(demanded, resizedViewportIds);

      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      position.jumpTo(position.maxScrollExtent / 2);
      await tester.pumpAndSettle();
      final secondViewportIds = _visibleTileIds(tester);
      expect(secondViewportIds.difference(resizedViewportIds), isNotEmpty);
      expect(demanded, resizedViewportIds.union(secondViewportIds));
      expect(
        demanded.any((id) => int.parse(id.split('-').last, radix: 16) <= 10),
        isTrue,
      );
      expect(
        demanded.any((id) => int.parse(id.split('-').last, radix: 16) > 10),
        isTrue,
      );
    },
  );

  testWidgets(
    'photos_library_grid_deferred_visibility_refresh_is_safe_after_disposal',
    (tester) async {
      var scrollNotifications = 0;
      await tester.pumpWidget(
        app(
          NotificationListener<ScrollNotification>(
            onNotification: (_) {
              scrollNotifications++;
              return false;
            },
            child: PhotosLibraryMonthGrid(
              bucketKey: '2026-04',
              items: _assets(30),
              onThumbnailDemand: (_) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      tester.state<ScrollableState>(scrollable.first).position.jumpTo(1);
      expect(scrollNotifications, greaterThan(0));

      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('month_grid_tile_retry_overlay_disabled_and_enabled', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(640, 880);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final items = _assets(4);
    var retries = 0;
    await tester.pumpWidget(
      app(
        PhotosLibraryMonthGrid(
          bucketKey: '2026-04',
          items: items,
          retryForAsset: (item) => item.id == items[0].id
              ? const PhotosLibraryTileRetry()
              : item.id == items[1].id
              ? PhotosLibraryTileRetry(onRetry: () => retries++)
              : null,
        ),
        textScale: 2,
      ),
    );

    final buttons = find.widgetWithText(FilledButton, 'Retry');
    expect(buttons, findsNWidgets(2));
    expect(tester.widget<FilledButton>(buttons.at(0)).onPressed, isNull);
    expect(tester.widget<FilledButton>(buttons.at(1)).onPressed, isNotNull);
    expect(tester.takeException(), isNull, reason: 'no overflow at 2x text');
    await tester.ensureVisible(buttons.at(1));
    await tester.pump();
    expect(tester.getSize(buttons.at(1)).height, greaterThanOrEqualTo(48));
    await tester.tap(buttons.at(1));
    await tester.tap(buttons.at(0), warnIfMissed: false);
    expect(retries, 1, reason: 'the disabled one does nothing');
  });
}

Widget app(Widget page, {Locale? locale, double textScale = 1}) => MaterialApp(
  theme: StubeTheme.light(),
  locale: locale,
  localizationsDelegates: GlobalMaterialLocalizations.delegates,
  supportedLocales: const [
    Locale('en', 'US'),
    Locale('en', 'GB'),
    Locale('fr', 'FR'),
  ],
  builder: (context, child) => MediaQuery(
    data: MediaQuery.of(context)
        .copyWith(textScaler: TextScaler.linear(textScale)),
    child: child!,
  ),
  home: _GridTestShell(page: page),
);

Set<String> _visibleTileIds(WidgetTester tester) {
  final scrollable = find.descendant(
    of: find.byType(PhotosLibraryMonthGrid),
    matching: find.byType(Scrollable),
  );
  final viewport = tester.getRect(scrollable.first);
  return find
      .byType(StubeMediaTile)
      .evaluate()
      .where((element) {
        return tester.getRect(find.byWidget(element.widget)).overlaps(viewport);
      })
      .map((element) => (element.widget as StubeMediaTile).item.id)
      .toSet();
}

class _GridTestShell extends StatefulWidget {
  const _GridTestShell({required this.page});

  final Widget page;

  @override
  State<_GridTestShell> createState() => _GridTestShellState();
}

class _GridTestShellState extends State<_GridTestShell> {
  int _current = 0;

  @override
  Widget build(BuildContext context) => StubeScaffold(
    current: _current,
    onSelected: (index) => setState(() => _current = index),
    destinations: [
      StubeDestination(label: 'Library', icon: 'photos', page: widget.page),
      const StubeDestination(
        label: 'Albums',
        icon: 'photos',
        page: Center(child: Text('Albums')),
      ),
    ],
  );
}

List<PhotosTimelineBucketItem> _assets(int count) => List.generate(
  count,
  (index) => _asset(
    index,
    '2026-04-10T12:${(index % 60).toString().padLeft(2, '0')}:00',
  ),
);

PhotosTimelineBucketItem _asset(int index, String takenLocal) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: _assetId(index),
      kind: 'photo',
      takenLocal: takenLocal,
      thumbV: 'v1',
      thumbhash: null,
    );

String _assetId(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

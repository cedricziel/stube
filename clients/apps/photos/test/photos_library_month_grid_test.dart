import 'dart:convert';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_grid_viewport.dart';
import 'support/semantics_labels.dart';

void main() {
  testWidgets('library_keys_preserve_selection_on_a_narrow_pane', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 700);
    addTearDown(tester.view.reset);
    final items = _assets(10);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosLibraryMonthGrid(
            bucketKey: '2026-04',
            items: items,
            selectedIds: {items.first.id},
            onOpen: (_) => fail('resizing changed selection'),
          ),
        ),
      ),
    );
    final control = find.bySemanticsLabel('Photos per row');
    expect(tester.getSemantics(control).value, '2');
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.numpadSubtract);
    await tester.pumpAndSettle();
    expect(tester.getSemantics(control).value, '3');
    await tester.sendKeyEvent(LogicalKeyboardKey.numpadAdd);
    await tester.pumpAndSettle();
    expect(tester.getSemantics(control).value, '2');
    expect(
      tester.widget<StubeMediaTile>(find.byType(StubeMediaTile).first).selected,
      isTrue,
    );
  });

  testWidgets('library_pinch_keeps_top_photo_without_opening_it', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 700);
    addTearDown(tester.view.reset);
    final items = _assets(180);
    var opened = 0;
    var retries = 0;
    Widget grid() => app(
      PhotosLibraryMonthGrid(
        bucketKey: '2026-04',
        items: items,
        onOpen: (_) => opened++,
        retryForAsset: (item) => item.id == _assetId(8)
            ? PhotosLibraryTileRetry(onRetry: () => retries++)
            : null,
      ),
    );
    await tester.pumpWidget(grid());
    final view = find.byType(PhotosLibraryMonthGrid);
    final centre = tester.getCenter(view);
    Finder tile(int i) =>
        find.byKey(ValueKey('photos-library-item-${_assetId(i)}'));
    Future<void> pinch(double from, double to) async {
      final left = await tester.createGesture();
      final right = await tester.createGesture();
      await left.down(centre - Offset(from, 0));
      await right.down(centre + Offset(from, 0));
      await tester.pump();
      await left.moveTo(centre - Offset(to, 0));
      await tester.pump();
      await right.moveTo(centre + Offset(to, 0));
      await tester.pump();
      await left.up();
      await right.up();
      await tester.pumpAndSettle();
    }

    await pinch(100, 20);
    expect(tester.getTopLeft(tile(4)).dy, tester.getTopLeft(tile(0)).dy);
    expect(
      tester.getTopLeft(tile(5)).dy,
      greaterThan(tester.getTopLeft(tile(0)).dy),
    );
    await pinch(100, 20);
    expect(tester.getTopLeft(tile(6)).dy, tester.getTopLeft(tile(0)).dy);
    await tester.tap(find.byIcon(Icons.refresh));
    await tester.pumpAndSettle();
    expect(retries, 1);
    tester.view.physicalSize = const Size(610, 700);
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(tile(4)).dy, tester.getTopLeft(tile(0)).dy);
    expect(
      tester.getTopLeft(tile(5)).dy,
      greaterThan(tester.getTopLeft(tile(0)).dy),
    );
    tester.view.physicalSize = const Size(390, 700);
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(tile(3)).dy,
      greaterThan(tester.getTopLeft(tile(0)).dy),
    );
    await pinch(100, 20);
    await pinch(100, 20);
    await tester.drag(view, const Offset(0, -320));
    await tester.pumpAndSettle();
    final top = tester.getTopLeft(view).dy;
    // The photo kept in place is in the first row that is at least half in view.
    final first = List.generate(180, (i) => i).firstWhere(
      (i) =>
          tile(i).evaluate().isNotEmpty &&
          tester.getBottomLeft(tile(i)).dy - top >
              tester.getSize(tile(i)).height / 2,
    );
    final before = tester.getRect(tile(first));
    await pinch(20, 100);
    expect(tester.getRect(tile(first)).width, greaterThan(before.width));
    expect(tester.getRect(tile(first)).top, closeTo(before.top, 0.1));
    expect(tester.getRect(tile(first)).bottom, greaterThan(top));
    items.removeAt(first);
    await tester.pumpWidget(grid());
    await pinch(20, 100);
    expect(tile(first), findsNothing);
    expect(opened, 0);
  });

  testWidgets('month_reflow_keeps_the_same_photo_at_the_top', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1100, 800);
    addTearDown(tester.view.reset);
    final items = _assets(240);
    for (var i = 0; i < 12; i++) {
      items[i] = _asset(i, '2026-04-11T12:00:00');
    }
    Finder tile(int index) =>
        find.byKey(ValueKey('photos-library-item-${items[index].id}'));
    Future<void> resize(double width) async {
      await tester.pumpWidget(
        app(
          Center(
            child: SizedBox(
              width: width,
              child: PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    await resize(390);
    final scroll = find.descendant(
      of: find.byType(PhotosLibraryMonthGrid),
      matching: find.byType(Scrollable),
    );
    ScrollPosition position() => tester.state<ScrollableState>(scroll).position;
    final top = tester.getTopLeft(scroll).dy;
    // The second day starts at item 12. Leave part of its heading visible.
    position().jumpTo(tester.getTopLeft(tile(12)).dy - top - 24);
    await tester.pumpAndSettle();
    for (final width in [840.0, 390.0]) {
      await resize(width);
      expect(tester.getTopLeft(tile(12)).dy, closeTo(top + 24, 1));
    }

    // Stop halfway through the gap before the next row.
    position().jumpTo(
      position().pixels + tester.getTopLeft(tile(15)).dy - top - 2,
    );
    await tester.pumpAndSettle();
    await resize(560);
    expect(tester.getTopLeft(tile(15)).dy, closeTo(top + 2, 0.1));
    await resize(390);

    position().jumpTo(1500);
    await tester.pumpAndSettle();
    position().jumpTo(
      position().pixels + tester.getTopLeft(tile(39)).dy - top + 20,
    );
    await tester.pumpAndSettle();
    for (final width in [560.0, 390.0, 600.0, 800.0, 840.0, 390.0]) {
      await resize(width);
      expect(tile(39), findsOneWidget);
      expect(tester.getTopLeft(tile(39)).dy, closeTo(top - 20, 1));
    }

    final offset = position().pixels;
    items.removeAt(39);
    await resize(600);
    expect(
      find.byKey(ValueKey('photos-library-item-${_assetId(39)}')),
      findsNothing,
    );
    expect(position().pixels, offset);
  });

  testWidgets('month_keeps_the_photo_in_view_when_a_row_is_added_above', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 800);
    addTearDown(tester.view.reset);
    var items = _assets(240);
    Finder tile(PhotosTimelineBucketItem item) =>
        find.byKey(ValueKey('photos-library-item-${item.id}'));
    Future<void> show() async {
      await tester.pumpWidget(
        app(PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items)),
      );
      await tester.pumpAndSettle();
    }

    await show();
    final scroll = find.descendant(
      of: find.byType(PhotosLibraryMonthGrid),
      matching: find.byType(Scrollable),
    );
    ScrollPosition position() => tester.state<ScrollableState>(scroll).position;

    // At the top, a new row stays out of the way: the person sees it.
    items = [for (var i = 0; i < 3; i++) _asset(1000 + i, _april10), ...items];
    await show();
    expect(position().pixels, 0);
    items = items.sublist(3);
    await show();

    // Scrolled down, three new photos (one full row) must not push the
    // photo being looked at.
    position().jumpTo(position().pixels + 600);
    await tester.pumpAndSettle();
    final viewportTop = tester.getTopLeft(scroll).dy;
    // The photo at the top of what is on the screen.
    final watched = items.firstWhere(
      (item) =>
          tile(item).evaluate().isNotEmpty &&
          tester.getTopLeft(tile(item)).dy >= viewportTop,
    );
    final before = tester.getTopLeft(tile(watched)).dy;
    items = [for (var i = 0; i < 3; i++) _asset(1000 + i, _april10), ...items];
    await show();
    expect(tester.getTopLeft(tile(watched)).dy, closeTo(before, 1));

    // One photo (a partial row) shifts every later tile by one place.
    items = [_asset(2000, _april10), ...items];
    await show();
    expect(tester.getTopLeft(tile(watched)).dy, closeTo(before, 1));
  });

  for (final above in [false, true]) {
    testWidgets(
      'month_keeps_a_fling_going_when_photos_are_added_${above ? 'above' : 'below'}',
      (tester) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = const Size(390, 800);
        addTearDown(tester.view.reset);
        var items = _assets(240);
        Future<void> show() => tester.pumpWidget(
          app(PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items)),
        );

        await show();
        await tester.pumpAndSettle();
        final scroll = find.descendant(
          of: find.byType(PhotosLibraryMonthGrid),
          matching: find.byType(Scrollable),
        );
        final position = tester.state<ScrollableState>(scroll).position;
        position.jumpTo(600);
        await tester.pumpAndSettle();

        var ended = false;
        position.isScrollingNotifier.addListener(() {
          if (!position.isScrollingNotifier.value) ended = true;
        });
        await tester.fling(scroll, const Offset(0, -300), 3000);
        await tester.pump(const Duration(milliseconds: 50));
        expect(position.isScrollingNotifier.value, isTrue);
        final flung = position.pixels;

        items = above
            ? [for (var i = 0; i < 3; i++) _asset(1000 + i, _april10), ...items]
            : [
                ...items,
                for (var i = 0; i < 3; i++) _asset(1000 + i, _april10),
              ];
        await show();
        await tester.pump(const Duration(milliseconds: 50));
        await tester.pump(const Duration(milliseconds: 50));

        expect(ended, isFalse);
        expect(position.isScrollingNotifier.value, isTrue);
        expect(position.pixels, greaterThan(flung));
        await tester.pumpAndSettle();
      },
    );
  }

  testWidgets(
    'month_does_not_nudge_a_resting_list_when_photos_are_added_below',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(390, 800);
      addTearDown(tester.view.reset);
      var items = _assets(240);
      Future<void> show() async {
        await tester.pumpWidget(
          app(PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items)),
        );
        await tester.pumpAndSettle();
      }

      await show();
      final scroll = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scroll).position;
      position.jumpTo(600.004);
      await tester.pumpAndSettle();
      var scrolls = 0;
      position.addListener(() => scrolls++);

      items = [...items, _asset(1000, _april10)];
      await show();

      expect(scrolls, 0);
      expect(position.pixels, 600.004);
    },
  );

  testWidgets('library_month_reflows_with_content_width', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1100, 900);
    addTearDown(tester.view.reset);
    final items = _assets(24);
    final grid = PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items);
    Rect tile(int index) => tester.getRect(
      find.byKey(ValueKey('photos-library-item-${items[index].id}')),
    );

    for (final (width, columns) in [
      (390, 3),
      (600, 5),
      (840, 7),
      (390, 3),
      (320, 2),
    ]) {
      await tester.pumpWidget(
        app(
          Center(
            child: SizedBox(width: width.toDouble(), child: grid),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final first = tile(0);
      for (var i = 1; i < columns; i++) {
        expect(tile(i).top, first.top, reason: 'item $i at $width');
        expect(tile(i).left, greaterThan(tile(i - 1).right));
      }
      expect(tile(columns).left, first.left);
      expect(tile(columns).top, greaterThan(first.bottom));
    }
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
      final semantics = tester.ensureSemantics();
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

      final localizations = MaterialLocalizations.of(
        tester.element(find.byType(PhotosLibraryMonthGrid)),
      );
      expect(find.text('avril 2026'), findsOneWidget);
      for (final (day, full) in [
        (DateTime(2026, 4, 10), 'vendredi 10 avril 2026'),
        (DateTime(2026, 4, 9), 'jeudi 9 avril 2026'),
      ]) {
        final compact = localizations.formatMediumDate(day);
        expect(compact, isNot(full));
        expect(find.text(compact), findsOneWidget);
        expect(find.text(full), findsNothing);
        expect(localizations.formatFullDate(day), full);
        expect(headerLabels(tester), contains(full));
        expect(
          headerLabels(tester).where((label) => label == full),
          hasLength(1),
        );
        expect(semanticLabels(tester), isNot(contains(compact)));
      }
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .map((tile) => tile.item.id),
        [_assetId(1), _assetId(2), _assetId(3)],
      );
      semantics.dispose();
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
      final firstViewportIds = visibleTileIds(tester);
      expect(demanded, firstViewportIds);
      expect(
        demanded.any((id) => int.parse(id.split('-').last, radix: 16) > 10),
        isFalse,
      );

      tester.view.physicalSize = const Size(390, 844);
      await tester.pump();
      await tester.pumpAndSettle();
      final resizedViewportIds = visibleTileIds(tester);
      expect(resizedViewportIds.length, greaterThan(firstViewportIds.length));
      expect(demanded, resizedViewportIds);

      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      position.jumpTo(position.maxScrollExtent / 2);
      await tester.pumpAndSettle();
      final secondViewportIds = visibleTileIds(tester);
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
  testWidgets(
    'photos_library_grid_day_heading_is_compact_with_full_date_for_readers',
    (tester) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(
            bucketKey: '2026-07',
            items: [
              _asset(0, '2026-07-05T09:00:00'),
              _asset(1, '2026-07-04T09:00:00'),
            ],
          ),
          locale: const Locale('en', 'US'),
        ),
      );

      expect(find.text('Sun, Jul 5'), findsOneWidget);
      expect(find.text('Sat, Jul 4'), findsOneWidget);
      expect(find.text('Sunday, July 5, 2026'), findsNothing);
      final headers = headerLabels(tester);
      expect(headers.where((l) => l == 'Sunday, July 5, 2026'), hasLength(1));
      expect(headers.where((l) => l == 'Saturday, July 4, 2026'), hasLength(1));
      expect(
        semanticLabels(tester).where((l) => l.contains('Sun, Jul 5')),
        isEmpty,
        reason: 'the compact form is visual only, so it is not read twice',
      );
      expect(
        tester.widget<Text>(find.text('Sun, Jul 5')).style,
        Theme.of(tester.element(find.text('Sun, Jul 5'))).textTheme.titleSmall,
      );
      semantics.dispose();
    },
  );

  testWidgets('photos_library_grid_month_count_is_the_rendered_tile_count', (
    tester,
  ) async {
    Widget grid(List<PhotosTimelineBucketItem> items) => app(
      PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
      locale: const Locale('en', 'US'),
    );
    final count = find.byKey(const ValueKey('photos-library-month-count'));
    final heading = find.byKey(const ValueKey('photos-library-month-heading'));

    await tester.pumpWidget(grid(_assets(4)));
    expect(tester.widget<Text>(count).data, '4 items');
    expect(tester.widget<Text>(heading).data, 'April 2026');
    expect(
      tester.widget<Text>(count).style,
      Theme.of(tester.element(count)).textTheme.bodySmall,
    );
    expect(
      tester.getTopLeft(count).dy,
      greaterThan(tester.getTopLeft(heading).dy),
    );

    await tester.pumpWidget(grid(_assets(3)));
    expect(
      tester.widget<Text>(count).data,
      '3 items',
      reason: 'a dropped tile lowers the count',
    );

    await tester.pumpWidget(grid(_assets(1)));
    expect(tester.widget<Text>(count).data, '1 item');

    await tester.pumpWidget(
      grid([...(_assets(2)), _video(2, '2026-03-01T10:00:00')]),
    );
    expect(
      tester.widget<Text>(count).data,
      '3 items',
      reason: 'videos are items, whatever the day',
    );

    await tester.pumpWidget(grid(_assets(1200)));
    expect(tester.widget<Text>(count).data, '1,200 items');
  });

  testWidgets('photos_library_grid_badges_come_from_the_timeline_fields', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view.physicalSize = const Size(390, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final opened = <String>[];
    final items = <PhotosTimelineBucketItem>[
      _badged(0, 'photo'),
      _badged(1, 'photo', favourite: true, hasMotion: true),
      _badged(2, 'video', durationMs: 24000, hasMotion: true),
      _badged(3, 'video', durationMs: 65000, favourite: true),
      _badged(4, 'video'),
      _badged(5, 'video', durationMs: 0),
      _badged(6, 'photo', durationMs: 5000),
      _badged(7, 'video', durationMs: -1000),
    ];
    await tester.pumpWidget(
      app(
        PhotosLibraryMonthGrid(
          bucketKey: '2026-07',
          items: items,
          onOpen: (item) => opened.add(item.id),
        ),
        locale: const Locale('en', 'US'),
      ),
    );

    Finder tile(int index) => find.byWidgetPredicate(
      (widget) => widget is StubeMediaTile && widget.item.id == _assetId(index),
    );
    Finder within(int index, Key key) =>
        find.descendant(of: tile(index), matching: find.byKey(key));
    String label(int index) => tester
        .getSemantics(
          find.byKey(ValueKey('photos-library-item-${_assetId(index)}')),
        )
        .label;

    expect(
      find.byKey(StubeMediaTile.favouriteBadgeKey),
      findsNWidgets(2),
      reason: 'only the favourites have a heart',
    );
    expect(within(1, StubeMediaTile.favouriteBadgeKey), findsOneWidget);
    expect(within(3, StubeMediaTile.favouriteBadgeKey), findsOneWidget);
    expect(within(0, StubeMediaTile.favouriteBadgeKey), findsNothing);

    expect(
      find.byKey(StubeMediaTile.durationBadgeKey),
      findsNWidgets(2),
      reason: 'only videos with a positive length show one',
    );
    expect(
      find.descendant(of: tile(2), matching: find.text('0:24')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: tile(3), matching: find.text('1:05')),
      findsOneWidget,
    );
    expect(find.text('0:05'), findsNothing, reason: 'a photo has no length');
    for (final index in [4, 5, 7]) {
      expect(within(index, StubeMediaTile.durationBadgeKey), findsNothing);
      expect(
        find.descendant(
          of: tile(index),
          matching: find.byWidgetPredicate(
            (widget) => widget is StubeIcon && widget.name == 'play',
          ),
        ),
        findsOneWidget,
        reason: 'the play glyph stays without a length',
      );
    }

    const day = 'Sunday, July 5, 2026';
    expect(label(0), 'Open photo, $day');
    expect(label(1), 'Open photo, $day, motion photo, favourite');
    expect(find.byIcon(Icons.motion_photos_on), findsOneWidget);
    expect(label(2), '$day, video, 24 seconds');
    expect(label(3), '$day, video, 1 minute 5 seconds, favourite');
    expect(label(4), '$day, video');
    expect(label(5), '$day, video');
    expect(label(6), 'Open photo, $day');
    expect(label(7), '$day, video');

    await tester.tap(find.byKey(StubeMediaTile.favouriteBadgeKey).first);
    await tester.tap(tile(3), warnIfMissed: false);
    await tester.tap(find.byKey(StubeMediaTile.durationBadgeKey).first);
    await tester.tap(tile(0));
    expect(opened, [
      _assetId(1),
      _assetId(0),
    ], reason: 'photos open as before, videos never do, badges add nothing');
    semantics.dispose();
  });

  testWidgets('photos_library_grid_heading_keeps_its_focus_node_and_text', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      app(
        PhotosLibraryMonthGrid(
          bucketKey: '2026-04',
          items: _assets(3),
          headingFocus: focus,
        ),
      ),
    );

    focus.requestFocus();
    await tester.pump();
    expect(focus.hasFocus, isTrue);
    expect(focus.skipTraversal, isTrue, reason: 'never a tab stop');
    final heading = find.byKey(const ValueKey('photos-library-month-heading'));
    expect(tester.widget<Text>(heading).data, 'April 2026');
    expect(
      find.ancestor(
        of: heading,
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is Focus &&
              widget.focusNode == focus &&
              widget.skipTraversal,
        ),
      ),
      findsOneWidget,
    );
  });

  testWidgets('photos_library_grid_month_count_uses_the_locale_number_format', (
    tester,
  ) async {
    await tester.pumpWidget(
      app(
        PhotosLibraryMonthGrid(bucketKey: '2026-04', items: _assets(1200)),
        locale: const Locale('fr', 'FR'),
      ),
    );

    final text = tester
        .widget<Text>(find.byKey(const ValueKey('photos-library-month-count')))
        .data!;
    final localizations = MaterialLocalizations.of(
      tester.element(find.byType(PhotosLibraryMonthGrid)),
    );
    expect(text, '${localizations.formatDecimal(1200)} items');
    expect(text, isNot('1,200 items'));
  });

  testWidgets(
    'photos_library_grid_compact_height_shares_the_heading_row_with_the_count',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(bucketKey: '2026-04', items: _assets(6)),
          locale: const Locale('en', 'GB'),
        ),
      );
      final heading = tester.getRect(
        find.byKey(const ValueKey('photos-library-month-heading')),
      );
      final count = tester.getRect(
        find.byKey(const ValueKey('photos-library-month-count')),
      );
      expect(count.left, greaterThanOrEqualTo(heading.right));
      expect(count.top, lessThan(heading.bottom));
      expect(count.bottom, greaterThan(heading.top));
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

PhotosTimelineBucketItem _badged(
  int index,
  String kind, {
  bool favourite = false,
  bool hasMotion = false,
  int? durationMs,
}) => PhotosTimelineBucketItem(
  archived: false,
  durationMs: durationMs,
  favourite: favourite,
  hasMotion: hasMotion,
  id: _assetId(index),
  kind: kind,
  takenLocal: '2026-07-05T09:${index.toString().padLeft(2, '0')}:00',
  thumbV: 'v1',
  thumbhash: null,
);

const _april10 = '2026-04-10T12:59:00';

String _assetId(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

PhotosTimelineBucketItem _video(int index, String takenLocal) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: _assetId(index),
      kind: 'video',
      takenLocal: takenLocal,
      thumbV: 'v1',
      thumbhash: null,
    );

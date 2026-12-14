import 'dart:convert';

import 'package:flutter/semantics.dart';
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
    'photos_library_grid_320dp_two_columns_compacts_heading_and_keeps_last_row_reachable',
    (tester) async {
      tester.view.physicalSize = const Size(640, 880);
      tester.view.devicePixelRatio = 2;
      addTearDown(tester.view.reset);
      final items = _assets(90);
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
          locale: const Locale('en', 'GB'),
          textScale: 2,
        ),
      );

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

      final lastTile = find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == _assetId(89),
      );
      expect(lastTile, findsOneWidget);
      final tileSize = tester.getSize(lastTile);
      expect(tileSize.width, closeTo(tileSize.height, 0.01));
      expect(
        tester.getBottomLeft(lastTile).dy,
        lessThanOrEqualTo(tester.getTopLeft(find.byType(NavigationBar)).dy),
      );
      expect(find.text('Library'), findsOneWidget);
      expect(find.text('Friday, 10 April 2026'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_grid_groups_local_days_without_timezone_conversion',
    (tester) async {
      final items = <PhotosTimelineBucketItem>[
        _asset(1, '2026-04-10T23:45:00-11:00'),
        _asset(2, '2026-04-10T08:30:00'),
        _asset(3, '2026-04-09T23:59:00Z'),
      ];
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
          locale: const Locale('en', 'GB'),
        ),
      );

      final localizations = MaterialLocalizations.of(
        tester.element(find.byType(PhotosLibraryMonthGrid)),
      );
      final headings = find.byType(Text).evaluate().where((element) {
        final text = (element.widget as Text).data;
        return text == localizations.formatFullDate(DateTime(2026, 4, 10)) ||
            text == localizations.formatFullDate(DateTime(2026, 4, 9));
      });
      expect(headings.map((element) => (element.widget as Text).data), [
        localizations.formatFullDate(DateTime(2026, 4, 10)),
        localizations.formatFullDate(DateTime(2026, 4, 9)),
      ]);
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .map((tile) => tile.item.id),
        [_assetId(1), _assetId(2), _assetId(3)],
      );
    },
  );

  testWidgets(
    'photos_library_grid_uses_loader_thumbnails_and_demands_mounted_items',
    (tester) async {
      final image = MemoryImage(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
        ),
      );
      final demanded = <String>[];
      await tester.pumpWidget(
        app(
          PhotosLibraryMonthGrid(
            bucketKey: '2026-04',
            items: _assets(300),
            imageForAsset: (asset) => asset.id == _assetId(0) ? image : null,
            onThumbnailDemand: (asset) => demanded.add(asset.id),
          ),
        ),
      );
      await tester.pump();

      final firstTile = tester.widget<StubeMediaTile>(
        find.byWidgetPredicate(
          (widget) => widget is StubeMediaTile && widget.item.id == _assetId(0),
        ),
      );
      expect(identical(firstTile.item.thumb, image), isTrue);
      expect(demanded, contains(_assetId(0)));
      expect(demanded.toSet().length, lessThan(300));
    },
  );
}

Widget app(Widget page, {Locale? locale, double textScale = 1}) => MaterialApp(
  theme: StubeTheme.light(),
  locale: locale,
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

String _assetId(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

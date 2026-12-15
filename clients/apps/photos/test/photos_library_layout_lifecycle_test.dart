import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_grid.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('photos_library_grid_390dp_three_square_columns', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester, const Size(390, 844), _assets(6));

    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    final third = tester.getRect(tiles.at(2));
    final fourth = tester.getRect(tiles.at(3));
    expect(first.left, 20);
    expect(first.width, closeTo(114, 0.1));
    expect(first.width, closeTo(first.height, 0.01));
    expect(second.left - first.right, closeTo(4, 0.01));
    expect(third.left - second.right, closeTo(4, 0.01));
    expect(third.right, closeTo(390 - 20, 0.01));
    expect(fourth.left, first.left);
    expect(fourth.top - first.bottom, closeTo(4, 0.01));
    final data = tester.getSemantics(tiles.at(0)).getSemanticsData();
    expect(data.hasAction(SemanticsAction.tap), isFalse);
    semantics.dispose();
  });

  testWidgets(
    'photos_library_grid_320dp_two_columns_and_reachable_navigation',
    (tester) async {
      final items = [
        for (var i = 0; i < 4; i++) _asset(i, '2026-04-10T12:0$i:00'),
        for (var i = 4; i < 7; i++) _asset(i, '2026-04-09T12:0$i:00'),
      ];
      final semantics = tester.ensureSemantics();

      await _pump(tester, const Size(320, 800), items);
      final theme = Theme.of(
        tester.element(find.byType(PhotosLibraryMonthGrid)),
      ).textTheme;
      expect(_headingStyle(tester), theme.headlineSmall);

      final tiles = find.byType(StubeMediaTile);
      final rects = [for (var i = 0; i < 7; i++) tester.getRect(tiles.at(i))];
      expect(rects[0].left, 20);
      expect(rects[0].width, closeTo(138, 0.1));
      expect(rects[0].width, closeTo(rects[0].height, 0.01));
      expect(rects[1].left - rects[0].right, closeTo(4, 0.01));
      expect(rects[1].right, closeTo(320 - 20, 0.01));
      expect(rects[1].top, rects[0].top);
      expect(rects[2].left, rects[0].left);
      expect(rects[2].top - rects[0].bottom, closeTo(4, 0.01));

      final month = tester.getRect(find.text('April 2026'));
      final friday = find.text('Friday, 10 April 2026');
      final thursday = find.text('Thursday, 9 April 2026');
      expect(month.bottom, lessThanOrEqualTo(tester.getRect(friday).top));
      expect(tester.getRect(friday).bottom, lessThanOrEqualTo(rects[0].top));
      expect(rects[3].bottom, lessThanOrEqualTo(tester.getRect(thursday).top));
      expect(tester.getRect(thursday).bottom, lessThanOrEqualTo(rects[4].top));
      for (final day in [friday, thursday]) {
        final data = tester.getSemantics(day).getSemanticsData();
        expect(data.flagsCollection.isHeader, isTrue);
      }

      await _pump(tester, const Size(320, 400), items);
      expect(_headingStyle(tester), theme.titleMedium);
      expect(find.byType(StubeMediaTile), findsWidgets);

      final bar = find.byType(NavigationBar);
      await tester.tap(find.descendant(of: bar, matching: find.text('Albums')));
      await tester.pumpAndSettle();
      expect(find.text('Albums slot'), findsOneWidget);
      await tester.tap(
        find.descendant(of: bar, matching: find.text('Library')),
      );
      await tester.pumpAndSettle();
      expect(find.byType(PhotosLibraryMonthGrid), findsOneWidget);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
  );

  testWidgets('photos_library_short_height_keeps_last_row_above_bar', (
    tester,
  ) async {
    final items = _assets(90);
    await _pump(tester, const Size(320, 480), items);

    final scrollable = find.descendant(
      of: find.byType(PhotosLibraryMonthGrid),
      matching: find.byType(Scrollable),
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pump();

    final viewport = tester.getRect(scrollable.first);
    final barTop = tester.getTopLeft(find.byType(NavigationBar)).dy;
    expect(viewport.bottom, lessThanOrEqualTo(barTop));
    for (final index in [88, 89]) {
      final tile = find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == _id(index),
      );
      expect(tile, findsOneWidget);
      final rect = tester.getRect(tile);
      expect(rect.top, greaterThanOrEqualTo(viewport.top));
      expect(rect.bottom, lessThanOrEqualTo(viewport.bottom));
      expect(rect.bottom, lessThanOrEqualTo(barTop));
    }
  });
}

Future<void> _pump(
  WidgetTester tester,
  Size size,
  List<PhotosTimelineBucketItem> items,
) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      locale: const Locale('en', 'GB'),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('en', 'GB')],
      home: PhotosLibraryNavigation(
        library: PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
        albums: const Center(child: Text('Albums slot')),
        accountName: 'Alex',
        onAccount: () {},
      ),
    ),
  );
  await tester.pumpAndSettle();
}

TextStyle? _headingStyle(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const ValueKey('photos-library-month-heading')))
    .style;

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
      id: _id(index),
      kind: 'photo',
      takenLocal: takenLocal,
      thumbV: 'v1',
      thumbhash: null,
    );

String _id(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

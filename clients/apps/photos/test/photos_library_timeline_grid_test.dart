import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

String _id(String month, int index) =>
    'stube:photos:asset:$month-${index.toString().padLeft(4, '0')}';

List<PhotosTimelineBucketItem> _items(
  String month,
  int count, {
  int from = 0,
}) => [
  for (var i = from; i < from + count; i++)
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: _id(month, i),
      kind: 'photo',
      takenLocal: '$month-05T12:00:00',
      thumbV: 'v1',
    ),
];

PhotosLibraryTimelineMonth _month(
  String key,
  int count, {
  List<PhotosTimelineBucketItem>? items,
}) => PhotosLibraryTimelineMonth(key, count: count, items: items);

PhotosLibraryTimelineMonth _full(String key, int count) =>
    _month(key, count, items: _items(key, count));

Widget _app(Widget child) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(body: child),
);

void _phone(WidgetTester tester, {double width = 390}) {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = Size(width, 700);
  addTearDown(tester.view.reset);
}

Finder _tile(String month, int index) =>
    find.byKey(ValueKey('photos-library-item-${_id(month, index)}'));

ScrollController _controller(WidgetTester tester) =>
    tester.widget<CustomScrollView>(find.byType(CustomScrollView)).controller!;

void main() {
  testWidgets('scrolls_from_one_month_into_the_next', (tester) async {
    _phone(tester);
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [_full('2019-07', 3), _full('2019-06', 3)],
        ),
      ),
    );

    expect(find.text('July 2019'), findsOneWidget);
    expect(find.text('June 2019'), findsOneWidget);
    expect(_tile('2019-07', 0), findsOneWidget);
    expect(_tile('2019-06', 0), findsOneWidget);
    expect(find.text('Newer'), findsNothing);
    expect(find.text('Older'), findsNothing);
  });

  testWidgets('a_header_scrolls_with_the_list_and_months_are_still_found', (
    tester,
  ) async {
    _phone(tester);
    final tileReturn = PhotosLibraryTileReturn();
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [_full('2019-07', 60), _full('2019-06', 60)],
          header: const SizedBox(height: 300, child: Text('above')),
          tileReturn: tileReturn,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('above'), findsOneWidget);

    tileReturn.showMonth!('2019-06');
    await tester.pumpAndSettle();
    expect(
      tester.getTopLeft(find.text('June 2019')).dy,
      inInclusiveRange(0, 40),
    );
    expect(find.text('above'), findsNothing);

    tileReturn.showMonth!('2019-07');
    await tester.pumpAndSettle();
    expect(find.text('above'), findsOneWidget);
  });

  testWidgets('an_unloaded_month_holds_its_place', (tester) async {
    _phone(tester);
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [_month('2019-07', 300), _full('2019-06', 3)],
        ),
      ),
    );

    expect(find.text('July 2019'), findsOneWidget);
    expect(find.text('300 items'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
    // A hundred rows of three lie between the two headings.
    expect(find.text('June 2019'), findsNothing);
    expect(_controller(tester).position.maxScrollExtent, greaterThan(10000));
  });

  testWidgets('an_unloaded_month_shows_empty_tiles', (tester) async {
    _phone(tester);
    await tester.pumpWidget(
      _app(PhotosLibraryTimelineGrid(months: [_month('2019-07', 3)])),
    );

    final tiles = find.descendant(
      of: find.byType(CustomScrollView),
      matching: find.byType(ColoredBox),
    );
    expect(tiles, findsNWidgets(3));
    for (var i = 0; i < 3; i++) {
      final size = tester.getSize(tiles.at(i));
      expect(size.width, greaterThan(100));
      expect(size.height, size.width);
    }
  });

  testWidgets('a_body_arriving_above_does_not_move_the_view', (tester) async {
    _phone(tester);
    Widget grid(PhotosLibraryTimelineMonth july) =>
        _app(PhotosLibraryTimelineGrid(months: [july, _full('2019-06', 60)]));
    await tester.pumpWidget(grid(_month('2019-07', 90)));
    final position = _controller(tester).position;
    // Down into June, under the room July holds.
    _controller(tester).jumpTo(position.maxScrollExtent - 800);
    await tester.pumpAndSettle();
    final shown = find.byType(StubeMediaTile).hitTestable();
    final top = tester.getTopLeft(shown.first);
    final first = tester.widget<StubeMediaTile>(shown.first).item.id;

    // Two days make July a heading taller than its estimate.
    final july = [
      ..._items('2019-07', 45),
      for (final item in _items('2019-07', 45, from: 45))
        PhotosTimelineBucketItem(
          archived: false,
          favourite: false,
          hasMotion: false,
          id: item.id,
          kind: 'photo',
          takenLocal: '2019-07-01T12:00:00',
          thumbV: 'v1',
        ),
    ];
    await tester.pumpWidget(grid(_month('2019-07', 90, items: july)));
    await tester.pump();

    final after = find.byKey(ValueKey('photos-library-item-$first'));
    expect(
      tester.getTopLeft(
        find.descendant(of: after, matching: find.byType(StubeMediaTile)),
      ),
      top,
    );
  });

  testWidgets('new_photos_at_the_top_do_not_move_the_view', (tester) async {
    _phone(tester);
    Widget grid(int newest) => _app(
      PhotosLibraryTimelineGrid(
        months: [
          if (newest > 0) _full('2019-07', newest),
          _full('2019-06', 90),
        ],
      ),
    );
    await tester.pumpWidget(grid(0));
    _controller(tester).jumpTo(600);
    await tester.pumpAndSettle();
    final photo = _tile('2019-06', 15);
    final top = tester.getTopLeft(photo);

    await tester.pumpWidget(grid(12));
    await tester.pump();

    expect(tester.getTopLeft(photo), offsetMoreOrLessEquals(top));
  });

  testWidgets('at_the_newest_end_new_photos_show', (tester) async {
    _phone(tester);
    Widget grid(int newest) => _app(
      PhotosLibraryTimelineGrid(
        months: [
          if (newest > 0) _full('2019-07', newest),
          _full('2019-06', 90),
        ],
      ),
    );
    await tester.pumpWidget(grid(0));
    await tester.pumpWidget(grid(3));
    await tester.pumpAndSettle();

    expect(_controller(tester).offset, 0);
    expect(find.text('July 2019'), findsOneWidget);
  });

  testWidgets('photos_per_row_keeps_the_top_photo', (tester) async {
    _phone(tester);
    await tester.pumpWidget(
      _app(PhotosLibraryTimelineGrid(months: [_full('2019-06', 200)])),
    );
    // Rows of three are 118 high and 4 apart: row 10 starts the view.
    _controller(tester).jumpTo(1300);
    await tester.pumpAndSettle();
    final shown = find.byType(StubeMediaTile).hitTestable();
    final first = tester.widget<StubeMediaTile>(shown.first).item.id;

    tester.semantics.performAction(
      find.semantics.byLabel('Photos per row'),
      SemanticsAction.increase,
    );
    await tester.pumpAndSettle();

    final moved = find.byKey(ValueKey('photos-library-item-$first'));
    expect(moved, findsOneWidget);
    expect(tester.getRect(moved).top, lessThan(100));
    expect(tester.getRect(moved).bottom, greaterThan(0));
  });

  testWidgets('names_the_months_in_view', (tester) async {
    _phone(tester);
    final seen = <(String, String)>[];
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [
            _month('2019-07', 90),
            _month('2019-06', 90),
            _month('2019-05', 3),
          ],
          onMonthsInView: (newest, oldest) => seen.add((newest, oldest)),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(seen, [('2019-07', '2019-07')]);

    _controller(tester).jumpTo(_controller(tester).position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(seen.last, ('2019-06', '2019-05'));
  });

  testWidgets('the_bar_names_the_top_month_once_its_heading_is_gone', (
    tester,
  ) async {
    _phone(tester);
    final title = PhotosLibraryMonthName();
    addTearDown(title.dispose);
    await tester.pumpWidget(
      _app(
        PhotosLibraryMonthTitle(
          title: title,
          child: PhotosLibraryTimelineGrid(
            months: [_full('2019-07', 30), _full('2019-06', 90)],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(title.value, isNull);

    _controller(tester).jumpTo(600);
    await tester.pumpAndSettle();
    expect(title.value, 'July 2019');

    _controller(tester).jumpTo(2000);
    await tester.pumpAndSettle();
    expect(title.value, 'June 2019');

    _controller(tester).jumpTo(0);
    await tester.pumpAndSettle();
    expect(title.value, isNull);
  });

  testWidgets('a_fling_goes_on_smoothly_while_a_month_above_loads', (
    tester,
  ) async {
    _phone(tester);
    // The month counts fewer photos than it brings: it grows by more than a
    // thousand pixels when it arrives.
    final days = [
      for (var i = 0; i < 90; i++)
        PhotosTimelineBucketItem(
          archived: false,
          favourite: false,
          hasMotion: false,
          id: _id('2019-07', i),
          kind: 'photo',
          takenLocal:
              '2019-07-${(30 - i ~/ 3).toString().padLeft(2, '0')}T12:00:00',
          thumbV: 'v1',
        ),
    ];
    Widget grid({required bool loaded}) => _app(
      PhotosLibraryTimelineGrid(
        months: [
          _month('2019-07', 60, items: loaded ? days : null),
          _full('2019-06', 600),
        ],
      ),
    );

    // The screen position of one photo, frame by frame, through a fling.
    Future<(List<double>, double)> fling({required bool load}) async {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(grid(loaded: false));
      _controller(tester).jumpTo(6000);
      await tester.pumpAndSettle();
      final before = _controller(tester).position.maxScrollExtent;
      await tester.fling(
        find.byType(CustomScrollView),
        const Offset(0, -300),
        1500,
      );
      await tester.pump(const Duration(milliseconds: 16));
      // A moving list takes no hits: pick by position, low on the screen.
      final photo = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .map((tile) => tile.item.id)
          .lastWhere((id) {
            final top = tester
                .getTopLeft(find.byKey(ValueKey('photos-library-item-$id')))
                .dy;
            return top < 600;
          });
      final finder = find.byKey(ValueKey('photos-library-item-$photo'));
      final path = <double>[tester.getTopLeft(finder).dy];
      for (var frame = 0; frame < 12; frame++) {
        if (frame == 3 && load) await tester.pumpWidget(grid(loaded: true));
        await tester.pump(const Duration(milliseconds: 16));
        path.add(tester.getTopLeft(finder).dy);
      }
      final grown = _controller(tester).position.maxScrollExtent - before;
      await tester.pumpAndSettle();
      return (path, grown);
    }

    final (still, _) = await fling(load: false);
    final (moving, grown) = await fling(load: true);

    expect(grown, greaterThan(1000));
    // It was moving, and goes on moving after the month arrived.
    expect(moving.first - moving.last, greaterThan(100));
    expect(moving[8] - moving.last, greaterThan(20));
    for (var frame = 1; frame < still.length; frame++) {
      expect(
        moving[frame] - moving[frame - 1],
        closeTo(still[frame] - still[frame - 1], 4),
        reason: 'frame $frame',
      );
    }
  });

  testWidgets('the_oldest_end_of_a_long_list_is_reached_exactly', (
    tester,
  ) async {
    _phone(tester);
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [
            for (var m = 12; m > 1; m--)
              _month('2019-${m.toString().padLeft(2, '0')}', 900),
            _full('2019-01', 3),
          ],
        ),
      ),
    );
    final position = _controller(tester).position;
    final end = position.maxScrollExtent;
    _controller(tester).jumpTo(end);
    await tester.pumpAndSettle();

    expect(position.maxScrollExtent, end);
    expect(position.pixels, end);
    expect(_tile('2019-01', 2).hitTestable(), findsOneWidget);
  });

  testWidgets('an_unreadable_month_says_so_in_its_place', (tester) async {
    _phone(tester);
    var retries = 0;
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [
            PhotosLibraryTimelineMonth(
              '2019-07',
              count: 6,
              note: 'Could not load these photos',
              onRetry: () => retries++,
            ),
            const PhotosLibraryTimelineMonth(
              '2019-06',
              count: 3,
              note: 'These photos need the server',
            ),
          ],
        ),
      ),
    );

    expect(find.text('July 2019'), findsOneWidget);
    expect(find.text('Could not load these photos'), findsOneWidget);
    expect(find.text('These photos need the server'), findsOneWidget);
    expect(find.text('6 items'), findsNothing);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    expect(retries, 1);
  });

  testWidgets('month_names_are_measured_once_for_each_list_and_text_size', (
    tester,
  ) async {
    _phone(tester);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final keys = [for (var m = 1; m <= 12; m++) '2019-${'$m'.padLeft(2, '0')}'];
    Widget grid(List<String> keys) => _app(
      PhotosLibraryTimelineGrid(
        months: [for (final key in keys) _month(key, 3)],
      ),
    );
    int measured() => PhotosLibraryTimelineGrid.debugMonthsMeasured;

    await tester.pumpWidget(grid(keys));
    await tester.pumpAndSettle();
    final first = measured();

    // A new list of the same months, as every thumbnail's arrival makes.
    await tester.pumpWidget(grid(keys));
    await tester.pumpAndSettle();
    expect(measured(), first);

    await tester.pumpWidget(grid([...keys, '2018-12']));
    await tester.pumpAndSettle();
    expect(measured(), greaterThan(first));

    final more = measured();
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    await tester.pumpAndSettle();
    expect(measured(), greaterThan(more));
  });

  testWidgets('a_long_note_stays_inside_its_heading', (tester) async {
    for (final scale in [1.0, 2.0, 3.0]) {
      for (final size in [const Size(320, 400), const Size(320, 700)]) {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = size;
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        const note =
            'These photos were not saved on this device. '
            'Connect to the server to load this month.';
        for (final onRetry in [null, () {}]) {
          await tester.pumpWidget(
            _app(
              PhotosLibraryTimelineGrid(
                months: [
                  PhotosLibraryTimelineMonth(
                    '2019-09',
                    count: 6,
                    note: note,
                    onRetry: onRetry,
                  ),
                ],
              ),
            ),
          );
          await tester.pumpAndSettle();

          final row = find.ancestor(
            of: find.text(note),
            matching: find.byType(Padding),
          );
          expect(
            tester.getRect(find.text(note)).bottom,
            lessThanOrEqualTo(tester.getRect(row.first).bottom),
            reason: 'scale $scale, $size, retry ${onRetry != null}',
          );
          expect(tester.takeException(), isNull);
        }
      }
    }
  });

  testWidgets('asks_only_for_thumbnails_on_screen', (tester) async {
    _phone(tester);
    final asked = <String>{};
    await tester.pumpWidget(
      _app(
        PhotosLibraryTimelineGrid(
          months: [_full('2019-06', 300)],
          onThumbnailDemand: (item) => asked.add(item.id),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(asked, contains(_id('2019-06', 0)));
    expect(asked.length, lessThan(30));
  });
}

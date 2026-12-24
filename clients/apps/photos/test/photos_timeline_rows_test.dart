import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

// A row is 100, the gap between two rows of one day 10.
const _metrics = PhotosTimelineMetrics(
  columns: 3,
  tileExtent: 100,
  rowSpacing: 10,
  monthHeadingExtent: 50,
  dayHeadingExtent: 20,
);

PhotosTimelineMonthRows _loaded(String key, Map<int, List<String>> days) =>
    PhotosTimelineMonthRows(
      key,
      count: days.values.fold(0, (sum, ids) => sum + ids.length),
      days: [for (final ids in days.values) ids],
    );

PhotosTimelineRows _rows(
  List<PhotosTimelineMonthRows> months, {
  PhotosTimelineMetrics metrics = _metrics,
}) => PhotosTimelineRows(months: months, metrics: metrics);

void main() {
  final july = _loaded('2019-07', {
    9: ['a', 'b', 'c', 'd'],
    2: ['e'],
  });
  final june = _loaded('2019-06', {
    3: ['f', 'g', 'h', 'i', 'j', 'k'],
  });

  test('a_loaded_month_has_a_heading_days_and_tile_rows', () {
    final rows = _rows([july]);
    expect(
      [for (final row in rows.rows) row.kind],
      [
        PhotosTimelineRowKind.month,
        PhotosTimelineRowKind.day,
        PhotosTimelineRowKind.tiles,
        PhotosTimelineRowKind.tiles,
        PhotosTimelineRowKind.day,
        PhotosTimelineRowKind.tiles,
      ],
    );
    expect(
      [for (final row in rows.rows) row.extent],
      [50, 20, 110, 100, 20, 100],
    );
    expect(rows.extent, 400);
  });

  test('an_unloaded_month_is_as_high_as_the_layout_estimates', () {
    const month = PhotosTimelineMonthRows('2019-05', count: 7);
    final layout = PhotosTimelineLayout(
      months: [const PhotosTimelineMonth('2019-05', count: 7)],
      metrics: _metrics,
    );
    final rows = _rows([month]);
    expect(rows.extent, layout.extent);
    expect([for (final row in rows.rows) row.count], [0, 0, 3, 3, 1]);
  });

  test('the_months_in_view_are_named_newest_first', () {
    final rows = _rows([july, june]);
    expect(rows.monthsBetween(0, 100), ('2019-07', '2019-07'));
    expect(rows.monthsBetween(390, 500), ('2019-07', '2019-06'));
  });

  test('the_top_photo_keeps_its_place_when_photos_arrive_above', () {
    final before = _rows([june]);
    // The second tile row of June starts at 180; 30 of it is scrolled away.
    final anchor = before.anchorAt(210)!;
    final after = _rows([july, june]);
    expect(after.offsetFor(anchor), 210 + 400);
  });

  test('the_top_photo_keeps_its_place_in_more_columns', () {
    final anchor = _rows([june]).anchorAt(210)!;
    final wider = _rows(
      [june],
      metrics: const PhotosTimelineMetrics(
        columns: 5,
        tileExtent: 60,
        rowSpacing: 10,
        monthHeadingExtent: 50,
        dayHeadingExtent: 20,
      ),
    );
    // "i" led the top row and is in the first row of five-wide tiles: 70, and
    // the 30 already scrolled away.
    expect(wider.offsetFor(anchor), 70 + 30);
  });

  test('a_strip_of_a_row_gives_way_to_the_next_one', () {
    final rows = _rows([june]);
    // 100 of the first tile row's 110 is gone: the second row fills the screen.
    expect(rows.anchorAt(170)!.id, 'i');
  });

  test('a_place_in_an_unloaded_month_is_kept_by_how_far_into_it_it_is', () {
    const unloaded = PhotosTimelineMonthRows('2019-06', count: 6);
    final anchor = _rows([unloaded]).anchorAt(140)!;
    expect(anchor.id, isNull);
    // The loaded month is a day heading taller or shorter: same share of it.
    final loaded = _rows([june]);
    expect(
      loaded.offsetFor(anchor),
      closeTo(140 / _rows([unloaded]).extent * loaded.extent, 0.001),
    );
  });

  test('a_photo_that_is_gone_falls_back_to_its_month', () {
    final anchor = _rows([june]).anchorAt(210)!;
    final without = _rows([
      _loaded('2019-06', {
        3: ['f', 'g', 'h'],
      }),
    ]);
    expect(without.offsetFor(anchor), lessThanOrEqualTo(without.extent));
    expect(without.offsetFor(anchor), isNotNull);
  });

  test('a_month_that_is_gone_has_no_place', () {
    final anchor = _rows([june]).anchorAt(210)!;
    expect(_rows([july]).offsetFor(anchor), isNull);
  });
}

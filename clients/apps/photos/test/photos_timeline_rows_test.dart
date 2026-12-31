import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

// A row is 100, the gap between two rows of one month 10.
const _metrics = PhotosTimelineMetrics(
  columns: 3,
  tileExtent: 100,
  rowSpacing: 10,
  monthHeadingExtent: 50,
);

PhotosTimelineMonthRows _loaded(String key, List<String> ids) =>
    PhotosTimelineMonthRows(key, count: ids.length, ids: ids);

PhotosTimelineRows _rows(
  List<PhotosTimelineMonthRows> months, {
  PhotosTimelineMetrics metrics = _metrics,
}) => PhotosTimelineRows(months: months, metrics: metrics);

void main() {
  final july = _loaded('2019-07', ['a', 'b', 'c', 'd', 'e']);
  final june = _loaded('2019-06', ['f', 'g', 'h', 'i', 'j', 'k']);

  test('a_loaded_month_has_a_heading_and_tile_rows', () {
    final rows = _rows([july]);
    expect(
      [for (final row in rows.rows) row.kind],
      [
        PhotosTimelineRowKind.month,
        PhotosTimelineRowKind.tiles,
        PhotosTimelineRowKind.tiles,
      ],
    );
    expect([for (final row in rows.rows) row.extent], [50, 110, 100]);
    expect(rows.extent, 260);
  });

  test('an_unloaded_month_is_as_high_as_it_is_loaded', () {
    const month = PhotosTimelineMonthRows('2019-05', count: 7);
    final layout = PhotosTimelineLayout(
      months: [const PhotosTimelineMonth('2019-05', count: 7)],
      metrics: _metrics,
    );
    final rows = _rows([month]);
    expect(rows.extent, layout.extent);
    expect(
      rows.extent,
      _rows([
        _loaded('2019-05', ['a', 'b', 'c', 'd', 'e', 'f', 'g']),
      ]).extent,
    );
    expect([for (final row in rows.rows) row.count], [0, 3, 3, 1]);
  });

  test('the_months_in_view_are_named_newest_first', () {
    final rows = _rows([july, june]);
    expect(rows.monthsBetween(0, 100), ('2019-07', '2019-07'));
    expect(rows.monthsBetween(250, 360), ('2019-07', '2019-06'));
  });

  test('the_top_photo_keeps_its_place_when_photos_arrive_above', () {
    final before = _rows([june]);
    // The second tile row of June starts at 160; 30 of it is scrolled away.
    final anchor = before.anchorAt(190)!;
    final after = _rows([july, june]);
    expect(after.offsetFor(anchor), 190 + 260);
  });

  test('the_top_photo_keeps_its_place_in_more_columns', () {
    final anchor = _rows([june]).anchorAt(190)!;
    final wider = _rows(
      [june],
      metrics: const PhotosTimelineMetrics(
        columns: 5,
        tileExtent: 60,
        rowSpacing: 10,
        monthHeadingExtent: 50,
      ),
    );
    // "i" led the top row and is in the first row of five-wide tiles: 50, and
    // the 30 already scrolled away.
    expect(wider.offsetFor(anchor), 50 + 30);
  });

  test('a_strip_of_a_row_gives_way_to_the_next_one', () {
    final rows = _rows([june]);
    // 100 of the first tile row's 110 is gone: the second row fills the screen.
    expect(rows.anchorAt(150)!.id, 'i');
  });

  test('a_place_in_an_unloaded_month_is_kept_by_how_far_into_it_it_is', () {
    const unloaded = PhotosTimelineMonthRows('2019-06', count: 6);
    final anchor = _rows([unloaded]).anchorAt(140)!;
    expect(anchor.id, isNull);
    expect(_rows([june]).offsetFor(anchor), closeTo(140, 0.001));
  });

  test('a_photo_that_is_gone_falls_back_to_its_month', () {
    final anchor = _rows([june]).anchorAt(190)!;
    final without = _rows([
      _loaded('2019-06', ['f', 'g', 'h']),
    ]);
    expect(without.offsetFor(anchor), lessThanOrEqualTo(without.extent));
    expect(without.offsetFor(anchor), isNotNull);
  });

  test('a_month_that_is_gone_has_no_place', () {
    final anchor = _rows([june]).anchorAt(190)!;
    expect(_rows([july]).offsetFor(anchor), isNull);
  });
}

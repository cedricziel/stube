import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

// Round numbers, so the expected heights can be read off: a row is 100 and
// the gap between rows of one month is 10.
PhotosTimelineMetrics _metrics({int columns = 3}) => PhotosTimelineMetrics(
  columns: columns,
  tileExtent: 100,
  rowSpacing: 10,
  monthHeadingExtent: 50,
);

PhotosTimelineLayout _layout(
  List<PhotosTimelineMonth> months, {
  int columns = 3,
}) => PhotosTimelineLayout(
  months: months,
  metrics: _metrics(columns: columns),
);

void main() {
  test('a_month_is_measured_from_its_count', () {
    final layout = _layout([const PhotosTimelineMonth('2019-07', count: 7)]);
    // Heading and three rows with two gaps.
    expect(layout.extentOf(0), 50 + 3 * 100 + 2 * 10);
  });

  test('months_follow_each_other', () {
    final layout = _layout([
      const PhotosTimelineMonth('2019-08', count: 3),
      const PhotosTimelineMonth('2019-07', count: 3),
    ]);
    expect(layout.offsetOf(0), 0);
    expect(layout.offsetOf(1), 150);
    expect(layout.extent, 300);
    expect(layout.indexOf('2019-07'), 1);
    expect(layout.indexOf('2001-01'), -1);
  });

  test('a_position_names_its_month_and_the_way_into_it', () {
    final layout = _layout([
      const PhotosTimelineMonth('2019-08', count: 3),
      const PhotosTimelineMonth('2019-07', count: 3),
    ]);
    expect(layout.at(0), (index: 0, into: 0.0));
    expect(layout.at(149), (index: 0, into: 149.0));
    expect(layout.at(150), (index: 1, into: 0.0));
    expect(layout.at(180), (index: 1, into: 30.0));
  });

  test('positions_outside_the_list_stay_in_it', () {
    final layout = _layout([
      const PhotosTimelineMonth('2019-08', count: 3),
      const PhotosTimelineMonth('2019-07', count: 3),
    ]);
    expect(layout.at(-40), (index: 0, into: 0.0));
    expect(layout.at(10000), (index: 1, into: 150.0));
  });

  test('more_columns_make_the_list_shorter', () {
    final months = [const PhotosTimelineMonth('2019-07', count: 70)];
    expect(
      _layout(months, columns: 7).extent,
      lessThan(_layout(months, columns: 3).extent),
    );
  });

  test('an_empty_library_has_no_height', () {
    final layout = _layout(const []);
    expect(layout.extent, 0);
    expect(layout.at(5), isNull);
  });
}

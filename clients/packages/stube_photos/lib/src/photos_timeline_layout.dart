/// Where each month lies when the whole Library is one list.
///
/// The bucket list gives every month's count, so the list has a height and a
/// place for each month before any photo is loaded.
library;

/// The sizes the one list is drawn with.
class PhotosTimelineMetrics {
  /// Sizes in logical pixels, as the grid lays them out.
  const PhotosTimelineMetrics({
    required this.columns,
    required this.tileExtent,
    required this.rowSpacing,
    required this.monthHeadingExtent,
    required this.dayHeadingExtent,
  });

  /// Tiles in one row.
  final int columns;

  /// The height of one row of tiles.
  final double tileExtent;

  /// The gap between two rows of one day.
  final double rowSpacing;

  /// The height of a month heading with its padding.
  final double monthHeadingExtent;

  /// The height of a day heading with its padding.
  final double dayHeadingExtent;

  double _dayExtent(int tiles) {
    final rows = (tiles + columns - 1) ~/ columns;
    return rows == 0
        ? 0
        : dayHeadingExtent + rows * tileExtent + (rows - 1) * rowSpacing;
  }
}

/// One month of the bucket list.
class PhotosTimelineMonth {
  /// A month by its bucket key, such as `2019-07`.
  const PhotosTimelineMonth(this.key, {required this.count, this.days});

  /// The bucket key.
  final String key;

  /// How many photos the bucket list counts.
  final int count;

  /// Tiles under each day heading, once the month is loaded.
  final List<int>? days;
}

/// The places of all months in one list, newest first.
class PhotosTimelineLayout {
  /// Lays out [months] in their order with [metrics].
  PhotosTimelineLayout({
    required List<PhotosTimelineMonth> months,
    required PhotosTimelineMetrics metrics,
  }) {
    var offset = 0.0;
    for (final month in months) {
      _indexes[month.key] = _offsets.length;
      _offsets.add(offset);
      // Day breaks are unknown until the month is loaded: take it as one day.
      offset += metrics.monthHeadingExtent;
      for (final tiles in month.days ?? [month.count]) {
        offset += metrics._dayExtent(tiles);
      }
    }
    extent = offset;
  }

  final List<double> _offsets = [];
  final Map<String, int> _indexes = {};

  /// The height of the whole list.
  late final double extent;

  /// The position of the month with this bucket key, or -1.
  int indexOf(String key) => _indexes[key] ?? -1;

  /// Where the month at [index] starts.
  double offsetOf(int index) => _offsets[index];

  /// The height of the month at [index].
  double extentOf(int index) =>
      (index + 1 < _offsets.length ? _offsets[index + 1] : extent) -
      _offsets[index];

  /// The month at [offset] and how far into it that is, or null without months.
  ({int index, double into})? at(double offset) {
    if (_offsets.isEmpty) return null;
    final within = offset.clamp(0.0, extent);
    var low = 0;
    var high = _offsets.length - 1;
    while (low < high) {
      final middle = (low + high + 1) ~/ 2;
      if (_offsets[middle] <= within) {
        low = middle;
      } else {
        high = middle - 1;
      }
    }
    return (index: low, into: within - _offsets[low]);
  }
}

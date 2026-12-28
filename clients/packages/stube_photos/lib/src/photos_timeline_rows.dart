/// The one list as rows of known height: month headings, day headings and rows
/// of tiles.
///
/// Knowing every height, a place in the list can be named by a photo and found
/// again after months above it have loaded or the columns have changed.
library;

import 'photos_timeline_layout.dart';

/// One month as far as it is known.
class PhotosTimelineMonthRows {
  /// A month by its bucket key, with its photo ids by day once loaded.
  const PhotosTimelineMonthRows(this.key, {required this.count, this.days});

  /// The bucket key.
  final String key;

  /// How many photos the bucket list counts.
  final int count;

  /// The ids under each day heading in the order shown, once loaded.
  final List<List<String>>? days;
}

/// What a row shows.
enum PhotosTimelineRowKind {
  /// A month heading.
  month,

  /// A day heading, or the room for one in a month that is not loaded.
  day,

  /// Up to one tile per column.
  tiles,
}

/// One row of the list.
class PhotosTimelineRow {
  PhotosTimelineRow._(
    this.kind, {
    required this.month,
    required this.offset,
    required this.extent,
    this.day,
    this.first = 0,
    this.count = 0,
  });

  /// What the row shows.
  final PhotosTimelineRowKind kind;

  /// Position of its month in the list given.
  final int month;

  /// Where the row starts.
  final double offset;

  /// Its height, with the gap below a row of tiles.
  final double extent;

  /// Position of its day in the month; null in a month not loaded.
  final int? day;

  /// The position in the day, or month, of its first tile.
  final int first;

  /// How many tiles it holds.
  final int count;
}

/// A place in the list: a photo, or a share of an unloaded month.
class PhotosTimelineAnchor {
  const PhotosTimelineAnchor._(this.month, this.share, this.id, this.into);

  /// The bucket key of the month.
  final String month;

  /// How far into the month the place is, from 0 to 1.
  final double share;

  /// The photo leading the top row, if one is loaded there.
  final String? id;

  /// How far below the top of that row the screen's top edge is.
  final double into;
}

/// Every row of the list, newest month first.
class PhotosTimelineRows {
  /// Cuts [months] into rows with [metrics].
  PhotosTimelineRows({required this.months, required this.metrics}) {
    var offset = 0.0;
    void add(
      PhotosTimelineRowKind kind,
      int month,
      double extent, {
      int? day,
      int first = 0,
      int count = 0,
    }) {
      rows.add(
        PhotosTimelineRow._(
          kind,
          month: month,
          offset: offset,
          extent: extent,
          day: day,
          first: first,
          count: count,
        ),
      );
      offset += extent;
    }

    for (var m = 0; m < months.length; m++) {
      _start.add(offset);
      add(PhotosTimelineRowKind.month, m, metrics.monthHeadingExtent);
      final days = months[m].days;
      final sizes = days == null
          ? [months[m].count]
          : [for (final day in days) day.length];
      for (var d = 0; d < sizes.length; d++) {
        if (sizes[d] == 0) continue;
        final day = days == null ? null : d;
        add(PhotosTimelineRowKind.day, m, metrics.dayHeadingExtent, day: day);
        for (var first = 0; first < sizes[d]; first += metrics.columns) {
          final count = sizes[d] - first < metrics.columns
              ? sizes[d] - first
              : metrics.columns;
          final last = first + count == sizes[d];
          if (days != null) {
            for (var i = first; i < first + count; i++) {
              _rowOf[(months[m].key, days[d][i])] = rows.length;
              _anyRowOf.putIfAbsent(days[d][i], () => rows.length);
            }
          }
          add(
            PhotosTimelineRowKind.tiles,
            m,
            metrics.tileExtent + (last ? 0 : metrics.rowSpacing),
            day: day,
            first: first,
            count: count,
          );
        }
      }
    }
    extent = offset;
  }

  /// The months the rows were cut from.
  final List<PhotosTimelineMonthRows> months;

  /// The sizes used.
  final PhotosTimelineMetrics metrics;

  /// The rows from the top.
  final List<PhotosTimelineRow> rows = [];

  /// The height of the whole list.
  late final double extent;

  final List<double> _start = [];
  final Map<(String, String), int> _rowOf = {};

  /// For a photo that moved to another month, such as after a date change.
  final Map<String, int> _anyRowOf = {};

  /// The row of tiles that holds [id], or null when no loaded month does.
  PhotosTimelineRow? rowOf(String id) {
    final at = _anyRowOf[id];
    return at == null ? null : rows[at];
  }

  /// Where the month [key] starts, or null when it is not listed.
  double? monthOffset(String key) {
    final month = months.indexWhere((month) => month.key == key);
    return month < 0 ? null : _start[month];
  }

  /// Whether [anchor]'s photo can still arrive: it is not in the list, and its
  /// month is not loaded.
  bool awaits(PhotosTimelineAnchor anchor) =>
      anchor.id != null &&
      !_anyRowOf.containsKey(anchor.id) &&
      months.any((month) => month.key == anchor.month && month.days == null);

  double _monthExtent(int month) =>
      (month + 1 < _start.length ? _start[month + 1] : extent) - _start[month];

  /// The row at [offset], or -1 without rows.
  int rowAt(double offset) {
    var low = 0;
    var high = rows.length - 1;
    while (low < high) {
      final middle = (low + high + 1) ~/ 2;
      if (rows[middle].offset <= offset) {
        low = middle;
      } else {
        high = middle - 1;
      }
    }
    return high;
  }

  /// The keys of the newest and oldest month between two offsets.
  (String, String)? monthsBetween(double top, double bottom) {
    if (rows.isEmpty) return null;
    // An offset on a boundary belongs to what starts there, not what ends.
    final last = rowAt(bottom > top ? bottom - 0.5 : top);
    return (months[rows[rowAt(top)].month].key, months[rows[last].month].key);
  }

  /// The place at [offset]. [keep] stays the anchor photo while it is in the
  /// top row, so that it survives several changes of the columns.
  PhotosTimelineAnchor? anchorAt(double offset, {String? keep}) {
    final index = rowAt(offset);
    if (index < 0) return null;
    var row = rows[index];
    final month = months[row.month];
    final share = (offset - _start[row.month]) / _monthExtent(row.month);
    // Under a day heading, or with only a strip of a row left, the next row of
    // tiles is what fills the screen. A month heading at the top stays put.
    final strip = row.offset + row.extent - offset < metrics.tileExtent / 2;
    if (month.days != null &&
        row.kind != PhotosTimelineRowKind.month &&
        (row.kind == PhotosTimelineRowKind.day || strip)) {
      final next = rows.indexWhere(
        (other) => other.kind == PhotosTimelineRowKind.tiles,
        index + 1,
      );
      if (next >= 0 && rows[next].month == row.month) row = rows[next];
    }
    final days = month.days;
    if (days == null || row.kind != PhotosTimelineRowKind.tiles) {
      return PhotosTimelineAnchor._(month.key, share, null, 0);
    }
    final ids = days[row.day!].sublist(row.first, row.first + row.count);
    return PhotosTimelineAnchor._(
      month.key,
      share,
      keep != null && ids.contains(keep) ? keep : ids.first,
      offset - row.offset,
    );
  }

  /// Where [anchor] is now, or null when its month is gone.
  double? offsetFor(PhotosTimelineAnchor anchor) {
    final at = anchor.id == null
        ? null
        : _rowOf[(anchor.month, anchor.id!)] ?? _anyRowOf[anchor.id];
    if (at != null) {
      final row = rows[at];
      final into = anchor.into < row.extent ? anchor.into : row.extent - 1;
      return row.offset + into;
    }
    final month = months.indexWhere((month) => month.key == anchor.month);
    if (month < 0) return null;
    return _start[month] + anchor.share * _monthExtent(month);
  }
}

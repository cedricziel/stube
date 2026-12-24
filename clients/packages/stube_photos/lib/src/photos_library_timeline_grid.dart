part of 'photos_library_month_grid.dart';

/// A month of the one list: its bucket, and its items once loaded.
@immutable
class PhotosLibraryTimelineMonth {
  /// A month by its bucket key.
  const PhotosLibraryTimelineMonth(
    this.key, {
    required this.count,
    this.items,
    this.note,
    this.onRetry,
  });

  /// The bucket key, formatted as `YYYY-MM`.
  final String key;

  /// How many photos the bucket list counts.
  final int count;

  /// The loaded items in server order, or null while not loaded.
  final List<PhotosTimelineBucketItem>? items;

  /// Why the photos are not shown, said in place of the count.
  final String? note;

  /// Reads the month again; without it there is nothing to try.
  final VoidCallback? onRetry;
}

/// Every month of the Library in one list.
///
/// A month that is not loaded holds its place with empty tiles. When months
/// load, change or gain photos, or the columns change, the photo at the top of
/// the screen stays where it is. The caller owns loading and the images.
class PhotosLibraryTimelineGrid extends StatefulWidget {
  /// Creates the list of [months], newest first.
  const PhotosLibraryTimelineGrid({
    required this.months,
    this.onMonthsInView,
    this.imageForAsset,
    this.onThumbnailDemand,
    this.onThumbnailRelease,
    this.retryForAsset,
    this.selectedIds,
    this.onSelect,
    this.onOpen,
    this.onOpenVideo,
    this.semanticsEpoch = 0,
    this.tileReturn,
    this.controller,
    super.key,
  });

  /// All months of the bucket list, newest first.
  final List<PhotosLibraryTimelineMonth> months;

  /// Told the newest and oldest month on screen, whenever either changes.
  final void Function(String newest, String oldest)? onMonthsInView;

  /// See [PhotosLibraryMonthGrid.imageForAsset].
  final ImageProvider? Function(PhotosTimelineBucketItem item)? imageForAsset;

  /// See [PhotosLibraryMonthGrid.onThumbnailDemand].
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailDemand;

  /// See [PhotosLibraryMonthGrid.onThumbnailRelease].
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailRelease;

  /// See [PhotosLibraryMonthGrid.retryForAsset].
  final PhotosLibraryTileRetry? Function(PhotosTimelineBucketItem item)?
  retryForAsset;

  /// Checked photos, or null outside selection mode.
  final Set<String>? selectedIds;

  /// Starts selection from a loaded month's heading.
  final ValueChanged<String>? onSelect;

  /// Opens or selects a still.
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  /// See [PhotosLibraryMonthGrid.semanticsEpoch].
  final int semanticsEpoch;

  /// Lets the screen focus one tile after a viewer closes.
  final PhotosLibraryTileReturn? tileReturn;

  /// The list's scroll position, when the caller wants to move it.
  final ScrollController? controller;

  @override
  State<PhotosLibraryTimelineGrid> createState() =>
      _PhotosLibraryTimelineGridState();
}

class _PhotosLibraryTimelineGridState extends State<PhotosLibraryTimelineGrid> {
  ScrollController? _ownController;
  ScrollController get _controller =>
      widget.controller ?? (_ownController ??= ScrollController());
  final _visibilityChanges = ValueNotifier<int>(0);
  bool _refreshScheduled = false;

  PhotosTimelineRows? _rows;
  Object? _rowsInput;
  String? _anchorId;
  (String, String)? _inView;
  PhotosLibraryMonthName? _title;
  String? _published;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _title = PhotosLibraryMonthTitle.maybeOf(context);
    _scheduleRefresh();
  }

  @override
  void dispose() {
    final title = _title;
    final published = _published;
    if (title != null && published != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (title.value == published) title.value = null;
      });
    }
    _ownController?.dispose();
    _visibilityChanges.dispose();
    super.dispose();
  }

  /// Cuts the rows for these sizes, keeping the top photo where it was.
  PhotosTimelineRows _cut(PhotosTimelineMetrics metrics) {
    final input = (
      widget.months,
      metrics.columns,
      metrics.tileExtent,
      metrics.monthHeadingExtent,
      metrics.dayHeadingExtent,
    );
    final old = _rows;
    if (old != null && input == _rowsInput) return old;
    _rowsInput = input;
    final rows = PhotosTimelineRows(
      months: [
        for (final month in widget.months)
          PhotosTimelineMonthRows(
            month.key,
            count: month.count,
            days: month.items == null
                ? null
                : [
                    for (final group in _groupByLocalDay(month.items!))
                      [
                        for (final item in group.items)
                          PhotosLibraryTileReturn.keyOf(item),
                      ],
                  ],
          ),
      ],
      metrics: metrics,
    );
    _rows = rows;
    _scheduleRefresh();
    // At the very top, new photos are what the person wants to see.
    if (old != null && _controller.hasClients) {
      final position = _controller.position;
      if (position.pixels > 0) {
        final anchor = old.anchorAt(position.pixels, keep: _anchorId);
        final offset = anchor == null ? null : rows.offsetFor(anchor);
        _anchorId = anchor?.id;
        // Moved before this frame lays out, so nothing is seen to jump.
        if (offset != null) position.correctBy(offset - position.pixels);
      }
    }
    return rows;
  }

  bool _scheduleRefresh() {
    if (!mounted || _refreshScheduled) return false;
    _refreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _refreshScheduled = false;
      if (!mounted) return;
      _visibilityChanges.value++;
      _report();
    });
    return false;
  }

  /// Names the months on screen, and the top one in the bar once its heading
  /// has scrolled away.
  void _report() {
    final rows = _rows;
    if (rows == null || !_controller.hasClients) return;
    final position = _controller.position;
    final seen = rows.monthsBetween(
      position.pixels,
      position.pixels + position.viewportDimension,
    );
    if (seen != null && seen != _inView) {
      _inView = seen;
      widget.onMonthsInView?.call(seen.$1, seen.$2);
    }
    final title = _title;
    if (title == null) return;
    String? shown;
    final top = rows.rowAt(position.pixels);
    if (top >= 0) {
      final row = rows.rows[top];
      final headingGone =
          row.kind != PhotosTimelineRowKind.month ||
          position.pixels >= row.offset + row.extent;
      if (headingGone) shown = _monthName(rows.months[row.month].key);
    }
    if (shown == _published && (shown == null || title.value == shown)) return;
    _published = shown;
    title.value = shown;
  }

  String _monthName(String key) =>
      MaterialLocalizations.of(context).formatMonthYear(_monthFromKey(key));

  double _textHeight(String text, TextStyle? style, double width) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: style),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout(maxWidth: width);
    final height = painter.height;
    painter.dispose();
    return height.ceilToDouble();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final compact =
            constraints.maxHeight.isFinite && constraints.maxHeight < 420;
        // Keep the compact grid's 360 dp budget for three columns.
        final initialColumns = switch (width / 120) {
          < 3 => 2,
          < 5 => 3,
          < 7 => 5,
          _ => 7,
        };
        return StubeMediaGridDensity(
          initialColumns: initialColumns,
          builder: (columns) {
            final inner = width - tokens.space5 * 2;
            final padding = tokens.space4 + tokens.space2;
            // The longest month name, so that every heading has one height.
            final month = _textHeight(
              _monthName('2000-09'),
              compact
                  ? theme.textTheme.titleMedium
                  : theme.textTheme.headlineSmall,
              inner,
            );
            final count = _textHeight('0', theme.textTheme.bodySmall, inner);
            // A note is a sentence: it gets a second line, on every heading so
            // that they stay one height.
            final meta = widget.months.any((m) => m.note != null)
                ? count * 2
                : count;
            final labels = compact ? math.max(month, meta) : month + meta;
            final rows = _cut(
              PhotosTimelineMetrics(
                columns: columns,
                tileExtent: (inner - tokens.space1 * (columns - 1)) / columns,
                rowSpacing: tokens.space1,
                monthHeadingExtent:
                    padding +
                    (widget.onSelect == null &&
                            widget.months.every((m) => m.onRetry == null)
                        ? labels
                        : math.max(labels, kMinInteractiveDimension)),
                dayHeadingExtent:
                    padding +
                    _textHeight('0', theme.textTheme.titleSmall, inner),
              ),
            );
            return _scrollView(rows, tokens, compact);
          },
        );
      },
    );
  }

  Widget _scrollView(
    PhotosTimelineRows rows,
    StubeTokens tokens,
    bool compact,
  ) {
    final keys = [for (final row in rows.rows) _rowKey(rows, row)];
    final indexes = {for (var i = 0; i < keys.length; i++) keys[i]: i};
    return _PhotosLibraryVisibilitySignal(
      notifier: _visibilityChanges,
      child: NotificationListener<ScrollMetricsNotification>(
        onNotification: (_) => _scheduleRefresh(),
        child: NotificationListener<ScrollNotification>(
          onNotification: (_) => _scheduleRefresh(),
          child: CustomScrollView(
            controller: _controller,
            physics: const AlwaysScrollableScrollPhysics(),
            slivers: [
              SliverVariedExtentList(
                delegate: _PhotosLibraryRowDelegate(
                  (context, index) => KeyedSubtree(
                    key: keys[index],
                    child: _row(rows, rows.rows[index], tokens, compact),
                  ),
                  height: rows.extent,
                  childCount: rows.rows.length,
                  findChildIndexCallback: (key) => indexes[key],
                ),
                itemExtentBuilder: (index, _) =>
                    index < rows.rows.length ? rows.rows[index].extent : null,
              ),
              SliverToBoxAdapter(child: SizedBox(height: tokens.space5)),
            ],
          ),
        ),
      ),
    );
  }

  /// A row keeps its element, and its tiles their thumbnails, while rows
  /// arrive above it: it is named by what it shows, not where it is.
  Key _rowKey(PhotosTimelineRows rows, PhotosTimelineRow row) {
    final month = rows.months[row.month];
    final days = month.days;
    final name = days != null && row.kind == PhotosTimelineRowKind.tiles
        ? days[row.day!][row.first]
        : '${month.key}/${row.kind.name}/${row.day}/${row.first}';
    return ValueKey(name);
  }

  Widget _row(
    PhotosTimelineRows rows,
    PhotosTimelineRow row,
    StubeTokens tokens,
    bool compact,
  ) {
    final month = widget.months[row.month];
    final localizations = MaterialLocalizations.of(context);
    final theme = Theme.of(context);
    final headingPadding = EdgeInsets.fromLTRB(
      tokens.space5,
      tokens.space4,
      tokens.space5,
      tokens.space2,
    );
    final items = month.items;
    final groups = items == null ? null : _groupByLocalDay(items);
    switch (row.kind) {
      case PhotosTimelineRowKind.month:
        final shown = items?.length ?? month.count;
        final select = widget.onSelect;
        return Padding(
          padding: headingPadding,
          child: _PhotosLibraryMonthBlock(
            monthLabel: _monthName(month.key),
            count: month.note ?? _countLabel(localizations, shown),
            compact: compact,
            headingFocus: null,
            actionLabel: month.onRetry == null ? 'Select' : 'Retry',
            onSelect:
                month.onRetry ??
                (select == null || items == null
                    ? null
                    : () => select(month.key)),
          ),
        );
      case PhotosTimelineRowKind.day:
        if (groups == null) return const SizedBox.expand();
        final day = groups[row.day!].day;
        return Padding(
          padding: headingPadding,
          child: Semantics(
            header: true,
            label: localizations.formatFullDate(day),
            excludeSemantics: true,
            child: Text(
              localizations.formatMediumDate(day),
              style: theme.textTheme.titleSmall,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
        );
      case PhotosTimelineRowKind.tiles:
        final size = rows.metrics.tileExtent;
        final group = groups?[row.day!];
        return Padding(
          padding: EdgeInsets.symmetric(horizontal: tokens.space5),
          child: Align(
            alignment: AlignmentDirectional.topStart,
            child: SizedBox(
              height: size,
              child: Row(
                children: [
                  for (var i = 0; i < row.count; i++) ...[
                    if (i > 0) SizedBox(width: tokens.space1),
                    SizedBox(
                      width: size,
                      child: group == null
                          ? ExcludeSemantics(
                              child: ColoredBox(
                                color:
                                    theme.colorScheme.surfaceContainerHighest,
                              ),
                            )
                          : _tile(group.items[row.first + i], group.day),
                    ),
                  ],
                ],
              ),
            ),
          ),
        );
    }
  }

  Widget _tile(PhotosTimelineBucketItem item, DateTime day) =>
      _PhotosLibraryTile(
        key: ValueKey(PhotosLibraryTileReturn.keyOf(item)),
        item: item,
        thumb: widget.imageForAsset?.call(item),
        onThumbnailDemand: widget.onThumbnailDemand,
        onThumbnailRelease: widget.onThumbnailRelease,
        retry: widget.retryForAsset?.call(item),
        selected: widget.selectedIds?.contains(item.id),
        onOpen: widget.onOpen,
        onOpenVideo: widget.onOpenVideo,
        semanticsEpoch: widget.semanticsEpoch,
        tileReturn: widget.tileReturn,
        dayLabel: MaterialLocalizations.of(context).formatFullDate(day),
      );
}

/// Every row's height is known, so the list's is too: without this the sliver
/// guesses it from the rows built so far, and the end of the list moves.
class _PhotosLibraryRowDelegate extends SliverChildBuilderDelegate {
  _PhotosLibraryRowDelegate(
    super.builder, {
    required this.height,
    super.childCount,
    super.findChildIndexCallback,
  });

  final double height;

  @override
  double estimateMaxScrollOffset(
    int firstIndex,
    int lastIndex,
    double leadingScrollOffset,
    double trailingScrollOffset,
  ) => height;
}

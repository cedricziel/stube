import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show precisionErrorTolerance;
import 'package:flutter/rendering.dart';
import 'package:intl/intl.dart' show DateFormat;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_tile_return.dart';
import 'photos_library_timeline_handle.dart';
import 'photos_library_visibility.dart';
import 'photos_timeline_layout.dart';
import 'photos_timeline_rows.dart';
import 'texts/library_words.dart';

part 'photos_library_tile.dart';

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
    this.retryWaiting = false,
    this.selectable = true,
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

  /// Whether Retry is shown disabled, while the server asked to wait.
  final bool retryWaiting;

  /// Whether the heading offers to start selection.
  final bool selectable;
}

/// Every month of the Library in one list.
///
/// A month that is not loaded holds its place with empty tiles. When months
/// load, change or gain photos, or the columns change, the photo at the top of
/// the screen stays where it is. The caller owns loading and the images.
class PhotosLibraryTimelineGrid extends StatefulWidget {
  /// How many month names were laid out to size the headings.
  @visibleForTesting
  static int debugMonthsMeasured = 0;

  /// Creates the list of [months], newest first.
  const PhotosLibraryTimelineGrid({
    required this.months,
    this.onMonthsInView,
    this.onHandleMoving,
    this.imageForAsset,
    this.onThumbnailDemand,
    this.onThumbnailRelease,
    this.retryForAsset,
    this.selectedIds,
    this.onSelect,
    this.onOpen,
    this.onOpenVideo,
    this.onLongPress,
    this.menuOf,
    this.semanticsEpoch = 0,
    this.tileReturn,
    this.headingFocus,
    this.headingMonth,
    this.controller,
    this.header,
    super.key,
  });

  /// All months of the bucket list, newest first.
  final List<PhotosLibraryTimelineMonth> months;

  /// Told the newest and oldest month on screen, whenever either changes.
  final void Function(String newest, String oldest)? onMonthsInView;

  /// Told when the drag handle starts moving, and when it rests or is released.
  /// Meanwhile the list names no new months in view, and the caller sends no
  /// read.
  final ValueChanged<bool>? onHandleMoving;

  /// Returns an image already owned by the caller, if one is available.
  final ImageProvider? Function(PhotosTimelineBucketItem item)? imageForAsset;

  /// Asks the caller for a thumbnail when a tile comes on screen.
  ///
  /// This can be called again after a tile is rebuilt or remounted; the caller
  /// owns request deduplication and all cache state.
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailDemand;

  /// Says that a tile which asked for its thumbnail left the screen.
  ///
  /// It can be called while the tree is being torn down, so it must not
  /// rebuild anything.
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailRelease;

  /// Returns the retry affordance for a tile whose thumbnail is unavailable.
  final PhotosLibraryTileRetry? Function(PhotosTimelineBucketItem item)?
  retryForAsset;

  /// Checked photos, or null outside selection mode.
  final Set<String>? selectedIds;

  /// Starts selection from a loaded month's heading. While selecting, the button is away but keeps
  /// its room, so that no photo moves under the finger.
  final ValueChanged<String>? onSelect;

  /// Opens or selects a still.
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Starts selection with a tile of a month that can be selected from.
  final ValueChanged<PhotosTimelineBucketItem>? onLongPress;

  /// The menu of a tile; [selectable] when its month can be selected from.
  final StubeMenu Function(
    PhotosTimelineBucketItem item, {
    required bool selectable,
  })?
  menuOf;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  /// Changes when the screen retires the grid after an automatic dismissal;
  /// each tile then gets a fresh semantics node, so a screen reader's remembered
  /// node no longer names it.
  final int semanticsEpoch;

  /// Lets the screen focus and reveal one tile after a viewer closes, and
  /// scroll the list.
  final PhotosLibraryTileReturn? tileReturn;

  /// The focus node of the [headingMonth] heading: programmatically focusable,
  /// never a tab stop.
  final FocusNode? headingFocus;

  /// The month whose heading takes [headingFocus].
  final String? headingMonth;

  /// The list's scroll position, when the caller wants to move it.
  final ScrollController? controller;

  /// What leads the list and scrolls away with it.
  final Widget? header;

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

  _PhotosLibraryCut? _cutRows;
  Object? _rowsInput;
  String? _anchorId;

  final _headerKey = GlobalKey();

  /// The header's height as last laid out: the rows start that far down.
  double _lead = 0;

  /// The list position of [rowOffset]; the newest end keeps the header in view.
  double _at(double rowOffset) => rowOffset <= 0 ? 0 : rowOffset + _lead;

  /// How far [position] is into the rows.
  double _inRows(ScrollPosition position) =>
      math.max(0, position.pixels - _lead);

  /// The top photo while its month is being read again, until someone scrolls.
  PhotosTimelineAnchor? _held;

  /// What stays in place while rows change height, until someone scrolls: the
  /// month gone to, or the oldest end.
  double? Function(PhotosTimelineRows rows)? _pin;

  @override
  void initState() {
    super.initState();
    _register(widget.tileReturn);
  }

  @override
  void didUpdateWidget(PhotosLibraryTimelineGrid oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.tileReturn, widget.tileReturn)) {
      _unregister(oldWidget.tileReturn);
      _register(widget.tileReturn);
    }
  }

  // Closures kept for the state's life: a tear-off is new each time, so the
  // slot could not otherwise be compared with [identical].
  late final bool Function(String, {required bool jump}) _scrollToCallback =
      _scrollTo;
  late final VoidCallback _backToTopCallback = _backToTop;
  late final ValueChanged<String> _showMonthCallback = _showMonth;
  late final ValueChanged<double> _scrollByViewsCallback = _scrollByViews;

  /// The fingers now on the list.
  final _fingers = <int>{};

  late final bool Function() _isRestingCallback = _isResting;

  bool _isResting() =>
      _fingers.isEmpty &&
      !_moving &&
      !(_controller.hasClients &&
          _controller.position.isScrollingNotifier.value);

  void _register(PhotosLibraryTileReturn? tileReturn) {
    tileReturn?.isResting = _isRestingCallback;
    tileReturn?.scrollTo = _scrollToCallback;
    tileReturn?.backToTop = _backToTopCallback;
    tileReturn?.showMonth = _showMonthCallback;
    tileReturn?.scrollByViews = _scrollByViewsCallback;
  }

  void _unregister(PhotosLibraryTileReturn? tileReturn) {
    if (tileReturn == null) return;
    if (identical(tileReturn.isResting, _isRestingCallback)) {
      tileReturn.isResting = null;
    }
    if (identical(tileReturn.scrollTo, _scrollToCallback)) {
      tileReturn.scrollTo = null;
    }
    if (identical(tileReturn.backToTop, _backToTopCallback)) {
      tileReturn.backToTop = null;
    }
    if (identical(tileReturn.showMonth, _showMonthCallback)) {
      tileReturn.showMonth = null;
    }
    if (identical(tileReturn.scrollByViews, _scrollByViewsCallback)) {
      tileReturn.scrollByViews = null;
    }
  }

  /// Whether the tile named by [key] is fully in view; when it is not and
  /// [jump] is set, jumps by the least that brings its nearest edge into view.
  bool _scrollTo(String key, {required bool jump}) {
    final rows = _cutRows?.rows;
    final row = rows?.rowOf(key);
    if (row == null || !_controller.hasClients) return false;
    final position = _controller.position;
    final height = rows!.metrics.tileExtent;
    var target = position.pixels;
    final top = row.offset + _lead;
    if (top < target) {
      target = _at(row.offset);
    } else if (top + height > target + position.viewportDimension) {
      target = top + height - position.viewportDimension;
    }
    target = target.clamp(position.minScrollExtent, position.maxScrollExtent);
    if ((target - position.pixels).abs() < 0.01) return true;
    if (jump) _controller.jumpTo(target);
    return false;
  }

  void _showMonth(String key) => _jumpAndHold((rows) => rows.monthOffset(key));

  void _scrollByViews(double views) {
    if (views == double.infinity) return _jumpAndHold((rows) => rows.extent);
    if (!_controller.hasClients) return;
    final position = _controller.position;
    _controller.jumpTo(
      (position.pixels + views * position.viewportDimension).clamp(
        position.minScrollExtent,
        position.maxScrollExtent,
      ),
    );
  }

  void _jumpAndHold(double? Function(PhotosTimelineRows rows) target) {
    final rows = _cutRows?.rows;
    final offset = rows == null ? null : target(rows);
    if (offset == null || !_controller.hasClients) return;
    _controller.jumpTo(
      math.min(_at(offset), _controller.position.maxScrollExtent),
    );
    // After the jump, whose scroll start lets go of an earlier one.
    _pin = target;
  }

  void _backToTop() {
    if (!_controller.hasClients) return;
    final position = _controller.position;
    if (position.pixels <= position.minScrollExtent) return;
    // From far down, start close to the top: scrolling through every month
    // would load it on the way.
    final near = position.minScrollExtent + position.viewportDimension;
    if (position.pixels > near) _controller.jumpTo(near);
    final motion = Theme.of(context).extension<StubeTokens>()!.motion;
    if (MediaQuery.disableAnimationsOf(context)) {
      _controller.jumpTo(position.minScrollExtent);
    } else {
      unawaited(
        _controller.animateTo(
          position.minScrollExtent,
          duration: motion.slow,
          curve: motion.standard,
        ),
      );
    }
  }

  (String, String)? _inView;
  PhotosLibraryMonthName? _title;
  String? _published;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _title = PhotosLibraryMonthTitle.maybeOf(context);
    _scheduleRefresh();
  }

  bool _moving = false;

  void _setMoving(bool moving) {
    if (moving == _moving) return;
    _moving = moving;
    // The months now in view are named before reads go out again, so that those
    // passed on the way are dropped unsent.
    if (!moving) _report();
    widget.onHandleMoving?.call(moving);
  }

  @override
  void dispose() {
    final release = widget.onHandleMoving;
    if (_moving && release != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => release(false));
    }
    _unregister(widget.tileReturn);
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
  _PhotosLibraryCut _cut(PhotosTimelineMetrics metrics, double trailing) {
    final input = (
      widget.months,
      metrics.columns,
      metrics.tileExtent,
      metrics.monthHeadingExtent,
    );
    final old = _cutRows;
    if (old != null && input == _rowsInput) return old;
    _rowsInput = input;
    // Grouped once here: rows are built one at a time while scrolling.
    final shown = [
      for (final month in widget.months)
        month.items == null
            ? null
            : [
                for (final group in _groupByLocalDay(month.items!))
                  for (final (i, item) in group.items.indexed)
                    (item: item, day: group.day, first: i == 0),
              ],
    ];
    final rows = PhotosTimelineRows(
      months: [
        for (var m = 0; m < widget.months.length; m++)
          PhotosTimelineMonthRows(
            widget.months[m].key,
            count: widget.months[m].count,
            ids: shown[m] == null
                ? null
                : [
                    for (final (:item, day: _, first: _) in shown[m]!)
                      PhotosLibraryTileReturn.keyOf(item),
                  ],
          ),
      ],
      metrics: metrics,
    );
    final cut = _cutRows = _PhotosLibraryCut(rows, shown);
    _scheduleRefresh();
    // At the very top, new photos are what the person wants to see.
    if (old != null && _controller.hasClients) {
      final position = _controller.position;
      final pinned = _pin?.call(rows);
      if (pinned != null) {
        final end = _lead + rows.extent + trailing - position.viewportDimension;
        position.correctBy(
          math.max(0.0, math.min(_at(pinned), end)) - position.pixels,
        );
      } else if (position.pixels > _lead) {
        final anchor =
            _held ?? old.rows.anchorAt(_inRows(position), keep: _anchorId);
        final offset = anchor == null ? null : rows.offsetFor(anchor);
        _anchorId = anchor?.id;
        _held = anchor != null && rows.awaits(anchor) ? anchor : null;
        // Moved before this frame lays out, so nothing is seen to jump.
        if (offset != null) {
          position.correctBy(_at(offset) - position.pixels);
        }
      }
    }
    return cut;
  }

  bool _scheduleRefresh() {
    if (!mounted || _refreshScheduled) return false;
    _refreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _refreshScheduled = false;
      if (!mounted) return;
      final header = _headerKey.currentContext?.findRenderObject();
      _lead = header is RenderBox && header.hasSize ? header.size.height : 0;
      _visibilityChanges.value++;
      _report();
    });
    return false;
  }

  /// Names the months on screen, and the top one in the bar once its heading
  /// has scrolled away.
  void _report() {
    final rows = _cutRows?.rows;
    if (rows == null || !_controller.hasClients) return;
    final position = _controller.position;
    final seen = rows.monthsBetween(
      _inRows(position),
      math.max(0, position.pixels - _lead + position.viewportDimension),
    );
    if (!_moving && seen != null && seen != _inView) {
      _inView = seen;
      widget.onMonthsInView?.call(seen.$1, seen.$2);
    }
    final title = _title;
    if (title == null) return;
    String? shown;
    final top = rows.rowAt(_inRows(position));
    if (top >= 0) {
      final row = rows.rows[top];
      final headingGone =
          row.kind != PhotosTimelineRowKind.month ||
          _inRows(position) >= row.offset + row.extent;
      if (headingGone) {
        final key = rows.months[row.month].key;
        shown = _monthName(key);
        title.shorter = _shorterMonthNames(key);
      }
    }
    if (shown == _published && (shown == null || title.value == shown)) return;
    _published = shown;
    title.value = shown;
  }

  String _monthName(String key) =>
      MaterialLocalizations.of(context).formatMonthYear(_monthFromKey(key));

  /// With the year, then without it.
  List<String> _shorterMonthNames(String key) {
    final name = Localizations.localeOf(context).toString();
    // Without that language's dates, English rather than a failure.
    final locale = DateFormat.localeExists(name) ? name : null;
    final month = _monthFromKey(key);
    return [
      DateFormat.yMMM(locale).format(month),
      DateFormat.MMM(locale).format(month),
    ];
  }

  /// What [_monthSize] measured, by width, for the inputs in [_monthSizeInputs].
  final _monthSizes = <double, Size>{};
  (TextStyle?, TextScaler, Locale, String)? _monthSizeInputs;

  /// The longest month name listed, so that every heading has one height. Kept: a Library
  /// of many years has hundreds of months, and the layout is built often.
  Size _monthSize(TextStyle? style, double width) {
    final inputs = (
      style,
      MediaQuery.textScalerOf(context),
      Localizations.localeOf(context),
      [for (final month in widget.months) month.key].join(),
    );
    if (inputs != _monthSizeInputs) {
      _monthSizeInputs = inputs;
      _monthSizes.clear();
    }
    return _monthSizes.putIfAbsent(width, () {
      var widest = Size.zero;
      for (final month in widget.months) {
        PhotosLibraryTimelineGrid.debugMonthsMeasured++;
        final size = _textSize(_monthName(month.key), style, width);
        widest = Size(
          math.max(widest.width, size.width),
          math.max(widest.height, size.height),
        );
      }
      return widest;
    });
  }

  Size _textSize(String text, TextStyle? style, double width) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: style),
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    )..layout(maxWidth: math.max(0, width));
    final size = Size(painter.width, painter.height.ceilToDouble());
    painter.dispose();
    return size;
  }

  @override
  Widget build(BuildContext context) {
    final says = LibraryWords.of(context);
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        final compact =
            constraints.maxHeight.isFinite && constraints.maxHeight < 420;
        return StubeMediaGridDensity(
          initialColumns: StubeMediaGridDensity.columnsFor(width),
          builder: (columns) {
            final inner = width - tokens.space5 * 2;
            final actions = widget.months.any(
              (m) =>
                  (m.selectable && widget.onSelect != null) ||
                  m.onRetry != null ||
                  m.retryWaiting,
            );
            // As high as the theme's button is around its label.
            final button = math.max(
              kMinInteractiveDimension,
              _textSize(says.select, theme.textTheme.labelLarge, inner).height +
                  tokens.space2 * 2,
            );
            // A heading's labels share their line with its button, whose
            // padding is under space5 on each side.
            final labelWidth =
                inner -
                (actions
                    ? math.max(
                        kMinInteractiveDimension + tokens.space5,
                        math.max(
                              _textSize(
                                says.select,
                                theme.textTheme.labelLarge,
                                inner,
                              ).width,
                              _textSize(
                                says.retry,
                                theme.textTheme.labelLarge,
                                inner,
                              ).width,
                            ) +
                            tokens.space5 * 2,
                      )
                    : 0);
            Size monthSize(double width) => _monthSize(
              _monthStyle(theme.textTheme, compact: compact),
              width,
            );

            final beside = monthSize(double.infinity);
            // A name too long to share its line with the button takes the whole
            // width, and the count and the button share the line below.
            final stacked = actions && beside.width > labelWidth;
            final month = monthSize(stacked ? inner : labelWidth);
            final count = _textSize('0', theme.textTheme.bodySmall, labelWidth);
            // A note is a sentence: it gets a second line, on every heading so
            // that they stay one height.
            final meta = widget.months.any((m) => m.note != null)
                ? Size(labelWidth, count.height * 2)
                : _textSize(
                    says.items(
                      88888,
                      MaterialLocalizations.of(context).formatDecimal(88888),
                    ),
                    theme.textTheme.bodySmall,
                    labelWidth,
                  );
            // A short screen puts both on one line while they fit.
            final labels =
                compact &&
                    month.width + tokens.space2 + meta.width <= labelWidth
                ? math.max(month.height, meta.height)
                : month.height + meta.height;
            final block = stacked
                ? month.height + math.max(meta.height, button)
                : actions
                ? math.max(labels, button)
                : labels;
            final cut = _cut(
              PhotosTimelineMetrics(
                columns: columns,
                tileExtent:
                    (width - tokens.space1 / 2 * (columns - 1)) / columns,
                rowSpacing: tokens.space1 / 2,
                monthHeadingExtent: tokens.space2 * 2 + block,
              ),
              tokens.space5,
            );
            return _scrollView(cut, tokens, compact, stacked);
          },
        );
      },
    );
  }

  /// The month of the row at [offset], from the bucket list.
  String? _monthAt(double offset) {
    final rows = _cutRows?.rows;
    final at = rows?.rowAt(math.max(0, offset - _lead)) ?? -1;
    return at < 0 ? null : _monthName(rows!.months[rows.rows[at].month].key);
  }

  Widget _scrollView(
    _PhotosLibraryCut cut,
    StubeTokens tokens,
    bool compact,
    bool stacked,
  ) {
    return Listener(
      onPointerDown: (event) => _fingers.add(event.pointer),
      onPointerUp: (event) => _fingers.remove(event.pointer),
      onPointerCancel: (event) => _fingers.remove(event.pointer),
      child: Stack(
        fit: StackFit.expand,
        children: [
          _observed(cut, tokens, compact, stacked),
          PhotosLibraryTimelineHandle(
            controller: _controller,
            changes: _visibilityChanges,
            monthAt: _monthAt,
            onMoving: _setMoving,
          ),
        ],
      ),
    );
  }

  Widget _observed(
    _PhotosLibraryCut cut,
    StubeTokens tokens,
    bool compact,
    bool stacked,
  ) {
    return _PhotosLibraryVisibilitySignal(
      notifier: _visibilityChanges,
      child: NotificationListener<SizeChangedLayoutNotification>(
        onNotification: (_) {
          widget.tileReturn?.viewportRevision++;
          return _scheduleRefresh();
        },
        child: NotificationListener<ScrollMetricsNotification>(
          onNotification: (_) => _scheduleRefresh(),
          child: NotificationListener<ScrollNotification>(
            onNotification: _onScroll,
            child: SizeChangedLayoutNotifier(
              child: _list(cut, tokens, compact, stacked),
            ),
          ),
        ),
      ),
    );
  }

  bool _onScroll(ScrollNotification notification) {
    if (notification is ScrollStartNotification) {
      _held = null;
      _pin = null;
      if (notification.dragDetails != null) _anchorId = null;
    }
    return _scheduleRefresh();
  }

  Widget _list(
    _PhotosLibraryCut cut,
    StubeTokens tokens,
    bool compact,
    bool stacked,
  ) {
    final rows = cut.rows;
    return CustomScrollView(
      controller: _controller,
      physics: const AlwaysScrollableScrollPhysics(),
      slivers: [
        if (widget.header case final header?)
          SliverToBoxAdapter(
            child: KeyedSubtree(key: _headerKey, child: header),
          ),
        _PhotosLibraryRowList(
          rows: rows,
          delegate: _PhotosLibraryRowDelegate(
            (context, index) => KeyedSubtree(
              key: cut.keys[index],
              child: _row(cut, rows.rows[index], tokens, compact, stacked),
            ),
            height: rows.extent,
            childCount: rows.rows.length,
            findChildIndexCallback: (key) => cut.indexes[key],
          ),
        ),
        SliverToBoxAdapter(child: SizedBox(height: tokens.space5)),
      ],
    );
  }

  Widget _row(
    _PhotosLibraryCut cut,
    PhotosTimelineRow row,
    StubeTokens tokens,
    bool compact,
    bool stacked,
  ) {
    final says = LibraryWords.of(context);
    final month = widget.months[row.month];
    final localizations = MaterialLocalizations.of(context);
    final theme = Theme.of(context);
    final headingPadding = EdgeInsets.fromLTRB(
      tokens.space5,
      tokens.space2,
      tokens.space5,
      tokens.space2,
    );
    final items = month.items;
    final pictures = cut.shown[row.month];
    switch (row.kind) {
      case PhotosTimelineRowKind.month:
        final shown = items?.length ?? month.count;
        final select = month.selectable && widget.selectedIds == null
            ? widget.onSelect
            : null;
        return Padding(
          padding: headingPadding,
          child: _PhotosLibraryMonthBlock(
            stacked: stacked,
            monthLabel: _monthName(month.key),
            count:
                month.note ??
                says.items(shown, localizations.formatDecimal(shown)),
            compact: compact,
            headingFocus: month.key == widget.headingMonth
                ? widget.headingFocus
                : null,
            actionLabel: month.onRetry == null && !month.retryWaiting
                ? says.select
                : says.retry,
            actionWaiting: month.retryWaiting,
            onAction:
                month.onRetry ??
                (select == null || items == null || month.retryWaiting
                    ? null
                    : () => select(month.key)),
          ),
        );
      case PhotosTimelineRowKind.tiles:
        final size = cut.rows.metrics.tileExtent;
        return Align(
          alignment: AlignmentDirectional.topStart,
          child: SizedBox(
            height: size,
            child: Row(
              // An unloaded tile has no content to give it a height.
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (var i = 0; i < row.count; i++) ...[
                  if (i > 0) SizedBox(width: tokens.space1 / 2),
                  SizedBox(
                    width: size,
                    child: pictures == null
                        ? ExcludeSemantics(
                            child: ColoredBox(
                              color: theme.colorScheme.surfaceContainerHighest,
                            ),
                          )
                        : _cell(
                            pictures[row.first + i],
                            selectable: month.selectable,
                          ),
                  ),
                ],
              ],
            ),
          ),
        );
    }
  }

  /// The date of a day's chip. A day of an older year than the newest month
  /// names it, since its month heading may have scrolled away.
  String _chipDate(DateTime day, MaterialLocalizations localizations) {
    // Months come newest first.
    final newest = _monthFromKey(widget.months.first.key).year;
    return day.year == newest
        ? localizations.formatShortMonthDay(day)
        : localizations.formatShortDate(day);
  }

  /// A tile, and on the first of a day the day's heading for a screen reader,
  /// read before it.
  Widget _cell(_PhotosLibraryPicture picture, {required bool selectable}) {
    final (:item, :day, :first) = picture;
    final localizations = MaterialLocalizations.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Semantics(
      container: first,
      explicitChildNodes: first,
      child: Stack(
        fit: StackFit.expand,
        children: [
          Semantics(
            sortKey: first ? const OrdinalSortKey(1) : null,
            child: _tile(
              item,
              day,
              selectable: selectable,
              dateChip: first ? _chipDate(day, localizations) : null,
            ),
          ),
          if (first)
            PositionedDirectional(
              top: 0,
              start: 0,
              child: Semantics(
                container: true,
                header: true,
                sortKey: const OrdinalSortKey(0),
                label: localizations.formatFullDate(day),
                child: SizedBox.square(dimension: tokens.targetMin),
              ),
            ),
        ],
      ),
    );
  }

  Widget _tile(
    PhotosTimelineBucketItem item,
    DateTime day, {
    required bool selectable,
    String? dateChip,
  }) => _PhotosLibraryTile(
    dateChip: dateChip,
    onLongPress: selectable ? widget.onLongPress : null,
    menu: widget.menuOf?.call(item, selectable: selectable),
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

/// The rows of one layout with what building them needs, made once per change:
/// the list rebuilds whenever a thumbnail arrives.
class _PhotosLibraryCut {
  _PhotosLibraryCut(this.rows, this.shown) {
    for (var i = 0; i < rows.rows.length; i++) {
      final row = rows.rows[i];
      final month = rows.months[row.month];
      final ids = month.ids;
      // A row keeps its element, and its tiles their thumbnails, while rows
      // arrive above it: it is named by what it shows, not where it is.
      final key = ValueKey(
        ids != null && row.kind == PhotosTimelineRowKind.tiles
            ? '${month.key}/${ids[row.first]}'
            : '${month.key}/${row.kind.name}/${row.first}',
      );
      keys.add(key);
      indexes[key] = i;
    }
  }

  final PhotosTimelineRows rows;

  /// Each month's pictures in the order shown, or null while it is not loaded.
  final List<List<_PhotosLibraryPicture>?> shown;

  final List<Key> keys = [];
  final Map<Key, int> indexes = {};
}

/// [SliverVariedExtentList] finds a row by adding up every height above it, on
/// every layout. The rows already know where they start.
class _PhotosLibraryRowList extends SliverVariedExtentList {
  _PhotosLibraryRowList({required super.delegate, required this.rows})
    : super(
        itemExtentBuilder: (index, _) =>
            index < rows.rows.length ? rows.rows[index].extent : null,
      );

  final PhotosTimelineRows rows;

  @override
  RenderSliverVariedExtentList createRenderObject(BuildContext context) =>
      _RenderPhotosLibraryRows(
        childManager: context as SliverMultiBoxAdaptorElement,
        itemExtentBuilder: itemExtentBuilder,
        rows: rows,
      );

  @override
  void updateRenderObject(
    BuildContext context,
    RenderSliverVariedExtentList renderObject,
  ) {
    super.updateRenderObject(context, renderObject);
    (renderObject as _RenderPhotosLibraryRows).rows = rows;
  }
}

class _RenderPhotosLibraryRows extends RenderSliverVariedExtentList {
  _RenderPhotosLibraryRows({
    required super.childManager,
    required super.itemExtentBuilder,
    required this._rows,
  });

  PhotosTimelineRows _rows;
  set rows(PhotosTimelineRows value) {
    if (identical(_rows, value)) return;
    _rows = value;
    markNeedsLayout();
  }

  @override
  double indexToLayoutOffset(double itemExtent, int index) =>
      index < _rows.rows.length ? _rows.rows[index].offset : _rows.extent;

  int _indexAt(double scrollOffset) => math.max(
    0,
    // A boundary belongs to the row that ends there, as in the sliver.
    _rows.rowAt(math.max(0, scrollOffset - precisionErrorTolerance)),
  );

  @override
  int getMinChildIndexForScrollOffset(double scrollOffset, double itemExtent) =>
      _indexAt(scrollOffset);

  @override
  int getMaxChildIndexForScrollOffset(double scrollOffset, double itemExtent) =>
      _indexAt(scrollOffset);

  @override
  double computeMaxScrollOffset(
    SliverConstraints constraints,
    double itemExtent,
  ) => _rows.extent;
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

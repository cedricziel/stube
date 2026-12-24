import 'dart:async' show unawaited;
import 'dart:math' as math;

import 'package:flutter/foundation.dart'
    show mapEquals, precisionErrorTolerance;
import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_tile_return.dart';
import 'photos_library_visibility.dart';
import 'photos_timeline_layout.dart';
import 'photos_timeline_rows.dart';

part 'photos_library_timeline_grid.dart';

/// A thumbnail that failed for a reason that may pass.
///
/// [onRetry] is null while a Retry-After delay still applies.
@immutable
class PhotosLibraryTileRetry {
  /// Creates the retry affordance for one tile.
  const PhotosLibraryTileRetry({this.onRetry});

  /// Asks for the thumbnail again; null while the button is disabled.
  final VoidCallback? onRetry;
}

/// Presents one already-loaded Library month in server order.
///
/// The caller owns loading, request limits, authorization, retries and image
/// cache lifetime. This widget only groups the supplied items and lays them out.
class PhotosLibraryMonthGrid extends StatelessWidget {
  /// Creates the presentation for one loaded month.
  const PhotosLibraryMonthGrid({
    required this.bucketKey,
    required this.items,
    this.imageForAsset,
    this.onThumbnailDemand,
    this.onThumbnailRelease,
    this.retryForAsset,
    this.onSelect,
    this.selectedIds,
    this.onOpen,
    this.onOpenVideo,
    this.onLoadOlder,
    this.onLoadNewer,
    this.scrollIdentity = 0,
    this.headingFocus,
    this.semanticsEpoch = 0,
    this.tileReturn,
    super.key,
  });

  /// The server key identifying the loaded month, formatted as `YYYY-MM`.
  final String bucketKey;

  /// Items in the order supplied by the Photos timeline endpoint.
  final List<PhotosTimelineBucketItem> items;

  /// Returns an image already owned by the month loader, if one is available.
  final ImageProvider? Function(PhotosTimelineBucketItem item)? imageForAsset;

  /// Asks the month loader for a thumbnail when a tile enters the lazy grid.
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

  /// Starts selection from the month heading.
  final VoidCallback? onSelect;

  /// Checked photos, or null outside selection mode.
  final Set<String>? selectedIds;

  /// Opens or selects a still.
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  /// Requests the next older month after a deliberate user scroll reaches the
  /// end of this loaded month. The caller owns request and cursor state.
  final VoidCallback? onLoadOlder;

  /// Requests the next newer month after a deliberate user scroll reaches the
  /// top, or from the Newer button there; null in the newest month.
  final VoidCallback? onLoadNewer;

  /// Remains stable across same-month updates and changes on month navigation.
  final int scrollIdentity;

  /// The focus node of the month heading: programmatically focusable, never a
  /// tab stop. The screen owns it.
  final FocusNode? headingFocus;

  /// Changes when the screen retires the grid after an automatic dismissal;
  /// each tile then gets a fresh semantics node, so a screen reader's remembered
  /// node no longer names it.
  final int semanticsEpoch;

  /// Lets the screen focus and reveal one tile after a viewer closes by Back.
  final PhotosLibraryTileReturn? tileReturn;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final localizations = MaterialLocalizations.of(context);
    final dayGroups = _groupByLocalDay(items);
    final monthLabel = localizations.formatMonthYear(_monthFromKey(bucketKey));
    final count = _countLabel(
      localizations,
      dayGroups.fold(0, (total, group) => total + group.items.length),
    );
    final positions = <String, (int, int)>{
      for (var g = 0; g < dayGroups.length; g++)
        for (var i = 0; i < dayGroups[g].items.length; i++)
          PhotosLibraryTileReturn.keyOf(dayGroups[g].items[i]): (g, i),
    };

    return LayoutBuilder(
      builder: (context, constraints) {
        final compactHeading =
            constraints.maxHeight.isFinite && constraints.maxHeight < 420;
        // Keep the compact grid's 360 dp budget for three columns.
        const widthPerColumn = 120.0;
        final initialColumns = switch (constraints.maxWidth / widthPerColumn) {
          < 3 => 2,
          < 5 => 3,
          < 7 => 5,
          _ => 7,
        };
        Widget buildGrid(int columns) => _PhotosLibraryVisibilityViewport(
          key: ValueKey('$scrollIdentity:$bucketKey'),
          onLoadOlder: onLoadOlder,
          onLoadNewer: onLoadNewer,
          scrollIdentity: scrollIdentity,
          bucketKey: bucketKey,
          monthLabel: monthLabel,
          tileReturn: tileReturn,
          positions: positions,
          columns: columns,
          paneWidth: constraints.maxWidth,
          slivers: <Widget>[
            SliverToBoxAdapter(
              child: Padding(
                padding: EdgeInsets.fromLTRB(
                  tokens.space5,
                  tokens.space4,
                  tokens.space5,
                  tokens.space2,
                ),
                child: _PhotosLibraryMonthBlock(
                  monthLabel: monthLabel,
                  count: count,
                  compact: compactHeading,
                  headingFocus: headingFocus,
                  onSelect: onSelect,
                ),
              ),
            ),
            for (final group in dayGroups) ...<Widget>[
              SliverToBoxAdapter(
                child: Padding(
                  padding: EdgeInsets.fromLTRB(
                    tokens.space5,
                    tokens.space4,
                    tokens.space5,
                    tokens.space2,
                  ),
                  child: Semantics(
                    header: true,
                    label: localizations.formatFullDate(group.day),
                    excludeSemantics: true,
                    child: Text(
                      localizations.formatMediumDate(group.day),
                      style: Theme.of(context).textTheme.titleSmall,
                      softWrap: true,
                    ),
                  ),
                ),
              ),
              SliverPadding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space5),
                sliver: SliverGrid(
                  gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                    crossAxisCount: columns,
                    childAspectRatio: 1,
                    mainAxisSpacing: tokens.space1,
                    crossAxisSpacing: tokens.space1,
                  ),
                  delegate: SliverChildBuilderDelegate(
                    (context, index) => _PhotosLibraryTile(
                      item: group.items[index],
                      thumb: imageForAsset?.call(group.items[index]),
                      onThumbnailDemand: onThumbnailDemand,
                      onThumbnailRelease: onThumbnailRelease,
                      retry: retryForAsset?.call(group.items[index]),
                      selected: selectedIds?.contains(group.items[index].id),
                      onOpen: onOpen,
                      onOpenVideo: onOpenVideo,
                      semanticsEpoch: semanticsEpoch,
                      tileReturn: tileReturn,
                      dayLabel: localizations.formatFullDate(group.day),
                    ),
                    childCount: group.items.length,
                  ),
                ),
              ),
            ],
          ],
        );
        return StubeMediaGridDensity(
          initialColumns: initialColumns,
          builder: buildGrid,
        );
      },
    );
  }
}

/// The month heading with the number of tiles shown under it.
///
/// A short viewport puts the count on the heading's line, so the block takes
/// no extra height; it wraps below only when the line is full.
class _PhotosLibraryMonthBlock extends StatelessWidget {
  const _PhotosLibraryMonthBlock({
    required this.monthLabel,
    required this.count,
    required this.compact,
    required this.headingFocus,
    required this.onSelect,
    this.actionLabel = 'Select',
  });

  final String actionLabel;
  final String monthLabel;
  final String count;
  final bool compact;
  final VoidCallback? onSelect;
  final FocusNode? headingFocus;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final heading = Focus(
      focusNode: headingFocus,
      skipTraversal: true,
      child: Text(
        monthLabel,
        key: const ValueKey('photos-library-month-heading'),
        style: compact ? text.titleMedium : text.headlineSmall,
        softWrap: true,
      ),
    );
    final meta = Text(
      count,
      key: const ValueKey('photos-library-month-count'),
      style: text.bodySmall,
      softWrap: true,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
    );
    final labels = compact
        ? Wrap(
            crossAxisAlignment: WrapCrossAlignment.end,
            spacing: tokens.space2,
            children: [heading, meta],
          )
        : Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [heading, meta],
          );
    if (onSelect == null) return labels;
    return Row(
      children: [
        Expanded(child: labels),
        TextButton(onPressed: onSelect, child: Text(actionLabel)),
      ],
    );
  }
}

String _countLabel(MaterialLocalizations localizations, int tiles) =>
    '${localizations.formatDecimal(tiles)} ${tiles == 1 ? 'item' : 'items'}';

class _PhotosLibraryDayGroup {
  _PhotosLibraryDayGroup(this.day);

  final DateTime day;
  final List<PhotosTimelineBucketItem> items = [];
}

class _PhotosLibraryVisibilityViewport extends StatefulWidget {
  const _PhotosLibraryVisibilityViewport({
    required this.slivers,
    required this.bucketKey,
    required this.monthLabel,
    required this.scrollIdentity,
    required this.positions,
    required this.columns,
    required this.paneWidth,
    this.tileReturn,
    this.onLoadOlder,
    this.onLoadNewer,
    super.key,
  });

  final PhotosLibraryTileReturn? tileReturn;

  /// Each tile's day group and index in it, by its [PhotosLibraryTileReturn] key.
  final Map<String, (int, int)> positions;
  final int columns;
  final double paneWidth;
  final List<Widget> slivers;
  final String bucketKey;

  /// The month as the heading names it.
  final String monthLabel;
  final int scrollIdentity;
  final VoidCallback? onLoadOlder;
  final VoidCallback? onLoadNewer;

  @override
  State<_PhotosLibraryVisibilityViewport> createState() =>
      _PhotosLibraryVisibilityViewportState();
}

class _PhotosLibraryVisibilityViewportState
    extends State<_PhotosLibraryVisibilityViewport> {
  final ScrollController _controller = ScrollController();
  final ValueNotifier<int> _visibilityChanges = ValueNotifier<int>(0);
  bool _visibilityRefreshScheduled = false;
  bool _userDragActive = false;
  bool _monthRequestedInDrag = false;
  VoidCallback? _gestureOlderCallback;
  VoidCallback? _gestureNewerCallback;

  /// How far a drag must pull past an end of the list to open the next month:
  /// more than a nudge.
  static const double _monthPull = 60;

  /// How far this drag has pulled past an end, below zero at the top.
  double _pulled = 0;

  /// One closure for the state's life: a tear-off is new each time, so the
  /// slot could not otherwise be compared with [identical].
  late final bool Function(String, {required bool jump}) _scrollToCallback =
      _scrollTo;

  late final PhotosLibraryPlace? Function() _capturePlaceCallback =
      _capturePlace;

  late final bool Function() _backToTopCallback = _backToTop;

  /// Set once the person has scrolled this grid, so a place kept from the grid
  /// before it never moves a list they are already reading.
  bool _scrolledByPerson = false;

  @override
  void initState() {
    super.initState();
    final tileReturn = widget.tileReturn;
    tileReturn?.scrollTo = _scrollToCallback;
    tileReturn?.capturePlace = _capturePlaceCallback;
    tileReturn?.backToTop = _backToTopCallback;
    final previous = tileReturn?.shownMonth;
    tileReturn?.shownMonth = widget.bucketKey;
    if (previous != null && previous != widget.bucketKey) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _announceMonth());
    }
    final place = tileReturn?.place;
    if (place != null) {
      tileReturn!.place = null;
      if (place.bucketKey == widget.bucketKey &&
          place.scrollIdentity == widget.scrollIdentity) {
        WidgetsBinding.instance.addPostFrameCallback((_) => _putBack(place));
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final title = PhotosLibraryMonthTitle.maybeOf(context);
    if (!identical(_title, title)) {
      _clearTitle();
      _title = title;
    }
    _scheduleVisibilityRefresh();
  }

  /// Where the bar above shows the month once its heading is out of view.
  PhotosLibraryMonthName? _title;

  /// What this grid last wrote to [_title].
  String? _published;

  void _publishTitle() {
    final title = _title;
    if (title == null || !_controller.hasClients) return;
    final shown = _controller.position.pixels >= _headingEnd()
        ? widget.monthLabel
        : null;
    if (shown == _published && (shown == null || title.value == shown)) return;
    _published = shown;
    title.value = shown;
  }

  /// Takes this grid's month out of the bar, unless another grid wrote its own.
  void _clearTitle() {
    final title = _title;
    final published = _published;
    _published = null;
    if (title == null || published == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (title.value == published) title.value = null;
    });
  }

  /// The scroll offset at which the month heading has left the screen. It comes
  /// after the Newer button, if there is one.
  double _headingEnd() {
    final headings = <RenderSliver>[];
    void walk(RenderObject node) {
      if (node is RenderSliverToBoxAdapter) {
        headings.add(node);
      } else if (node is! RenderSliverGrid) {
        node.visitChildren(walk);
      }
    }

    walk(context.findRenderObject()!);
    final heading = headings.elementAtOrNull(
      widget.onLoadNewer == null ? 0 : 1,
    );
    final extent = heading?.geometry?.scrollExtent;
    return extent == null
        ? double.infinity
        : heading!.constraints.precedingScrollExtent + extent;
  }

  @override
  void didUpdateWidget(_PhotosLibraryVisibilityViewport oldWidget) {
    super.didUpdateWidget(oldWidget);
    // While the viewer covers the grid, Back owns the return position.
    // The same photo stays where it was when the pane changes width, and when photos are added or
    // removed above it (a refresh): the render objects still hold the old layout here.
    if ((widget.paneWidth != oldWidget.paneWidth ||
            widget.columns != oldWidget.columns ||
            !mapEquals(widget.positions, oldWidget.positions)) &&
        _controller.hasClients &&
        ModalRoute.isCurrentOf(context) != false) {
      _keepTopRow(oldWidget);
    }
    if (oldWidget.tileReturn != widget.tileReturn) {
      if (identical(oldWidget.tileReturn?.scrollTo, _scrollToCallback)) {
        oldWidget.tileReturn?.scrollTo = null;
      }
      if (identical(
        oldWidget.tileReturn?.capturePlace,
        _capturePlaceCallback,
      )) {
        oldWidget.tileReturn?.capturePlace = null;
      }
      if (identical(oldWidget.tileReturn?.backToTop, _backToTopCallback)) {
        oldWidget.tileReturn?.backToTop = null;
      }
      widget.tileReturn?.scrollTo = _scrollToCallback;
      widget.tileReturn?.capturePlace = _capturePlaceCallback;
      widget.tileReturn?.backToTop = _backToTopCallback;
    }
  }

  /// Says which month is open now: it can open at its end, far from its heading.
  void _announceMonth() {
    if (!mounted ||
        !PhotosLibraryVisibility.of(context) ||
        ModalRoute.isCurrentOf(context) == false) {
      return;
    }
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        widget.monthLabel,
        Directionality.of(context),
      ),
    );
  }

  // Keep the original photo through successive width changes. It may
  // no longer be the first tile in its row after the first resize.
  String? _anchor;

  void _keepTopRow(_PhotosLibraryVisibilityViewport oldWidget) {
    final top = _topPhoto(oldWidget.positions, oldWidget.columns);
    if (top == null) return;
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _jumpBack(top.key, top.rowOffset),
    );
  }

  /// The photo whose row is at the top of the screen in the layout now on
  /// screen, and how far the screen's top edge is below the row's top. Null
  /// while the month heading is still at the top.
  ({String key, double rowOffset})? _topPhoto(
    Map<String, (int, int)> positions,
    int columns,
  ) {
    final pixels = _controller.position.pixels;
    final grids = _dayGrids();
    for (var day = 0; day < grids.length; day++) {
      final grid = grids[day];
      if (grid.geometry == null) continue;
      final offset = pixels - grid.constraints.precedingScrollExtent;
      if (offset >= grid.geometry!.scrollExtent) continue;
      // Leave the month heading alone. Between days, measure from the
      // following day's first row so the visible heading stays above it.
      if (day == 0 && offset < 0) return null;
      final layout = grid.gridDelegate.getLayout(grid.constraints);
      var first = offset < 0
          ? 0
          : layout.getMinChildIndexForScrollOffset(offset);
      final row = layout.getGeometryForChildIndex(first);
      if (offset >= row.trailingScrollOffset) {
        first += columns;
      } else if (row.trailingScrollOffset - offset < row.mainAxisExtent / 2) {
        // Only a strip of this row shows: anchor to the next row, or the
        // next day's first, so what fills the screen stays where it is when
        // this row moves.
        if (positions.containsValue((day, first + columns))) {
          first += columns;
        } else if (day + 1 < grids.length) {
          continue;
        }
      }
      final previous = positions[_anchor];
      if (previous == null ||
          previous.$1 != day ||
          previous.$2 < first ||
          previous.$2 >= first + columns) {
        _anchor = positions.entries
            .where((entry) => entry.value == (day, first))
            .firstOrNull
            ?.key;
      }
      final key = _anchor;
      if (key == null) return null;
      return (
        key: key,
        rowOffset: offset - layout.getGeometryForChildIndex(first).scrollOffset,
      );
    }
    return null;
  }

  PhotosLibraryPlace? _capturePlace() {
    if (!_controller.hasClients) return null;
    final top = _topPhoto(widget.positions, widget.columns);
    if (top == null) return null;
    return PhotosLibraryPlace(
      id: PhotosLibraryTileReturn.idOf(top.key),
      rowOffset: top.rowOffset,
      bucketKey: widget.bucketKey,
      scrollIdentity: widget.scrollIdentity,
    );
  }

  /// Puts a photo kept across a refresh back where it was, once this grid has
  /// laid out. A grid the person has scrolled, or one under the viewer, whose
  /// Back owns the position, stays as it is.
  void _putBack(PhotosLibraryPlace place) {
    if (!mounted || !_controller.hasClients || _scrolledByPerson) return;
    if (ModalRoute.isCurrentOf(context) == false) return;
    if (place.id == null) {
      _controller.jumpTo(_controller.position.maxScrollExtent);
      return;
    }
    final key = widget.positions.keys
        .where((key) => PhotosLibraryTileReturn.idOf(key) == place.id)
        .firstOrNull;
    if (key != null) _jumpBack(key, place.rowOffset);
  }

  /// Scrolls so the tile named by [key] is [rowOffset] above the screen's top
  /// edge, unless it already is or a scroll is under way: a jump would end a
  /// drag or fling, and someone moving the list does not need it put back.
  void _jumpBack(String key, double rowOffset) {
    if (!mounted || !_controller.hasClients) return;
    final tile = _tileBounds(key);
    if (tile == null || tile.height < 1) return;
    final position = _controller.position;
    if (position.isScrollingNotifier.value) return;
    final target = (tile.top + math.min(rowOffset, tile.height - 1)).clamp(
      position.minScrollExtent,
      position.maxScrollExtent,
    );
    if ((target - position.pixels).abs() >= 0.01) _controller.jumpTo(target);
  }

  List<RenderSliverGrid> _dayGrids() {
    final grids = <RenderSliverGrid>[];
    void walk(RenderObject node) {
      if (node is RenderSliverGrid) {
        grids.add(node);
      } else {
        node.visitChildren(walk);
      }
    }

    walk(context.findRenderObject()!);
    return grids;
  }

  ({double top, double height})? _tileBounds(String key) {
    final at = widget.positions[key];
    if (at == null) return null;
    final grids = _dayGrids();
    if (at.$1 >= grids.length) return null;
    final grid = grids[at.$1];
    final box = grid.gridDelegate
        .getLayout(grid.constraints)
        .getGeometryForChildIndex(at.$2);
    final top = grid.constraints.precedingScrollExtent + box.scrollOffset;
    return (top: top, height: box.mainAxisExtent);
  }

  /// Whether the tile named by [key] is fully in view; when it is not and
  /// [jump] is set, jumps by the least that brings its nearest edge into view.
  /// The tile's own offset comes from its day group's laid-out grid, so a tile
  /// that was never built is placed too.
  bool _scrollTo(String key, {required bool jump}) {
    if (!_controller.hasClients) return false;
    final tile = _tileBounds(key);
    if (tile == null) return false;
    final top = tile.top;
    final position = _controller.position;
    var target = position.pixels;
    if (top < target) {
      target = top;
    } else if (top + tile.height > target + position.viewportDimension) {
      target = top + tile.height - position.viewportDimension;
    }
    target = target.clamp(position.minScrollExtent, position.maxScrollExtent);
    if ((target - position.pixels).abs() < 0.01) return true;
    if (jump) _controller.jumpTo(target);
    return false;
  }

  bool _backToTop() {
    if (!_controller.hasClients) return true;
    final position = _controller.position;
    if (position.pixels <= position.minScrollExtent) {
      return widget.onLoadNewer == null;
    }
    // From far down, start close to the top: scrolling through the whole month
    // would load the thumbnails on the way.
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
    return true;
  }

  @override
  void dispose() {
    if (identical(widget.tileReturn?.scrollTo, _scrollToCallback)) {
      widget.tileReturn?.scrollTo = null;
    }
    if (identical(widget.tileReturn?.capturePlace, _capturePlaceCallback)) {
      widget.tileReturn?.capturePlace = null;
    }
    if (identical(widget.tileReturn?.backToTop, _backToTopCallback)) {
      widget.tileReturn?.backToTop = null;
    }
    _clearTitle();
    _controller.dispose();
    _visibilityChanges.dispose();
    super.dispose();
  }

  bool _onScroll(ScrollNotification notification) {
    _scheduleVisibilityRefresh();
    if (notification is ScrollStartNotification) _scrolledByPerson = true;
    if (notification is ScrollStartNotification &&
        notification.dragDetails != null) {
      _beginUserDrag();
    } else if (notification is ScrollUpdateNotification &&
        notification.dragDetails != null) {
      if (!_userDragActive) _beginUserDrag();
      _pullMonth(
        notification.metrics,
        notification.dragDetails!,
        moved: notification.scrollDelta ?? 0,
      );
    } else if (notification is OverscrollNotification &&
        notification.dragDetails != null) {
      if (!_userDragActive) _beginUserDrag();
      _pullMonth(
        notification.metrics,
        notification.dragDetails!,
        overscroll: notification.overscroll,
      );
    } else if (notification is ScrollEndNotification) {
      _userDragActive = false;
      _gestureOlderCallback = null;
      _gestureNewerCallback = null;
    }
    return false;
  }

  void _beginUserDrag() {
    _anchor = null;
    _userDragActive = true;
    _monthRequestedInDrag = false;
    _pulled = 0;
    _gestureOlderCallback = widget.onLoadOlder;
    _gestureNewerCallback = widget.onLoadNewer;
  }

  /// Opens the next month once per drag that pulls [_monthPull] past an end of
  /// the list: the older one below, the newer one above. Only the way past the
  /// end counts, so the drag that reaches it may go on. [overscroll] is what a
  /// list that stops at its end refused to move.
  void _pullMonth(
    ScrollMetrics metrics,
    DragUpdateDetails drag, {
    double moved = 0,
    double? overscroll,
  }) {
    if (_monthRequestedInDrag || metrics.maxScrollExtent <= 0) return;
    final before = metrics.pixels - moved;
    final past =
        overscroll ??
        (metrics.pixels > metrics.maxScrollExtent
            ? _wayPast(before - metrics.maxScrollExtent, metrics, drag)
            : metrics.pixels < metrics.minScrollExtent
            ? _wayPast(metrics.minScrollExtent - before, metrics, drag)
            : null);
    if (past == null) {
      _pulled = 0;
      return;
    }
    _pulled += past;
    if (_pulled.abs() < _monthPull) return;
    _monthRequestedInDrag = true;
    final down = _pulled > 0;
    final callback = down ? _gestureOlderCallback : _gestureNewerCallback;
    final current = down ? widget.onLoadOlder : widget.onLoadNewer;
    if (callback != null && identical(callback, current)) callback();
  }

  /// How far the finger moved past the end in this update. A list that bounces
  /// moves less than the finger there, so the finger counts, except in the
  /// update that crosses the end: [beyond] is how far past it was before.
  double _wayPast(
    double beyond,
    ScrollMetrics metrics,
    DragUpdateDetails drag,
  ) => beyond >= 0
      ? -(drag.primaryDelta ?? 0)
      : metrics.pixels -
            metrics.pixels.clamp(
              metrics.minScrollExtent,
              metrics.maxScrollExtent,
            );

  void _invokeOlderAction(VoidCallback callback) {
    if (identical(callback, widget.onLoadOlder)) callback();
  }

  bool _onMetrics(ScrollMetricsNotification _) {
    return _scheduleVisibilityRefresh();
  }

  bool _onSizeChanged(SizeChangedLayoutNotification _) {
    widget.tileReturn?.viewportRevision++;
    return _scheduleVisibilityRefresh();
  }

  bool _scheduleVisibilityRefresh() {
    if (!mounted || _visibilityRefreshScheduled) return false;
    _visibilityRefreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _visibilityRefreshScheduled = false;
      if (!mounted) return;
      _visibilityChanges.value++;
      _publishTitle();
    });
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return _PhotosLibraryVisibilitySignal(
      notifier: _visibilityChanges,
      child: NotificationListener<SizeChangedLayoutNotification>(
        onNotification: _onSizeChanged,
        child: NotificationListener<ScrollMetricsNotification>(
          onNotification: _onMetrics,
          child: NotificationListener<ScrollNotification>(
            onNotification: _onScroll,
            child: SizeChangedLayoutNotifier(
              child: CustomScrollView(
                key: PageStorageKey<String>(
                  'photos-library:${widget.scrollIdentity}:${widget.bucketKey}',
                ),
                controller: _controller,
                physics: const AlwaysScrollableScrollPhysics(),
                slivers: <Widget>[
                  if (widget.onLoadNewer case final callback?)
                    SliverToBoxAdapter(
                      child: Padding(
                        padding: EdgeInsets.only(top: tokens.space2),
                        child: Center(
                          child: TextButton(
                            key: const ValueKey('photos-library-newer-action'),
                            onPressed: callback,
                            child: const Text('Newer'),
                          ),
                        ),
                      ),
                    ),
                  ...widget.slivers,
                  if (widget.onLoadOlder case final callback?)
                    SliverToBoxAdapter(
                      child: Padding(
                        padding: EdgeInsets.fromLTRB(
                          tokens.space5,
                          tokens.space2,
                          tokens.space5,
                          tokens.space5,
                        ),
                        child: Center(
                          child: TextButton(
                            key: const ValueKey('photos-library-older-action'),
                            onPressed: () => _invokeOlderAction(callback),
                            child: const Text('Older'),
                          ),
                        ),
                      ),
                    )
                  else
                    SliverToBoxAdapter(child: SizedBox(height: tokens.space5)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _PhotosLibraryVisibilitySignal
    extends InheritedNotifier<ValueNotifier<int>> {
  const _PhotosLibraryVisibilitySignal({
    required super.notifier,
    required super.child,
  });

  static ValueNotifier<int>? maybeOf(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<_PhotosLibraryVisibilitySignal>()
      ?.notifier;
}

/// The photos of [items] in the order the grid renders them, the order a
/// viewer steps through: by local day in first-seen order, videos left out.
List<PhotosTimelineBucketItem> photosLibraryRenderedStills(
  List<PhotosTimelineBucketItem> items,
) => [
  for (final group in _groupByLocalDay(items))
    for (final item in group.items)
      if (item.kind == 'photo') item,
];

List<_PhotosLibraryDayGroup> _groupByLocalDay(
  List<PhotosTimelineBucketItem> items,
) {
  final groups = <DateTime, _PhotosLibraryDayGroup>{};
  for (final item in items) {
    final day = _localDay(item.takenLocal);
    groups.putIfAbsent(day, () => _PhotosLibraryDayGroup(day)).items.add(item);
  }
  return groups.values.toList(growable: false);
}

DateTime _localDay(String takenLocal) {
  final match = RegExp(r'^(\d{4})-(\d{2})-(\d{2})').firstMatch(takenLocal);
  if (match == null) {
    throw FormatException('takenLocal must start with a local calendar date');
  }
  final year = int.parse(match[1]!);
  final month = int.parse(match[2]!);
  final day = int.parse(match[3]!);
  final localDay = DateTime(year, month, day);
  if (localDay.year != year || localDay.month != month || localDay.day != day) {
    throw FormatException('takenLocal contains an invalid local calendar date');
  }
  return localDay;
}

DateTime _monthFromKey(String key) {
  final match = RegExp(r'^(\d{4})-(\d{2})$').firstMatch(key);
  if (match == null) {
    throw FormatException('timeline bucket key must be YYYY-MM');
  }
  final year = int.parse(match[1]!);
  final month = int.parse(match[2]!);
  final localMonth = DateTime(year, month);
  if (localMonth.year != year || localMonth.month != month) {
    throw FormatException('timeline bucket key contains an invalid month');
  }
  return localMonth;
}

class _PhotosLibraryTile extends StatefulWidget {
  const _PhotosLibraryTile({
    required this.item,
    this.selected,
    required this.dayLabel,
    this.thumb,
    this.onThumbnailDemand,
    this.onThumbnailRelease,
    this.retry,
    this.onOpen,
    this.onOpenVideo,
    this.semanticsEpoch = 0,
    this.tileReturn,
    super.key,
  });

  final PhotosLibraryTileReturn? tileReturn;
  final int semanticsEpoch;
  final PhotosLibraryTileRetry? retry;
  final PhotosTimelineBucketItem item;
  final bool? selected;
  final String dayLabel;
  final ImageProvider? thumb;
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailDemand;
  final ValueChanged<PhotosTimelineBucketItem>? onThumbnailRelease;
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  @override
  State<_PhotosLibraryTile> createState() => _PhotosLibraryTileState();
}

class _PhotosLibraryTileState extends State<_PhotosLibraryTile> {
  ValueNotifier<int>? _visibilityChanges;
  bool _demanded = false;

  /// Whether this tile asked for its thumbnail since it was last on screen.
  /// Unlike [_demanded], it survives a new callback.
  bool _waiting = false;
  final _focus = FocusNode(debugLabel: 'photos library tile');

  @override
  void initState() {
    super.initState();
    _register();
    _updateThumbnailDemand();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final changes = _PhotosLibraryVisibilitySignal.maybeOf(context);
    if (changes == _visibilityChanges) return;
    _visibilityChanges?.removeListener(_updateThumbnailDemand);
    _visibilityChanges = changes;
    _visibilityChanges?.addListener(_updateThumbnailDemand);
    _updateThumbnailDemand();
  }

  @override
  void didUpdateWidget(_PhotosLibraryTile oldWidget) {
    super.didUpdateWidget(oldWidget);
    _unregister(oldWidget);
    _register();
    final itemChanged =
        oldWidget.item.id != widget.item.id ||
        oldWidget.item.thumbV != widget.item.thumbV;
    if (itemChanged) _release(oldWidget);
    if (itemChanged ||
        oldWidget.onThumbnailDemand != widget.onThumbnailDemand) {
      _demanded = false;
      _updateThumbnailDemand();
    }
  }

  @override
  void dispose() {
    _visibilityChanges?.removeListener(_updateThumbnailDemand);
    _release(widget);
    _unregister(widget);
    _focus.dispose();
    super.dispose();
  }

  void _register() {
    widget.tileReturn?.nodes[PhotosLibraryTileReturn.keyOf(widget.item)] =
        _focus;
  }

  void _unregister(_PhotosLibraryTile from) {
    final nodes = from.tileReturn?.nodes;
    final key = PhotosLibraryTileReturn.keyOf(from.item);
    if (identical(nodes?[key], _focus)) nodes!.remove(key);
  }

  void _updateThumbnailDemand() {
    if (!mounted || widget.onThumbnailDemand == null) return;
    if (_demanded && (!_waiting || widget.thumb != null)) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (!_intersectsViewport()) {
        _release(widget);
      } else if (!_demanded) {
        _demanded = _waiting = true;
        widget.onThumbnailDemand?.call(widget.item);
      }
    });
  }

  void _release(_PhotosLibraryTile from) {
    if (!_waiting) return;
    _demanded = _waiting = false;
    from.onThumbnailRelease?.call(from.item);
  }

  bool _intersectsViewport() {
    final tile = context.findRenderObject();
    if (tile is! RenderBox || !tile.hasSize) return false;
    final viewport = RenderAbstractViewport.maybeOf(tile);
    if (viewport == null) return false;
    final tileRect = MatrixUtils.transformRect(
      tile.getTransformTo(viewport),
      tile.paintBounds,
    );
    return tileRect.overlaps(viewport.paintBounds);
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final video = item.kind == 'video';
    final durationMs = item.durationMs;
    final mediaItem = StubeMediaItem(
      id: item.id,
      caption: widget.dayLabel,
      thumb: widget.thumb,
      thumbhash: item.thumbhash,
      video: video,
      hasMotion: item.hasMotion,
      favourite: item.favourite,
      duration: video && durationMs != null
          ? Duration(milliseconds: durationMs)
          : null,
    );
    final caption = mediaItem.label;
    final onOpen = video ? widget.onOpenVideo : widget.onOpen;
    final open = onOpen == null ? null : () => onOpen(item);
    final tile = KeyedSubtree(
      key: ValueKey(widget.semanticsEpoch),
      child: Material(
        type: MaterialType.transparency,
        child: Semantics(
          container: true,
          key: ValueKey('photos-library-item-${item.id}'),
          label: open == null
              ? caption
              : switch (widget.selected) {
                  null => video ? 'Open $caption' : 'Open photo, $caption',
                  false => 'Select photo, $caption',
                  true => 'Deselect photo, $caption',
                },
          selected: open == null ? null : widget.selected,
          image: item.kind == 'photo',
          button: open != null,
          onTap: open,
          child: InkWell(
            focusNode: _focus,
            onTap: open,
            canRequestFocus: open != null,
            excludeFromSemantics: true,
            child: ExcludeSemantics(
              child: StubeMediaTile(
                item: mediaItem,
                selected: widget.selected ?? false,
              ),
            ),
          ),
        ),
      ),
    );
    final retry = widget.retry;
    if (retry == null) return tile;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        tile,
        Center(
          child: Semantics(
            container: true,
            button: true,
            enabled: retry.onRetry != null,
            label: 'Retry thumbnail, $caption',
            excludeSemantics: true,
            onTap: retry.onRetry,
            child: LayoutBuilder(
              builder: (context, constraints) {
                if (constraints.maxWidth < tokens.targetMin * 4) {
                  return IconButton.filledTonal(
                    tooltip: 'Retry',
                    onPressed: retry.onRetry,
                    icon: const Icon(Icons.refresh),
                  );
                }
                return FilledButton.tonal(
                  style: FilledButton.styleFrom(
                    minimumSize: Size.square(tokens.targetMin),
                  ),
                  onPressed: retry.onRetry,
                  child: const Text('Retry'),
                );
              },
            ),
          ),
        ),
      ],
    );
  }
}

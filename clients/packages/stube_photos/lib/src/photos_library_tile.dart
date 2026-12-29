part of 'photos_library_timeline_grid.dart';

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
    required this.onAction,
    this.actionLabel = 'Select',
    this.actionWaiting = false,
    this.stacked = false,
  });

  /// Whether the month takes the whole width, above the count and the button.
  final bool stacked;

  final String actionLabel;
  final bool actionWaiting;
  final String monthLabel;
  final String count;
  final bool compact;
  final VoidCallback? onAction;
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
        style: _monthStyle(text, compact: compact),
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
    if (onAction == null && !actionWaiting) return labels;
    final button = TextButton(onPressed: onAction, child: Text(actionLabel));
    if (stacked) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          heading,
          Row(
            children: [
              Expanded(child: meta),
              button,
            ],
          ),
        ],
      );
    }
    return Row(
      children: [
        Expanded(child: labels),
        button,
      ],
    );
  }
}

/// The month heading: its own size, at the weight of a title.
TextStyle? _monthStyle(TextTheme text, {required bool compact}) => compact
    ? text.titleMedium
    : text.headlineSmall?.copyWith(fontWeight: text.titleLarge?.fontWeight);

String _countLabel(MaterialLocalizations localizations, int tiles) =>
    '${localizations.formatDecimal(tiles)} ${tiles == 1 ? 'item' : 'items'}';

class _PhotosLibraryDayGroup {
  _PhotosLibraryDayGroup(this.day);

  final DateTime day;
  final List<PhotosTimelineBucketItem> items = [];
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
    this.onLongPress,
    this.menu,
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

  /// Starts choosing with this tile; without it a long press does what a tap does.
  final ValueChanged<PhotosTimelineBucketItem>? onLongPress;

  /// What a right click and the keyboard open.
  final StubeMenu? menu;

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
    // While selecting, a tap chooses a video like any photo.
    final onOpen = video && widget.selected == null
        ? widget.onOpenVideo
        : widget.onOpen;
    final open = onOpen == null ? null : () => onOpen(item);
    final select = widget.selected != null || widget.onLongPress == null
        ? null
        : () => widget.onLongPress!(item);
    Widget tile = KeyedSubtree(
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
                  false => 'Select ${video ? 'video' : 'photo'}, $caption',
                  true => 'Deselect ${video ? 'video' : 'photo'}, $caption',
                },
          selected: open == null ? null : widget.selected,
          image: item.kind == 'photo',
          button: open != null,
          onTap: open,
          customSemanticsActions: select == null
              ? null
              : {const CustomSemanticsAction(label: 'Select'): select},
          child: InkWell(
            focusNode: _focus,
            onTap: open,
            onLongPress: select,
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
    if (widget.menu case final menu?) {
      tile = StubeItemMenu(
        label: menu.label,
        actions: menu.actions,
        child: tile,
      );
    }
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

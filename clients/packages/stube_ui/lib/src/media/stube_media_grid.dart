import 'dart:math' as math;

import 'package:flutter/rendering.dart' show RenderSliverGrid;
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_tokens/stube_tokens.dart';

import '../layout/stube_item_menu.dart';
import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';
import 'media_duration.dart';
import 'thumbhash.dart';

/// One picture in a timeline: its identity, what it shows, its thumbnail and the ThumbHash that
/// stands in until the thumbnail arrives (mobile-apps design D6).
@immutable
class StubeMediaItem {
  /// Creates an item.
  const StubeMediaItem({
    required this.id,
    this.caption,
    this.thumb,
    this.thumbhash,
    this.video = false,
    this.hasMotion = false,
    this.favourite = false,
    this.isNew = false,
    this.duration,
    this.failed = false,
  });

  /// The object's global id.
  final String id;

  /// What a screen reader says, such as the capture date; a video says "video" as well.
  final String? caption;

  /// The thumbnail; without it the tile shows the ThumbHash's average colour.
  final ImageProvider? thumb;

  /// The ThumbHash of the thumbnail, base64 as the API sends it.
  final String? thumbhash;

  /// Whether the item is a video.
  final bool video;

  /// Whether this still photo has a paired motion clip.
  final bool hasMotion;

  /// Whether the person marked the item as a favourite; the tile then shows a heart.
  final bool favourite;

  /// Whether the person has not seen the item yet; the tile then says "New".
  final bool isNew;

  /// A video's length. The tile shows it, and a screen reader says it, only for a video and only
  /// when it is positive; see [formatMediaDuration].
  final Duration? duration;

  /// Whether the thumbnail could not be loaded; the tile then says so, in a warning and in words.
  final bool failed;

  /// What a screen reader announces for the item, once: the caption, "couldn't load" for a failed
  /// thumbnail, "video", the spoken length of a video that has one, and "favourite".
  String get label => <String>[
    ?caption,
    if (failed) "couldn't load",
    if (video) 'video' else if (hasMotion) 'motion photo',
    if (video) ?speakMediaDuration(duration),
    if (favourite) 'favourite',
    if (isNew) 'new',
  ].join(', ');
}

/// A titled run of items, such as one month of a timeline.
@immutable
class StubeMediaSection {
  /// Creates a section.
  const StubeMediaSection({required this.title, required this.items});

  /// The section's sticky header.
  final String title;

  /// The items under it.
  final List<StubeMediaItem> items;
}

/// Scrolls a [StubeMediaGrid] to one of its items, also one whose tile is not built yet.
class StubeMediaGridScroller {
  final _keys = <int, GlobalKey>{};
  List<StubeMediaSection> _sections = const [];
  double _covered = 0;

  GlobalKey _keyOf(int section) => _keys.putIfAbsent(section, GlobalKey.new);

  /// Moves the grid just far enough to show the whole tile of the item [id]; an item in full view
  /// moves nothing. Call it after the grid was laid out. Returns false for an item it does not
  /// hold. A pinned section title can cover the top of the tile.
  bool reveal(String id) {
    for (final (index, section) in _sections.indexed) {
      final place = section.items.indexWhere((item) => item.id == id);
      if (place < 0) continue;
      final context = _keys[index]?.currentContext;
      final grid = context?.findRenderObject();
      if (context == null || grid is! RenderSliverGrid) return false;
      final tile = grid.gridDelegate
          .getLayout(grid.constraints)
          .getGeometryForChildIndex(place);
      final top = grid.constraints.precedingScrollExtent + tile.scrollOffset;
      final position = Scrollable.of(context).position;
      final target = math.min(
        top - _covered,
        math.max(
          position.pixels,
          top + tile.mainAxisExtent - position.viewportDimension,
        ),
      );
      if (target != position.pixels) position.jumpTo(target);
      return true;
    }
    return false;
  }
}

/// A timeline of pictures: sticky month headers, a grid that pinches between 3, 5 and 7 columns,
/// selection mode and a video badge (mobile-apps design D6).
class StubeMediaGrid extends StatelessWidget {
  /// Creates the grid.
  const StubeMediaGrid({
    required this.sections,
    this.columns = 3,
    this.selected = const <String>{},
    this.selectionMode = false,
    this.onTap,
    this.onOpen,
    this.onLongPress,
    this.longPressLabel,
    this.menuOf,
    this.canOpen,
    this.onItemShown,
    this.onRetry,
    this.focusableTiles = false,
    this.scroller,
    this.margin,
    this.header,
    this.footer,
    this.bar,
    this.barExtent = 0,
    super.key,
  });

  /// The sections, in order.
  final List<StubeMediaSection> sections;

  /// The starting column count: 3, 5 or 7.
  final int columns;

  /// The selected ids; only read in selection mode.
  final Set<String> selected;

  /// Whether a tap selects instead of opening.
  final bool selectionMode;

  /// Reports a tap on an item.
  final ValueChanged<StubeMediaItem>? onTap;

  /// Reports a double tap or a tap outside selection mode.
  final ValueChanged<StubeMediaItem>? onOpen;

  /// Reports a long press outside selection mode, such as to start choosing with that item.
  /// Without it, and in selection mode, a long press does what a tap does.
  final ValueChanged<StubeMediaItem>? onLongPress;

  /// Names [onLongPress] as an action for screen readers.
  final String? longPressLabel;

  /// The menu of an item, which a right click and the keyboard open.
  final StubeMenu Function(StubeMediaItem item)? menuOf;

  /// Whether this item can be opened outside selection mode; defaults to all items.
  final bool Function(StubeMediaItem item)? canOpen;

  /// Reports an item once after each build of its tile, so a caller can load a thumbnail only for
  /// the tiles the grid actually builds. It repeats for a rebuilt tile: the caller deduplicates.
  final ValueChanged<StubeMediaItem>? onItemShown;

  /// Reports a tap on the Retry action of a failed item that cannot be opened ([canOpen] is
  /// false). That item keeps its non-button tile and gains this one separate action; an item that
  /// can open retries through [onOpen], and a healthy item has no action.
  final ValueChanged<StubeMediaItem>? onRetry;

  /// Whether each tile takes keyboard and switch focus, in reading order, with a visible focus
  /// ring. Off by default, so no other caller changes. A focused tile keeps the one semantics node
  /// it has and is a button only where it already was one; Enter and Space do what a tap does.
  final bool focusableTiles;

  /// Lets the caller scroll to an item, such as the one last looked at.
  final StubeMediaGridScroller? scroller;

  /// The space at both sides of the pictures; the gap between two of them when left out.
  final double? margin;

  /// What scrolls with the pictures, above them.
  final Widget? header;

  /// What scrolls with the pictures, below them.
  final Widget? footer;

  /// A sliver above everything, such as a cover that shrinks into a pinned bar.
  final Widget? bar;

  /// How much of [bar] stays on screen over the pictures.
  final double barExtent;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final gap = (tokens?.space1 ?? 0) / 2;
    scroller
      ?.._sections = sections
      .._covered = barExtent;
    return StubeMediaGridDensity(
      initialColumns: columns,
      builder: (columns) => CustomScrollView(
        slivers: <Widget>[
          ?bar,
          if (header case final header?) SliverToBoxAdapter(child: header),
          for (final (index, section) in sections.indexed) ...<Widget>[
            if (section.title.isNotEmpty)
              SliverPersistentHeader(
                pinned: true,
                delegate: _SectionHeader(title: section.title),
              ),
            SliverPadding(
              padding: EdgeInsets.symmetric(horizontal: margin ?? 0),
              sliver: SliverGrid(
                key: scroller?._keyOf(index),
                gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: columns,
                  mainAxisSpacing: gap,
                  crossAxisSpacing: gap,
                ),
                delegate: SliverChildBuilderDelegate(
                  childCount: section.items.length,
                  (context, index) {
                    final item = section.items[index];
                    final canOpen = this.canOpen?.call(item) ?? true;
                    if (onItemShown case final shown?) {
                      WidgetsBinding.instance.addPostFrameCallback(
                        (_) => shown(item),
                      );
                    }
                    return StubeMediaTile(
                      key: focusableTiles ? ValueKey(item.id) : null,
                      focusable: focusableTiles,
                      item: item,
                      selected: selected.contains(item.id),
                      selectionMode: selectionMode,
                      canOpen: canOpen,
                      onTap: () {
                        if (selectionMode) onTap?.call(item);
                      },
                      onOpen: onOpen == null || !canOpen
                          ? null
                          : () => onOpen!(item),
                      longPressLabel: longPressLabel,
                      menu: menuOf?.call(item),
                      onLongPress: onLongPress == null || selectionMode
                          ? null
                          : () => onLongPress!(item),
                      onRetry: onRetry == null || canOpen || !item.failed
                          ? null
                          : () => onRetry!(item),
                    );
                  },
                ),
              ),
            ),
          ],
          if (footer case final footer?) SliverToBoxAdapter(child: footer),
        ],
      ),
    );
  }
}

/// Shares pinch steps between a media grid and custom day-grouped slivers.
class StubeMediaGridDensity extends StatefulWidget {
  /// Starts at the given density until a pinch or a new starting count.
  const StubeMediaGridDensity({
    required this.initialColumns,
    required this.builder,
    super.key,
  });

  /// The column count that keeps pictures a comfortable size in a pane [width] wide.
  // The compact grid's 360 dp budget holds three columns.
  static int columnsFor(double width) => switch (width / 120) {
    < 3 => 2,
    < 5 => 3,
    < 7 => 5,
    _ => 7,
  };

  /// Three, five or seven columns, or two on a narrow pane.
  final int initialColumns;

  /// Builds the scrollable grid at the current column count.
  final Widget Function(int columns) builder;

  @override
  State<StubeMediaGridDensity> createState() => _StubeMediaGridDensityState();
}

class _StubeMediaGridDensityState extends State<StubeMediaGridDensity> {
  List<int> get steps =>
      widget.initialColumns == 2 ? const [2, 3, 5, 7] : const [3, 5, 7];
  int get _initial =>
      steps.indexOf(widget.initialColumns).clamp(0, steps.length - 1);
  late int _step = _initial;

  @override
  void didUpdateWidget(StubeMediaGridDensity oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.initialColumns != oldWidget.initialColumns) _step = _initial;
  }

  bool _stepped = false;

  int get columns => steps[_step];

  bool get _canAdd => _step < steps.length - 1;
  bool get _canRemove => _step > 0;

  void _moreColumns() {
    if (_canAdd) setState(() => _step++);
  }

  void _fewerColumns() {
    if (_canRemove) setState(() => _step--);
  }

  void _pinch(ScaleUpdateDetails details) {
    if (_stepped) return;
    if (details.scale > 1.2 && _canRemove) {
      _stepped = true;
      _fewerColumns();
    } else if (details.scale < 0.8 && _canAdd) {
      _stepped = true;
      _moreColumns();
    }
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.minus): _moreColumns,
      const SingleActivator(LogicalKeyboardKey.numpadSubtract): _moreColumns,
      const SingleActivator(LogicalKeyboardKey.equal, shift: true):
          _fewerColumns,
      const SingleActivator(LogicalKeyboardKey.add): _fewerColumns,
      const SingleActivator(LogicalKeyboardKey.numpadAdd): _fewerColumns,
    },
    child: Semantics(
      container: true,
      explicitChildNodes: true,
      label: StubeTexts.ofScreen(context).photosPerRow,
      value: '$columns',
      onIncrease: _canAdd ? _moreColumns : null,
      increasedValue: _canAdd ? '${steps[_step + 1]}' : null,
      onDecrease: _canRemove ? _fewerColumns : null,
      decreasedValue: _canRemove ? '${steps[_step - 1]}' : null,
      child: GestureDetector(
        onScaleStart: (_) => _stepped = false,
        onScaleUpdate: _pinch,
        child: widget.builder(columns),
      ),
    ),
  );
}

/// One picture: its thumbnail, the ThumbHash colour until it loads, the selection state and the
/// video badge, as a single semantics node.
class StubeMediaTile extends StatelessWidget {
  /// Creates the tile.
  const StubeMediaTile({
    required this.item,
    this.selected = false,
    this.selectionMode = false,
    this.canOpen = true,
    this.onTap,
    this.onOpen,
    this.onRetry,
    this.onLongPress,
    this.longPressLabel,
    this.menu,
    this.focusable = false,
    this.dateChip,
    super.key,
  });

  /// The date on a chip at the top left, such as the first picture of a day. A selection's
  /// check mark takes its place. Only drawn: the caller says the date to screen readers.
  final String? dateChip;

  /// The picture.
  final StubeMediaItem item;

  /// Whether the person selected it.
  final bool selected;

  /// Whether tapping selects.
  final bool selectionMode;

  /// Whether this item supports opening outside selection mode.
  final bool canOpen;

  /// Receives a tap in selection mode.
  final VoidCallback? onTap;

  /// Receives a tap on the separate Retry action of a failed picture that cannot open; without
  /// it the failed mark is only a picture.
  final VoidCallback? onRetry;

  /// Receives a tap that opens the picture.
  final VoidCallback? onOpen;

  /// Receives a long press; without it a long press does what a tap does.
  final VoidCallback? onLongPress;

  /// Names [onLongPress] as an action for screen readers.
  final String? longPressLabel;

  /// What a right click and the keyboard open.
  final StubeMenu? menu;

  /// Whether the tile takes keyboard and switch focus; see [StubeMediaGrid.focusableTiles].
  final bool focusable;

  /// The key of the heart badge of a favourite.
  static const favouriteBadgeKey = ValueKey<String>(
    'stube-media-favourite-badge',
  );

  /// The key of the play and duration badge of a video that has a length.
  static const durationBadgeKey = ValueKey<String>(
    'stube-media-duration-badge',
  );

  /// The largest text scale the duration follows. The tile is square and fixed, so the length
  /// grows with the person's setting up to here and no further; the badge also shrinks to fit.
  static const badgeTextScaleMax = 1.5;

  /// What a screen reader announces; see [StubeMediaItem.label].
  String get label => item.label;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final says = StubeTexts.ofScreen(context);
    final duration = item.video ? formatMediaDuration(item.duration) : null;
    final average = item.thumbhash == null
        ? null
        : averageOfThumbhash(item.thumbhash!);
    final placeholder = ColoredBox(
      color: average ?? scheme.surfaceContainerHighest,
      child: const SizedBox.expand(),
    );
    final thumb = item.thumb;
    final image = thumb == null
        ? placeholder
        : Image(
            image: thumb,
            fit: BoxFit.cover,
            frameBuilder: (context, child, frame, synchronous) =>
                synchronous || frame != null ? child : placeholder,
            errorBuilder: (context, error, stack) => placeholder,
          );
    // What Enter and Space do: what a tap does, or the failed picture's own retry.
    final activate = selectionMode
        ? onTap
        : (canOpen ? onOpen : null) ?? (item.failed ? onRetry : null);
    Widget picture(bool ring) => GestureDetector(
      onTap: selectionMode ? onTap : onOpen,
      onLongPress: onLongPress,
      child: Container(
        constraints: BoxConstraints(
          minWidth: tokens?.targetMin ?? 0,
          minHeight: tokens?.targetMin ?? 0,
        ),
        clipBehavior: Clip.antiAlias,
        decoration: BoxDecoration(color: scheme.surfaceContainerHighest),
        foregroundDecoration: ring
            ? BoxDecoration(
                border: Border.all(
                  color: Theme.of(context).focusColor,
                  width: (tokens?.space1 ?? 0) / 2,
                ),
              )
            : null,
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            image,
            if (item.failed && onRetry == null)
              Center(
                child: ExcludeSemantics(
                  child: StubeIcon(
                    'warning',
                    size: tokens?.iconMd,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            if (item.failed && onRetry != null)
              Center(
                child: Semantics(
                  container: true,
                  button: true,
                  label: says.retryThumbnail(says.mediaLabel(item)),
                  onTap: onRetry,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: onRetry,
                    child: SizedBox(
                      width: tokens?.touchTarget,
                      height: tokens?.touchTarget,
                      child: Center(
                        child: ExcludeSemantics(
                          child: StubeIcon(
                            'warning',
                            size: tokens?.iconMd,
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            if (item.favourite)
              Align(
                alignment: Alignment.topRight,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0),
                  child: const ExcludeSemantics(
                    key: favouriteBadgeKey,
                    child: _OnPictureIcon(name: 'favourite'),
                  ),
                ),
              ),
            // The check mark of a selection takes the same corner.
            if (item.isNew && !selected)
              Align(
                alignment: Alignment.topLeft,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0),
                  child: const ExcludeSemantics(child: _NewPill()),
                ),
              ),
            if (dateChip case final date? when !selected && !item.isNew)
              Align(
                alignment: Alignment.topLeft,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0).copyWith(
                    // Clear of the heart in the other corner.
                    right: item.favourite
                        ? (tokens?.iconSm ?? 0) + (tokens?.space2 ?? 0)
                        : null,
                  ),
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.topLeft,
                    child: ExcludeSemantics(child: _DatePill(date: date)),
                  ),
                ),
              ),
            if (item.hasMotion && !item.video)
              Align(
                alignment: Alignment.bottomLeft,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0),
                  child: const ExcludeSemantics(child: _OnPictureMotion()),
                ),
              ),
            if (item.video)
              Align(
                alignment: Alignment.bottomRight,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0),
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: Alignment.bottomRight,
                    child: ExcludeSemantics(
                      child: _VideoPill(
                        key: duration == null ? null : durationBadgeKey,
                        duration: duration,
                      ),
                    ),
                  ),
                ),
              ),
            if (selected)
              Align(
                alignment: Alignment.topLeft,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space1 ?? 0),
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: scheme.primary,
                      shape: BoxShape.circle,
                    ),
                    child: Padding(
                      padding: EdgeInsets.all(tokens?.space1 ?? 0),
                      child: StubeIcon(
                        'check',
                        size: tokens?.iconSm,
                        color: scheme.onPrimary,
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
    final tile = Semantics(
      label: says.mediaLabel(item),
      selected: selected,
      button: selectionMode || canOpen,
      customSemanticsActions: onLongPress == null || longPressLabel == null
          ? null
          : {CustomSemanticsAction(label: longPressLabel!): onLongPress!},
      child: focusable
          ? _TileFocus(onActivate: activate, builder: picture)
          : picture(false),
    );
    final menu = this.menu;
    return menu == null
        ? tile
        : StubeItemMenu(label: menu.label, actions: menu.actions, child: tile);
  }
}

/// Gives a tile keyboard and switch focus without a second semantics node: the focus flags join
/// the tile's own node, and the ring is drawn on the tile itself, only for non-pointer focus.
class _TileFocus extends StatefulWidget {
  const _TileFocus({required this.onActivate, required this.builder});

  final VoidCallback? onActivate;
  final Widget Function(bool ring) builder;

  @override
  State<_TileFocus> createState() => _TileFocusState();
}

class _TileFocusState extends State<_TileFocus> {
  bool _ring = false;

  @override
  Widget build(BuildContext context) {
    final activate = widget.onActivate;
    return FocusableActionDetector(
      onShowFocusHighlight: (value) => setState(() => _ring = value),
      actions: <Type, Action<Intent>>{
        if (activate != null)
          ActivateIntent: CallbackAction<ActivateIntent>(
            onInvoke: (_) {
              activate();
              return null;
            },
          ),
      },
      child: widget.builder(_ring),
    );
  }
}

/// The white of a mark and the dark under it, the same in Day and Evening: a mark sits on
/// the picture, not on the page.
({Color on, Color under}) _markColours(BuildContext context) {
  final colors = Theme.of(context).extension<StubeTokens>()?.colors;
  return (
    on: Color((colors ?? StubeColors.light).onMedia),
    under: Color((colors ?? StubeColors.light).media),
  );
}

/// A dark ring round a glyph or digits, made of copies of them, and one small soft shadow.
List<Shadow> _ring(Color colour) => <Shadow>[
  Shadow(color: colour, offset: const Offset(0, 1), blurRadius: 3),
  for (var i = 0; i < 16; i++)
    Shadow(
      color: colour,
      offset: Offset.fromDirection(i * math.pi / 8, StubeIcon.outlineWidth),
    ),
];

/// The word on a tile the person has not seen, on the accent colour.
class _NewPill extends StatelessWidget {
  const _NewPill();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>();
    return FittedBox(
      fit: BoxFit.scaleDown,
      alignment: Alignment.topLeft,
      child: MediaQuery.withClampedTextScaling(
        maxScaleFactor: StubeMediaTile.badgeTextScaleMax,
        child: DecoratedBox(
          decoration: ShapeDecoration(
            color: theme.colorScheme.primary,
            shape: const StadiumBorder(),
          ),
          child: Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens?.space2 ?? 0),
            child: Text(
              StubeTexts.ofScreen(context).newMark,
              style: theme.textTheme.labelSmall?.copyWith(
                color: theme.colorScheme.onPrimary,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The play glyph and a video's length on one small dark pill, which carries their contrast.
class _VideoPill extends StatelessWidget {
  const _VideoPill({required this.duration, super.key});

  /// The length in words, or null when it is not known.
  final String? duration;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final on = _markColours(context).on;
    return _DarkPill(
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          StubeIcon('play', size: tokens?.iconSm, color: on, filled: true),
          if (duration case final length?) ...<Widget>[
            SizedBox(width: tokens?.space1 ?? 0),
            MediaQuery.withClampedTextScaling(
              maxScaleFactor: StubeMediaTile.badgeTextScaleMax,
              child: Text(
                length,
                maxLines: 1,
                softWrap: false,
                style: Theme.of(context).textTheme.bodySmall
                    ?.copyWith(color: on),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class _DatePill extends StatelessWidget {
  const _DatePill({required this.date});

  final String date;

  @override
  Widget build(BuildContext context) => _DarkPill(
    child: MediaQuery.withClampedTextScaling(
      maxScaleFactor: StubeMediaTile.badgeTextScaleMax,
      child: Text(
        date,
        maxLines: 1,
        softWrap: false,
        style: Theme.of(context).textTheme.labelSmall
            ?.copyWith(color: _markColours(context).on),
      ),
    ),
  );
}

/// The see-through dark ground of words drawn on a picture.
class _DarkPill extends StatelessWidget {
  const _DarkPill({required this.child});

  final Widget child;

  /// Dark enough for white text at 4.5:1 over a white picture.
  static const _depth = 0.65;

  @override
  Widget build(BuildContext context) {
    final space = Theme.of(context).extension<StubeTokens>()?.space1 ?? 0;
    // Six and two logical pixels on the 4 px grid.
    final down = space / 2;
    final across = space + down;
    return DecoratedBox(
      decoration: ShapeDecoration(
        color: _markColours(context).under.withValues(alpha: _depth),
        shape: const StadiumBorder(),
      ),
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: across, vertical: down),
        child: child,
      ),
    );
  }
}

class _OnPictureIcon extends StatelessWidget {
  const _OnPictureIcon({required this.name});

  final String name;

  @override
  Widget build(BuildContext context) => StubeIcon(
    name,
    size: Theme.of(context).extension<StubeTokens>()?.iconSm,
    color: _markColours(context).on,
    outline: _markColours(context).under,
    filled: true,
  );
}

class _OnPictureMotion extends StatelessWidget {
  const _OnPictureMotion();

  @override
  Widget build(BuildContext context) => Icon(
    Icons.motion_photos_on,
    size: Theme.of(context).extension<StubeTokens>()?.iconSm,
    color: _markColours(context).on,
    shadows: _ring(_markColours(context).under),
  );
}

class _SectionHeader extends SliverPersistentHeaderDelegate {
  _SectionHeader({required this.title});

  final String title;

  @override
  double get minExtent => 40;

  @override
  double get maxExtent => 40;

  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return Container(
      key: ValueKey<String>(title),
      alignment: Alignment.centerLeft,
      padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
      color: scheme.surface,
      child: Text(title, style: style.labelLarge),
    );
  }

  @override
  bool shouldRebuild(_SectionHeader oldDelegate) => oldDelegate.title != title;
}

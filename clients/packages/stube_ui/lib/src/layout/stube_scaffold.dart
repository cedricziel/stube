import 'package:flutter/foundation.dart' show ValueListenable, listEquals;
import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';
import 'stube_count_badge.dart';
import 'stube_page_bar.dart';
import 'stube_selection.dart';
import 'stube_sheet_route.dart';

/// One place the app goes: its label, its icon from the shared set and the page it shows.
@immutable
class StubeDestination {
  /// Creates a destination.
  const StubeDestination({
    required this.label,
    required this.icon,
    required this.page,
    this.id,
    this.title,
    this.titled = true,
    this.subtitle,
    this.largeTitle = false,
    this.keepAlive = false,
    this.newCount,
    this.onBack,
  });

  /// What stays the same about the destination when its [label] changes with the language, so that
  /// a page with [keepAlive] is kept then too. The label by default.
  final String? id;

  /// What the destination is called, in the bar, the rail and the "More" list.
  final String label;

  /// A page title for the top bar while this destination is on screen; none by default.
  ///
  /// The bar's own height does not change. Leave it unset where the label already names the page:
  /// beside the rail the bar then shows the [label], unless the page is not [titled].
  final String? title;

  /// Whether the bar beside the rail names this destination by its [label] when it has no
  /// [title]. Turn it off while the page draws that name itself, so that it is not there twice.
  final bool titled;

  /// What of the page is on screen now, such as a month, shown under [title] while it has a
  /// value. It changes as the person scrolls, so it is not announced; the page does that.
  final ValueListenable<String?>? subtitle;

  /// Whether [title] is drawn large, for a destination whose page is the app's front page.
  final bool largeTitle;

  /// The icon name from the shared set.
  final String icon;

  /// The page the destination shows.
  final Widget page;

  /// Whether [page] stays in the tree, hidden and out of reach of touch, focus and screen readers,
  /// while another destination is open, so a page that is costly to rebuild (a web view) keeps
  /// its state. Off by default: a page that is not shown is dropped.
  final bool keepAlive;

  /// How many things in the destination are new, on its icon while above zero; a screen reader
  /// hears "2 new" with the label. A destination behind "More" shows it in that list, and
  /// "More" shows the sum.
  final ValueListenable<int>? newCount;

  /// Returns to the view before the one on screen inside this destination. While it is set the top
  /// bar shows a Back arrow, as a platform without a system Back needs.
  final VoidCallback? onBack;
}

/// The app's frame: a bottom bar on a phone and a rail on a wide screen (mobile-apps design D6,
/// D18).
///
/// The rail takes the whole height of the window, so it stays in place whatever the page shows.
/// The top bar, the page and [aboveNavigation] share the rest. Beside the rail a top bar that
/// would hold nothing is left out.
///
/// Up to four destinations fit the bottom bar; a fifth or later moves behind "More", which the
/// bar shows as its fourth item and which opens the rest.
///
/// Crossing the breakpoint, as an iPad window does in Split View, only swaps the bar for the
/// rail. The page keeps its state, so its route, back stack and focus stay put, and a focused
/// destination stays focused: More gives way to the current destination in the rail, and the
/// other way round.
class StubeScaffold extends StatefulWidget {
  /// Creates the frame; [onSelected] reports the destination the person chose.
  const StubeScaffold({
    required this.destinations,
    required this.onSelected,
    this.current = 0,
    this.actions = const <Widget>[],
    this.aboveNavigation,
    this.showBar = true,
    super.key,
  });

  /// The places the app can go, in bar order.
  final List<StubeDestination> destinations;

  /// Reports the chosen destination's index.
  final ValueChanged<int> onSelected;

  /// The destination on screen.
  final int current;

  /// Actions for the top bar, such as the account menu.
  final List<Widget> actions;

  /// What sits across the bottom of every destination, directly above the bar on a phone and at
  /// the foot of the window beside the rail on a wide screen, such as a [StubeProgressTray]. It
  /// stays across destinations, scrolls within a third of the body and takes no space when empty.
  final Widget? aboveNavigation;

  /// Whether the top bar is shown. A page that draws its own [StubePageBar] turns it off; the
  /// page then reaches the top of the window and keeps clear of the status bar itself.
  final bool showBar;

  /// How many destinations the bottom bar shows before "More".
  static const barSlots = 4;

  /// The windows above this width get the rail.
  static const railBreakpoint = 600.0;

  /// Whether the window of [context] is wide enough for the rail.
  static bool isWide(BuildContext context) =>
      MediaQuery.sizeOf(context).width >=
      (Theme.of(context).extension<StubeTokens>()?.breakpointCompact ??
          railBreakpoint);

  @override
  State<StubeScaffold> createState() => _StubeScaffoldState();
}

/// The slot of the "More" item, which no destination index can be.
const _moreSlot = -1;

class _StubeScaffoldState extends State<StubeScaffold> {
  final _navigation = GlobalKey();
  final _navigationFocus = FocusNode(
    debugLabel: 'StubeScaffold navigation',
    canRequestFocus: false,
    skipTraversal: true,
  );
  bool? _wide;
  ModalRoute<int>? _picker;

  @override
  void didUpdateWidget(StubeScaffold oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_picker == null) return;
    List<(String, String, Key?)> entries(StubeScaffold frame) => [
      for (final item in frame.destinations)
        (item.label, item.icon, item.page.key),
    ];
    if (!listEquals(entries(oldWidget), entries(widget))) _closePicker();
  }

  // A refresh can remove or reorder destinations while the sheet is above the frame.
  void _closePicker() {
    final route = _picker;
    if (route == null) return;
    _picker = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (route.isActive) route.navigator?.removeRoute(route);
    });
  }

  /// The slot of the bar or rail item that last had focus, kept while focus is lost.
  int? _focusedSlot;

  /// The destinations whose page is scrolled away from its top.
  final _scrolled = <int>{};

  /// How many selections are up on the page; while any is, it has the bars.
  var _selecting = 0;

  void _selectionChanged(int by) {
    if (mounted) setState(() => _selecting += by);
  }

  bool get _more => widget.destinations.length > StubeScaffold.barSlots;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_trackFocus);
  }

  @override
  void dispose() {
    _closePicker();
    FocusManager.instance.removeListener(_trackFocus);
    _navigationFocus.dispose();
    super.dispose();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final wide = StubeScaffold.isWide(context);
    if (_wide != null && wide != _wide && _focusedSlot != null) {
      _focusSlotAfterBuild(_focusedSlot!, onlyIfLost: true);
    }
    _wide = wide;
  }

  /// Notes which item has focus. A focus that falls back to a scope, as it does when a resize
  /// removes the item, keeps the last slot; focus on anything else forgets it.
  void _trackFocus() {
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || focus is FocusScopeNode) return;
    if (!_navigationFocus.hasFocus) {
      _focusedSlot = null;
      return;
    }
    int? found;
    void visit(Element element) {
      final widget = element.widget;
      if (widget is _Slot && widget.owner == this) {
        found = widget.slot;
        return;
      }
      element.visitChildElements(visit);
    }

    (focus.context as Element?)?.visitChildElements(visit);
    _focusedSlot = found;
  }

  /// The slot the current layout shows for [slot]: More is a rail destination only through the
  /// current destination, and a destination behind More is reached through More.
  int _slotFor(int slot, {required bool wide}) {
    if (wide) {
      return slot == _moreSlot
          ? widget.current.clamp(0, widget.destinations.length - 1)
          : slot;
    }
    return _more && slot >= StubeScaffold.barSlots - 1 ? _moreSlot : slot;
  }

  /// Focuses the item for [slot] in the layout that is up once this frame is built.
  ///
  /// With [onlyIfLost], an item that was not focused when the layout changed is left alone, and
  /// so is focus that went anywhere else meanwhile, such as a sheet over the page.
  void _focusSlotAfterBuild(int slot, {bool onlyIfLost = false}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (onlyIfLost) {
        final focus = FocusManager.instance.primaryFocus;
        final lost = focus == null || focus is FocusScopeNode;
        if (!lost || ModalRoute.of(context)?.isCurrent == false) return;
      }
      final target = _slotFor(slot, wide: StubeScaffold.isWide(context));
      void visit(Element element) {
        final widget = element.widget;
        if (widget is _Slot && widget.owner == this && widget.slot == target) {
          Focus.maybeOf(element)?.requestFocus();
          return;
        }
        element.visitChildElements(visit);
      }

      (_navigation.currentContext as Element?)?.visitChildElements(visit);
    });
  }

  /// Notes whether the page on screen is at its top. A page behind another, or one under its own
  /// bar, says nothing about this bar. A page that opens again reports where it starts.
  bool _trackScroll(Notification notification) {
    final update = switch (notification) {
      ScrollUpdateNotification() => notification,
      ScrollMetricsNotification() => notification.asScrollUpdate(),
      _ => null,
    };
    if (update == null ||
        !mounted ||
        !widget.showBar ||
        update.depth != 0 ||
        update.metrics.axisDirection != AxisDirection.down) {
      return false;
    }
    final page = update.context;
    if (page == null || !TickerMode.valuesOf(page).enabled) return false;
    final scrolled = update.metrics.extentBefore > 0;
    if (scrolled != _scrolled.contains(widget.current)) {
      setState(
        () => scrolled
            ? _scrolled.add(widget.current)
            : _scrolled.remove(widget.current),
      );
    }
    return false;
  }

  /// The selected page alone, or, when a destination asks to [StubeDestination.keepAlive], the
  /// selected page above the kept pages, each in its own keyed slot so none loses its state.
  Widget _pages(
    List<StubeDestination> destinations,
    StubeDestination? selected,
    int selectedIndex,
  ) {
    if (!destinations.any((d) => d.keepAlive)) {
      return selected?.page ?? const SizedBox.shrink();
    }
    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        for (final (index, destination) in destinations.indexed)
          if (index == selectedIndex || destination.keepAlive)
            KeyedSubtree(
              key: ValueKey<String>(
                'page:${destination.id ?? destination.label}',
              ),
              child: Offstage(
                offstage: index != selectedIndex,
                child: TickerMode(
                  enabled: index == selectedIndex,
                  child: ExcludeFocus(
                    excluding: index != selectedIndex,
                    child: destination.page,
                  ),
                ),
              ),
            ),
      ],
    );
  }

  /// The destination's icon, with its count of new things.
  Widget _icon(StubeDestination destination, StubeTexts says) =>
      _counted(destination.icon, [?destination.newCount], says);

  /// The icon [name], badged with the sum of [counts] while above zero.
  Widget _counted(
    String name,
    List<ValueListenable<int>> counts,
    StubeTexts says,
  ) {
    final icon = StubeIcon(name);
    if (counts.isEmpty) return icon;
    return ListenableBuilder(
      listenable: Listenable.merge(counts),
      builder: (context, _) {
        final count = counts.fold(0, (sum, each) => sum + each.value);
        if (count < 1) return icon;
        return Semantics(
          label: count > StubeCountBadge.max
              ? says.moreThanNew(StubeCountBadge.max)
              : says.countNew(count),
          excludeSemantics: true,
          child: StubeCountBadge(count: count, child: icon),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final says = StubeTexts.ofScreen(context);
    final wide = StubeScaffold.isWide(context);
    final destinations = widget.destinations;
    final shown = _more
        ? destinations.take(StubeScaffold.barSlots - 1).toList()
        : destinations;
    final selected = destinations.isEmpty
        ? null
        : destinations[widget.current.clamp(0, destinations.length - 1)];
    final selectedIndex = destinations.isEmpty
        ? 0
        : widget.current.clamp(0, destinations.length - 1);
    final page = NotificationListener<Notification>(
      onNotification: _trackScroll,
      child: _pages(destinations, selected, selectedIndex),
    );
    final title =
        selected?.title ??
        (wide && (selected?.titled ?? false) ? selected?.label : null);
    final large = selected?.largeTitle ?? false;
    final back = selected?.onBack;
    final bar = AppBar(
      leading: back == null ? null : BackButton(onPressed: back),
      titleTextStyle: large ? Theme.of(context).textTheme.displaySmall : null,
      toolbarHeight: large ? kToolbarHeight + (tokens?.space3 ?? 0) : null,
      title: title == null
          ? null
          : switch (selected?.subtitle) {
              null => StubeBarTitle(title: title, whole: large),
              final subtitle => ValueListenableBuilder(
                valueListenable: subtitle,
                builder: (context, value, _) =>
                    StubeBarTitle(title: title, subtitle: value, whole: large),
              ),
            },
      titleSpacing: title == null ? null : tokens?.space5,
      actions: widget.actions,
    );

    // One tree for both layouts: only the rail, the bars and the tray come and go around the
    // keyed page, so it is never remounted when the window changes width.
    final selecting = _selecting > 0;
    final hasBar = widget.showBar && !selecting;
    final bareBar =
        wide && title == null && back == null && widget.actions.isEmpty;
    final ltr = Directionality.of(context) == TextDirection.ltr;
    return Scaffold(
      body: LayoutBuilder(
        builder: (context, bounds) => Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            if (wide) ...<Widget>[
              _rail(destinations, says),
              const VerticalDivider(width: 1),
            ],
            Expanded(
              key: const ValueKey('content'),
              // The rail keeps clear of the notch on its side.
              child: MediaQuery.removePadding(
                context: context,
                removeLeft: wide && ltr,
                removeRight: wide && !ltr,
                // Keyboard and screen readers leave the rail for good, then go from the bar down.
                child: Semantics(
                  container: true,
                  explicitChildNodes: true,
                  child: FocusTraversalGroup(
                    child: _content(
                      hasBar && !bareBar ? bar : null,
                      page,
                      clearTop: hasBar,
                      trayHeight: bounds.maxHeight / 3,
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
      bottomNavigationBar: wide || selecting
          ? null
          : Focus(
              key: _navigation,
              focusNode: _navigationFocus,
              child: _FittedLabels(
                labels: <String>[
                  for (final destination in shown) destination.label,
                  if (_more) says.more,
                ],
                child: NavigationBar(
                  selectedIndex: _more
                      ? (widget.current < StubeScaffold.barSlots - 1
                            ? widget.current
                            : StubeScaffold.barSlots - 1)
                      : widget.current,
                  onDestinationSelected: (index) {
                    if (_more && index == StubeScaffold.barSlots - 1) {
                      _showMore();
                      return;
                    }
                    widget.onSelected(index);
                  },
                  destinations: <Widget>[
                    for (final (index, destination) in shown.indexed)
                      NavigationDestination(
                        icon: _Slot(this, index, _icon(destination, says)),
                        label: destination.label,
                      ),
                    if (_more)
                      NavigationDestination(
                        icon: _Slot(
                          this,
                          _moreSlot,
                          _counted('menu', [
                            for (final hidden in destinations.skip(
                              shown.length,
                            ))
                              ?hidden.newCount,
                          ], says),
                        ),
                        label: says.more,
                      ),
                  ],
                ),
              ),
            ),
    );
  }

  /// The [bar], the [page] and the tray, one under the other. With [clearTop] the page starts
  /// below the status bar even without a [bar].
  Widget _content(
    AppBar? bar,
    Widget page, {
    required bool clearTop,
    required double trayHeight,
  }) => Builder(
    builder: (context) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (bar != null)
          SizedBox(
            height:
                bar.preferredSize.height + MediaQuery.paddingOf(context).top,
            // The bar alone would keep the tint of whichever page scrolled last.
            child: FlexibleSpaceBarSettings(
              toolbarOpacity: 1,
              minExtent: bar.preferredSize.height,
              maxExtent: bar.preferredSize.height,
              currentExtent: bar.preferredSize.height,
              isScrolledUnder: _scrolled.contains(widget.current),
              child: bar,
            ),
          )
        else if (clearTop)
          SizedBox(height: MediaQuery.paddingOf(context).top),
        Expanded(
          key: const ValueKey('page'),
          child: MediaQuery.removePadding(
            context: context,
            removeTop: clearTop,
            child: StubeSelectionHost(changed: _selectionChanged, child: page),
          ),
        ),
        if (widget.aboveNavigation case final tray?)
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: trayHeight),
            child: SingleChildScrollView(primary: false, child: tray),
          ),
      ],
    ),
  );

  Widget _rail(List<StubeDestination> destinations, StubeTexts says) => Focus(
    key: _navigation,
    focusNode: _navigationFocus,
    child: FocusTraversalGroup(
      child: LayoutBuilder(
        builder: (context, constraints) => SingleChildScrollView(
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: constraints.maxHeight),
            child: IntrinsicHeight(
              child: NavigationRail(
                selectedIndex: widget.current,
                onDestinationSelected: widget.onSelected,
                labelType: NavigationRailLabelType.all,
                destinations: <NavigationRailDestination>[
                  for (final (index, destination) in destinations.indexed)
                    NavigationRailDestination(
                      icon: _Slot(this, index, _icon(destination, says)),
                      label: Text(destination.label),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Future<void> _showMore() async {
    final navigator = Navigator.of(context);
    final says = StubeTexts.ofScreen(context);
    final current = widget.current;
    final destinations = widget.destinations;
    final route = StubeSheetRoute<int>(
      context: context,
      handle: true,
      modalBarrierColor: Theme.of(context).colorScheme.scrim,
      builder: (context) => SingleChildScrollView(
        child: StubeSheet(
          title: says.allApps,
          children: <Widget>[
            for (final (index, destination) in destinations.indexed)
              ListTile(
                leading: _icon(destination, says),
                title: Text(destination.label),
                selected: index == current,
                onTap: () => Navigator.of(context).pop(index),
              ),
          ],
        ),
      ),
    );
    _picker = route;
    final chosen = await navigator.push(route);
    if (!mounted || _picker != route) return;
    _picker = null;
    if (chosen != null) {
      widget.onSelected(chosen);
      return;
    }
    // Dismissed: focus goes back to where the sheet was opened from, which a resize may have
    // replaced by the rail.
    _focusSlotAfterBuild(_moreSlot);
  }
}

/// The bottom bar's labels, each on one line: when the widest of [labels] does not fit its slot,
/// all are drawn smaller, down to a readable size, and only then is one cut off.
class _FittedLabels extends StatelessWidget {
  const _FittedLabels({required this.labels, required this.child});

  final List<String> labels;
  final Widget child;

  static const _readable = 10.0;
  static const _step = 0.5;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, bar) {
      final theme = Theme.of(context);
      final style = theme.textTheme.labelMedium!;
      // Material draws a tab's label no larger than this.
      final scaler = MediaQuery.textScalerOf(context)
          .clamp(maxScaleFactor: 1.3);
      final sides = MediaQuery.paddingOf(context).horizontal;
      final slot = (bar.maxWidth - sides) / labels.length - _step * 4;
      final painter = TextPainter(
        textDirection: Directionality.of(context),
        textScaler: scaler,
      );
      var size = style.fontSize!;
      bool fits(String label) {
        painter
          ..text = TextSpan(
            text: label,
            style: style.copyWith(fontSize: size),
          )
          ..layout();
        return painter.width <= slot;
      }

      for (final label in labels) {
        while (scaler.scale(size - _step) >= _readable && !fits(label)) {
          size -= _step;
        }
      }
      painter.dispose();
      return NavigationBarTheme(
        data: NavigationBarTheme.of(context).copyWith(
          labelTextStyle: WidgetStateProperty.resolveWith(
            (states) => style.copyWith(
              fontSize: size,
              overflow: TextOverflow.ellipsis,
              color: states.contains(WidgetState.selected)
                  ? theme.colorScheme.onSurface
                  : theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
        child: child,
      );
    },
  );
}

/// Marks the icon of a bar or rail item with its slot, so the scaffold can tell which item has
/// focus and find its counterpart in the other layout.
class _Slot extends StatelessWidget {
  const _Slot(this.owner, this.slot, this.child);

  final State<StubeScaffold> owner;
  final int slot;
  final Widget child;

  @override
  Widget build(BuildContext context) => child;
}

/// The sheet a phone uses instead of a dialog or a menu: a title and a column of content.
class StubeSheet extends StatelessWidget {
  /// Creates the sheet inside a [StubeSheetRoute].
  const StubeSheet({required this.title, required this.children, super.key});

  /// What the sheet is for.
  final String title;

  /// The sheet's rows.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final style = Theme.of(context).textTheme;
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.only(
          top: tokens?.space4 ?? 0,
          bottom: tokens?.space2 ?? 0,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: Text(title, style: style.titleMedium),
            ),
            SizedBox(height: tokens?.space2 ?? 0),
            ...children,
          ],
        ),
      ),
    );
  }
}

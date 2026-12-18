import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../theme/tokens.dart';

/// One place the app goes: its label, its icon from the shared set and the page it shows.
@immutable
class StubeDestination {
  /// Creates a destination.
  const StubeDestination({
    required this.label,
    required this.icon,
    required this.page,
    this.title,
  });

  /// What the destination is called, in the bar, the rail and the "More" list.
  final String label;

  /// A page title for the top bar while this destination is on screen; none by default.
  ///
  /// The bar's own height does not change. Leave it unset where the label already names the page.
  final String? title;

  /// The icon name from the shared set.
  final String icon;

  /// The page the destination shows.
  final Widget page;
}

/// The app's frame: a bottom bar on a phone and a rail on a wide screen (mobile-apps design D6,
/// D18).
///
/// Up to four destinations fit the bottom bar; a fifth or later moves behind "More", which the
/// bar shows as its fourth item and which opens the rest.
///
/// Crossing the breakpoint, as an iPad window does in Split View, only swaps the bar for the
/// rail. The page stays mounted, so its route, back stack and focus stay put.
class StubeScaffold extends StatelessWidget {
  /// Creates the frame; [onSelected] reports the destination the person chose.
  const StubeScaffold({
    required this.destinations,
    required this.onSelected,
    this.current = 0,
    this.actions = const <Widget>[],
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

  /// How many destinations the bottom bar shows before "More".
  static const barSlots = 4;

  /// The windows above this width get the rail.
  static const railBreakpoint = 600.0;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final width = MediaQuery.sizeOf(context).width;
    final wide = width >= (tokens?.breakpointCompact ?? railBreakpoint);
    final more = destinations.length > barSlots;
    final shown = more
        ? destinations.take(barSlots - 1).toList()
        : destinations;
    final selected = destinations.isEmpty
        ? null
        : destinations[current.clamp(0, destinations.length - 1)];
    final page = selected?.page ?? const SizedBox.shrink();
    final title = selected?.title;
    final bar = AppBar(
      title: title == null ? null : Text(title),
      titleSpacing: title == null ? null : tokens?.space5,
      actions: actions,
    );

    // One tree for both layouts: only the rail and the bar come and go, so the page is never
    // remounted when the window changes width.
    return Scaffold(
      appBar: bar,
      body: Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (wide) ...<Widget>[
            NavigationRail(
              selectedIndex: current,
              onDestinationSelected: onSelected,
              labelType: NavigationRailLabelType.all,
              destinations: <NavigationRailDestination>[
                for (final destination in destinations)
                  NavigationRailDestination(
                    icon: StubeIcon(destination.icon),
                    label: Text(destination.label),
                  ),
              ],
            ),
            const VerticalDivider(width: 1),
          ],
          Expanded(child: page),
        ],
      ),
      bottomNavigationBar: wide
          ? null
          : NavigationBar(
              selectedIndex: more
                  ? (current < barSlots - 1 ? current : barSlots - 1)
                  : current,
              onDestinationSelected: (index) {
                if (more && index == barSlots - 1) {
                  _showMore(context);
                  return;
                }
                onSelected(index);
              },
              destinations: <Widget>[
                for (final destination in shown)
                  NavigationDestination(
                    icon: StubeIcon(destination.icon),
                    label: destination.label,
                  ),
                if (more)
                  const NavigationDestination(
                    icon: StubeIcon('menu'),
                    label: 'More',
                  ),
              ],
            ),
    );
  }

  Future<void> _showMore(BuildContext context) => showModalBottomSheet<void>(
    context: context,
    builder: (context) => StubeSheet(
      title: 'All apps',
      children: <Widget>[
        for (final (index, destination) in destinations.indexed)
          ListTile(
            leading: StubeIcon(destination.icon),
            title: Text(destination.label),
            selected: index == current,
            onTap: () {
              Navigator.of(context).pop();
              onSelected(index);
            },
          ),
      ],
    ),
  );
}

/// The sheet a phone uses instead of a dialog or a menu: a title and a column of content.
class StubeSheet extends StatelessWidget {
  /// Creates the sheet inside a [showModalBottomSheet] builder.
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

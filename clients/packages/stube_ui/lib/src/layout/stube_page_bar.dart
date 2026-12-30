import 'package:material_ui/material_ui.dart';

import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// Tells the frame around a page that the page now draws its own [StubePageBar] ([covers]), or no
/// longer does, so that there is only ever one bar.
class StubePageBarNotification extends Notification {
  /// Creates the notice.
  const StubePageBarNotification({required this.covers});

  /// Whether the page draws the bar.
  final bool covers;
}

/// One action of a [StubePageBar].
@immutable
class StubeBarAction {
  /// Creates an action.
  const StubeBarAction({
    required this.label,
    required this.icon,
    required this.onPressed,
    this.selectedIcon,
    this.selected,
    this.focusNode,
    this.menuOnly = false,
  });

  /// What it does, as its tooltip and its words in the overflow menu.
  final String label;

  /// Its icon.
  final Widget icon;

  /// The icon while [selected].
  final Widget? selectedIcon;

  /// Whether a two-state action is on; null for an ordinary one.
  final bool? selected;

  /// Runs the action; null shows it as off.
  final VoidCallback? onPressed;

  /// Focus of its button while it is in the bar.
  final FocusNode? focusNode;

  /// Whether it is always behind "More actions", as for something rarely wanted.
  final bool menuOnly;
}

/// The bar of a page opened from another one: a back arrow, what the page shows with a quiet
/// second line, and its actions. Actions that do not fit beside a readable title move behind
/// "More actions", last ones first.
class StubePageBar extends StatelessWidget implements PreferredSizeWidget {
  /// Creates the bar.
  const StubePageBar({
    required this.title,
    required this.backLabel,
    required this.onBack,
    this.subtitle,
    this.backFocus,
    this.autofocusBack = false,
    this.actions = const <StubeBarAction>[],
    this.primary = true,
    super.key,
  });

  /// What the page shows.
  final String title;

  /// A quiet second line, such as a count.
  final String? subtitle;

  /// Where the back arrow leads, for its tooltip and screen readers.
  final String backLabel;

  /// Leaves the page; null while it cannot be left.
  final VoidCallback? onBack;

  /// Focus of the back arrow.
  final FocusNode? backFocus;

  /// Whether the back arrow takes focus when the page opens.
  final bool autofocusBack;

  /// The actions, most used first.
  final List<StubeBarAction> actions;

  /// Whether the bar is at the top of the window and keeps clear of the status bar.
  final bool primary;

  /// The least width that keeps a title readable, in touch targets.
  static const _titleSlots = 3;

  @override
  Size get preferredSize => const Size.fromHeight(kToolbarHeight);

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    return LayoutBuilder(
      builder: (context, constraints) {
        // The arrow and the title come first; the rest is for actions.
        final slots =
            (constraints.maxWidth / kMinInteractiveDimension).floor() -
            1 -
            _titleSlots;
        final inBar = actions.where((action) => !action.menuOnly).toList();
        final shown = actions.length <= slots && inBar.length == actions.length
            ? inBar
            : inBar.take((slots - 1).clamp(0, inBar.length)).toList();
        final inMenu = actions.where((action) => !shown.contains(action));
        return AppBar(
          primary: primary,
          automaticallyImplyLeading: false,
          leading: IconButton(
            focusNode: backFocus,
            autofocus: autofocusBack,
            tooltip: backLabel,
            onPressed: onBack,
            icon: const Icon(Icons.arrow_back),
          ),
          titleSpacing: tokens?.space1,
          title: StubeBarTitle(title: title, subtitle: subtitle),
          actions: <Widget>[
            for (final action in shown)
              IconButton(
                focusNode: action.focusNode,
                tooltip: action.label,
                isSelected: action.selected,
                icon: action.icon,
                selectedIcon: action.selectedIcon,
                onPressed: action.onPressed,
              ),
            if (inMenu.isNotEmpty)
              PopupMenuButton<VoidCallback>(
                tooltip: StubeTexts.ofScreen(context).moreActions,
                onSelected: (run) => run(),
                itemBuilder: (context) => <PopupMenuEntry<VoidCallback>>[
                  for (final action in inMenu)
                    PopupMenuItem<VoidCallback>(
                      value: action.onPressed,
                      enabled: action.onPressed != null,
                      child: Text(action.label),
                    ),
                ],
              ),
          ],
        );
      },
    );
  }
}

/// A bar's title with a quiet [subtitle] under it while there is one, in the bar's fixed height.
/// A long title ends in an ellipsis, or gets smaller when it has to stay [whole]; screen readers
/// get all of it.
class StubeBarTitle extends StatelessWidget {
  /// Creates the title.
  const StubeBarTitle({
    required this.title,
    this.subtitle,
    this.titleLabel,
    this.whole = false,
    super.key,
  });

  /// What the page shows.
  final String title;

  /// The second line.
  final String? subtitle;

  /// What screen readers say for [title], when the title is short for something.
  final String? titleLabel;

  /// Whether a title that does not fit gets smaller instead of being cut, as for a date.
  final bool whole;

  @override
  Widget build(BuildContext context) {
    final subtitle = this.subtitle;
    if (subtitle == null) {
      if (!whole) return Text(title);
      return FittedBox(
        fit: BoxFit.scaleDown,
        alignment: AlignmentDirectional.centerStart,
        child: Text(title, semanticsLabel: titleLabel),
      );
    }
    final text = Theme.of(context).textTheme;
    return LayoutBuilder(
      builder: (context, constraints) => FittedBox(
        fit: BoxFit.scaleDown,
        alignment: AlignmentDirectional.centerStart,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: whole ? double.infinity : constraints.maxWidth,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                title,
                semanticsLabel: titleLabel,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: text.titleMedium,
              ),
              Text(
                subtitle,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: text.bodySmall?.copyWith(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

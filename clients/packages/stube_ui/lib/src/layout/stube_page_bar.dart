import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// A bar may grow to twice a toolbar, which holds two title lines and a second line.
const _barLimit = Size.fromHeight(kToolbarHeight * 2);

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
/// "More actions", last ones first. The bar grows for a title that needs two lines.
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

  /// The most it grows to; a scaffold gives it the height it takes.
  @override
  Size get preferredSize => _barLimit;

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
        final buttons = shown.length + (inMenu.isEmpty ? 0 : 1);
        final height = StubeBarTitle.barHeight(
          context,
          title: title,
          subtitle: subtitle,
          width:
              constraints.maxWidth -
              kToolbarHeight -
              2 * (tokens?.space1 ?? 0) -
              buttons * kMinInteractiveDimension,
        );
        final bar = AppBar(
          primary: primary,
          toolbarHeight: height,
          automaticallyImplyLeading: false,
          leading: IconButton(
            focusNode: backFocus,
            autofocus: autofocusBack,
            tooltip: backLabel,
            onPressed: onBack,
            icon: const StubeIcon('chevron-left'),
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
                icon: const StubeIcon('more'),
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
        return _sized(context, bar, height, primary: primary);
      },
    );
  }
}

/// [words] laid out in [width] as a [Text] would draw them: bold when the person asks for
/// bold text. Says how high they are and whether they end in an ellipsis.
({double height, bool cut}) _measure(
  BuildContext context,
  String words,
  TextStyle? style, {
  required double width,
  required int lines,
  required TextScaler scaler,
}) {
  final painter = TextPainter(
    text: TextSpan(
      text: words,
      style: MediaQuery.boldTextOf(context)
          ? (style ?? const TextStyle()).copyWith(fontWeight: FontWeight.bold)
          : style,
    ),
    textDirection: Directionality.of(context),
    textScaler: scaler,
    maxLines: lines,
  )..layout(maxWidth: math.max(0, width));
  final result = (height: painter.height, cut: painter.didExceedMaxLines);
  painter.dispose();
  return result;
}

/// [bar] at its own height: the scaffold allows the tallest one, which it would otherwise fill.
Widget _sized(
  BuildContext context,
  AppBar bar,
  double height, {
  bool primary = true,
}) => SizedBox(
  height: height + (primary ? MediaQuery.paddingOf(context).top : 0),
  child: bar,
);

/// The app bar of a page with a title and the usual way back. A long title stands on two smaller
/// lines, and the bar grows when large text needs it.
class StubeAppBar extends StatelessWidget implements PreferredSizeWidget {
  /// Creates the bar.
  const StubeAppBar({
    required this.title,
    this.leading,
    this.actions,
    super.key,
  });

  /// What the page shows.
  final String title;

  /// Replaces the back arrow, such as a close button.
  final Widget? leading;

  /// Buttons after the title.
  final List<Widget>? actions;

  /// The most it grows to; a scaffold gives it the height it takes.
  @override
  Size get preferredSize => _barLimit;

  @override
  Widget build(BuildContext context) {
    final led =
        leading != null ||
        (ModalRoute.of(context)?.impliesAppBarDismissal ?? false);
    return LayoutBuilder(
      builder: (context, constraints) {
        final height = StubeBarTitle.barHeight(
          context,
          title: title,
          width:
              constraints.maxWidth -
              (led ? kToolbarHeight : 0) -
              (actions?.length ?? 0) * kMinInteractiveDimension -
              2 * NavigationToolbar.kMiddleSpacing,
        );
        return _sized(
          context,
          AppBar(
            toolbarHeight: height,
            leading: leading,
            title: StubeBarTitle(title: title),
            actions: actions,
          ),
          height,
        );
      },
    );
  }
}

/// A bar's title with a quiet [subtitle] under it while there is one. A title that does not fit
/// one line stands on two in the smaller style, and ends in an ellipsis only after the second.
/// What is higher than its bar gets smaller, as does a title that has to stay [whole]; screen
/// readers get all of it.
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

  /// Whether a title that does not fit gets smaller instead of taking a second line, as for a
  /// date.
  final bool whole;

  /// How far Material lets a bar's title grow with the text size, for a bar of one's own.
  static const maxTextScale = 1.34;

  /// The height a bar needs for [title] and [subtitle] in [width], at least a toolbar.
  static double barHeight(
    BuildContext context, {
    required String title,
    required double width,
    String? subtitle,
  }) {
    final theme = Theme.of(context);
    final scaler = MediaQuery.textScalerOf(context)
        .clamp(maxScaleFactor: StubeBarTitle.maxTextScale);
    ({double height, bool cut}) measure(
      String words,
      TextStyle? style,
      int lines,
    ) => _measure(
      context,
      words,
      style,
      width: width,
      lines: lines,
      scaler: scaler,
    );

    final text = theme.textTheme;
    final large = theme.appBarTheme.titleTextStyle ?? text.titleLarge;
    if (subtitle == null && !measure(title, large, 1).cut) {
      return kToolbarHeight;
    }
    final height =
        measure(title, text.titleMedium, 2).height +
        (subtitle == null ? 0 : measure(subtitle, text.bodySmall, 1).height);
    // A bar that grows for its words leaves them some room above and below.
    final room = theme.extension<StubeTokens>()?.space1 ?? 0;
    return math.max(kToolbarHeight, height.ceilToDouble() + 2 * room);
  }

  @override
  Widget build(BuildContext context) {
    final subtitle = this.subtitle;
    final text = Theme.of(context).textTheme;
    if (subtitle == null) {
      if (!whole) {
        return LayoutBuilder(
          builder: (context, constraints) {
            final fits = !_measure(
              context,
              title,
              DefaultTextStyle.of(context).style,
              width: constraints.maxWidth,
              lines: 1,
              scaler: MediaQuery.textScalerOf(context),
            ).cut;
            if (fits) return Text(title, semanticsLabel: titleLabel);
            return FittedBox(
              fit: BoxFit.scaleDown,
              alignment: AlignmentDirectional.centerStart,
              child: SizedBox(
                width: constraints.maxWidth,
                child: Text(
                  title,
                  semanticsLabel: titleLabel,
                  maxLines: 2,
                  softWrap: true,
                  overflow: TextOverflow.ellipsis,
                  style: text.titleMedium,
                ),
              ),
            );
          },
        );
      }
      return FittedBox(
        fit: BoxFit.scaleDown,
        alignment: AlignmentDirectional.centerStart,
        child: Text(title, semanticsLabel: titleLabel),
      );
    }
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
                maxLines: whole ? 1 : 2,
                softWrap: !whole,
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

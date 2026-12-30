import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// Whether the text is large enough that pinned buttons would crowd out the words.
bool stubeLargeText(BuildContext context) =>
    MediaQuery.textScalerOf(context).scale(16) >= 24;

/// A page that reads from the top and keeps its actions at the bottom (mobile-apps design D6).
///
/// The [body] scrolls, top-aligned, in a column no wider than the compact breakpoint. The
/// [actions] sit below it in a region of their own that stays visible: put the page under a
/// `Scaffold` and the keyboard lifts the region instead of covering it. The region scrolls when
/// its buttons would take more than half of the page, so the body is never squeezed out.
///
/// At large text ([stubeLargeText]) nothing is pinned: body and actions are one scroll, with the
/// actions at the bottom of a page that has room and after the words on one that does not. An open
/// keyboard keeps them pinned above it.
///
/// Each action is as wide as the column and at least [StubeTokens.controlLg] high, with a tap
/// target of at least 48 dp, so a `FilledButton` or a `TextButton` placed here needs no sizing
/// of its own. The page's size wins over the app theme's button size and the theme still
/// supplies everything else; a button's own `style:` overrides both. The first action is the one the page is for; the rest are quieter exits.
class StubeActionPage extends StatelessWidget {
  /// Creates the page.
  const StubeActionPage({required this.body, required this.actions, super.key});

  /// What the person reads and fills in; it scrolls.
  final Widget body;

  /// The buttons of the bottom region, from the main action to the quietest exit.
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final size = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size.fromHeight(tokens.controlLg)),
      tapTargetSize: MaterialTapTargetSize.padded,
    );
    Widget column(Widget child) => Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
        child: child,
      ),
    );
    final words = Padding(
      padding: EdgeInsets.all(tokens.space6),
      child: column(body),
    );
    final buttons = Padding(
      padding: EdgeInsets.fromLTRB(
        tokens.space6,
        tokens.space2,
        tokens.space6,
        tokens.space4,
      ),
      child: column(
        Theme(
          data: theme.copyWith(
            filledButtonTheme: FilledButtonThemeData(
              style: size.merge(theme.filledButtonTheme.style),
            ),
            textButtonTheme: TextButtonThemeData(
              style: size.merge(theme.textButtonTheme.style),
            ),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              for (final (index, action) in actions.indexed) ...<Widget>[
                if (index > 0) SizedBox(height: tokens.space2),
                action,
              ],
            ],
          ),
        ),
      ),
    );
    // A Scaffold takes the keyboard out of the MediaQuery, so ask the view.
    final follow =
        stubeLargeText(context) && View.of(context).viewInsets.bottom == 0;
    return SafeArea(
      child: LayoutBuilder(
        builder: (context, page) => follow
            ? SingleChildScrollView(
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: page.maxHeight),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[words, buttons],
                  ),
                ),
              )
            : Column(
                children: <Widget>[
                  Expanded(child: SingleChildScrollView(child: words)),
                  ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: page.maxHeight / 2),
                    child: SingleChildScrollView(
                      primary: false,
                      child: buttons,
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}

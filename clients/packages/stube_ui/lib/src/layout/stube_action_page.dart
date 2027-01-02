import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';
import 'stube_readable.dart';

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
/// keyboard keeps them pinned above it. A page that [StubeActionPage.follows] puts them right after
/// the words at any text size, also while the keyboard is open if there is room.
///
/// Each action is as wide as the column and at least [StubeTokens.controlLg] high, with a tap
/// target of at least 48 dp, so a `FilledButton` or a `TextButton` placed here needs no sizing
/// of its own. The page's size wins over the app theme's button size and the theme still
/// supplies everything else; a button's own `style:` overrides both. The first action is the one the page is for; the rest are quieter exits.
class StubeActionPage extends StatefulWidget {
  /// Creates the page.
  const StubeActionPage({
    required this.body,
    required this.actions,
    this.follows = false,
    this.divided = false,
    this.inset = true,
    super.key,
  });

  /// What the person reads and fills in; it scrolls.
  final Widget body;

  /// The buttons of the bottom region, from the main action to the quietest exit.
  final List<Widget> actions;

  /// Whether the actions come right after the words, as for one short question, rather than
  /// at the far edge of a tall screen. They stay there while the keyboard is open if there is
  /// room, and otherwise stay above the keyboard.
  final bool follows;

  /// Whether a line sets the pinned actions apart from the words that scroll under them, for a
  /// long list that would otherwise look cut off there.
  final bool divided;

  /// Whether the body gets the page's side margins. A body of settings groups brings its own.
  final bool inset;

  @override
  State<StubeActionPage> createState() => _StubeActionPageState();
}

class _StubeActionPageState extends State<StubeActionPage> {
  /// The buttons move between the scroll and the pinned region, and keep their focus.
  final _buttons = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final size = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size.fromHeight(tokens.controlLg)),
      tapTargetSize: MaterialTapTargetSize.padded,
    );
    final words = Padding(
      padding: widget.inset
          ? EdgeInsets.all(tokens.space6)
          : EdgeInsets.only(bottom: tokens.space6),
      child: StubeReadable(child: widget.body),
    );
    final buttons = Padding(
      key: _buttons,
      padding: EdgeInsets.fromLTRB(
        tokens.space6,
        tokens.space2,
        tokens.space6,
        tokens.space4,
      ),
      child: StubeReadable(
        child: Theme(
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
              for (final (index, action) in widget.actions.indexed) ...<Widget>[
                if (index > 0) SizedBox(height: tokens.space2),
                action,
              ],
            ],
          ),
        ),
      ),
    );
    return SafeArea(
      child: LayoutBuilder(
        builder: (context, page) {
          // A Scaffold takes the keyboard out of the MediaQuery, so ask the
          // view, here where the room it takes is laid out.
          final keyboard = View.of(context).viewInsets.bottom > 0;
          final follow =
              (widget.follows || stubeLargeText(context)) && !keyboard;
          // One tree for both, so the body keeps its state as the keyboard
          // comes and goes.
          return Column(
            children: <Widget>[
              // Loose, the words take no more than they need, so the buttons below come
              // right after them when both fit and are pinned when they do not.
              Flexible(
                fit: widget.follows && keyboard ? FlexFit.loose : FlexFit.tight,
                child: LayoutBuilder(
                  builder: (context, room) => SingleChildScrollView(
                    child: ConstrainedBox(
                      constraints: BoxConstraints(
                        minHeight: follow && !widget.follows
                            ? room.maxHeight
                            : 0,
                      ),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: <Widget>[words, if (follow) buttons],
                      ),
                    ),
                  ),
                ),
              ),
              if (!follow && widget.divided) const Divider(height: 1),
              if (!follow)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: page.maxHeight / 2),
                  child: SingleChildScrollView(primary: false, child: buttons),
                ),
            ],
          );
        },
      ),
    );
  }
}

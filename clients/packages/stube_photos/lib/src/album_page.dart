import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// One page of the Albums tab: its [bar] with the [children] below it.
///
/// With [fills] the bar stays put while the rest scrolls; otherwise the page around it scrolls.
class AlbumPage extends StatelessWidget {
  /// Creates the page.
  const AlbumPage({
    required this.bar,
    required this.children,
    required this.fills,
    super.key,
  });

  /// The page's bar.
  final Widget bar;

  /// What the page shows, top to bottom.
  final List<Widget> children;

  /// Whether the page has a bounded height to itself.
  final bool fills;

  /// The side margin of everything on the Albums tab, the same as the Library's.
  static EdgeInsets inset(BuildContext context) => EdgeInsets.symmetric(
    horizontal: Theme.of(context).extension<StubeTokens>()!.space5,
  );

  /// How many photos and videos an album holds, in words.
  static String count(int items) => items == 1 ? '1 item' : '$items items';

  /// Gives the rows in [child] the margin of [inset]. Buttons at their end keep their own
  /// padding inside it.
  static Widget rows(BuildContext context, {required Widget child}) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return ListTileTheme.merge(
      contentPadding: EdgeInsetsDirectional.only(
        start: tokens.space5,
        end: tokens.space2,
      ),
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    if (!fills) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [bar, ...children],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        bar,
        Expanded(
          child: SafeArea(
            top: false,
            child: SingleChildScrollView(
              primary: false,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: children,
              ),
            ),
          ),
        ),
      ],
    );
  }
}

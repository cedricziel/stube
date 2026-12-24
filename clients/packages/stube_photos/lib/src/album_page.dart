import 'package:material_ui/material_ui.dart';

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

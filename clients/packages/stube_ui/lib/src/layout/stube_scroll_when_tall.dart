import 'package:material_ui/material_ui.dart';

/// A message that fills a page: centred while it fits, scrolled when it does not.
///
/// Put it outside a live region, so the words still belong to the node that
/// announces them.
class StubeScrollWhenTall extends StatelessWidget {
  /// Creates the scroll around [child].
  const StubeScrollWhenTall({required this.child, super.key});

  /// The message.
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Center(child: SingleChildScrollView(child: child));
}

import 'package:material_ui/material_ui.dart';

/// The running tasks of the app in one place, above the navigation (mobile-apps design D6).
///
/// It draws the [StubeProgressRow]s it is given on a raised surface and takes no space while
/// there are none. A screen reader finds them as one group, [label], so the rows are not
/// mistaken for part of the screen below.
class StubeProgressTray extends StatelessWidget {
  /// Creates the tray of [rows].
  const StubeProgressTray({required this.rows, required this.label, super.key});

  /// The rows to show, oldest first.
  final List<Widget> rows;

  /// What a screen reader calls the group, in the language of the screen.
  final String label;

  @override
  Widget build(BuildContext context) {
    if (rows.isEmpty) return const SizedBox.shrink();
    return Material(
      color: Theme.of(context).colorScheme.surfaceContainerHigh,
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        label: label,
        child: Column(mainAxisSize: MainAxisSize.min, children: rows),
      ),
    );
  }
}

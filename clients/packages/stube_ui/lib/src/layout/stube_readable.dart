import 'dart:math' show max;

import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// Keeps [child] in a column in the middle that is no wider than the compact breakpoint, so that
/// lines and rows stay readable in a wide window. Put it inside the scroll view, so that the wheel
/// works beside the column too; a list that builds its rows as they show takes [gutter] instead.
class StubeReadable extends StatelessWidget {
  /// Creates the column around [child].
  const StubeReadable({required this.child, super.key});

  /// What the column holds.
  final Widget child;

  /// The space on each side of the column on a page of [width], and at least [least].
  static double gutter(
    BuildContext context,
    double width, {
    required double least,
  }) => max(least, (width - _width(context)) / 2);

  static double _width(BuildContext context) =>
      Theme.of(context).extension<StubeTokens>()!.breakpointCompact;

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: _width(context)),
      child: child,
    ),
  );
}

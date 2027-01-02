import 'dart:math' show max;

import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// Keeps [child] in a column in the middle that is no wider than the compact breakpoint, so that
/// lines and rows stay readable in a wide window. Put it inside the scroll view, so that the wheel
/// works beside the column too; [StubeReadableList] is such a page, and a list that builds its rows as
/// they show takes [gutter].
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

/// A scrolling page of a few [children] in the column of [StubeReadable].
class StubeReadableList extends StatelessWidget {
  /// Creates the page.
  const StubeReadableList({required this.children, this.padding, super.key});

  /// What stands in the column, from the top.
  final List<Widget> children;

  /// The space around the column; a wide page has more at its sides. Without it the page keeps clear
  /// of the system's own areas above and below, as a [ListView] does.
  final EdgeInsets? padding;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, bounds) {
      final least =
          padding ?? MediaQuery.paddingOf(context).copyWith(left: 0, right: 0);
      double side(double least) =>
          StubeReadable.gutter(context, bounds.maxWidth, least: least);
      return ListView(
        padding: least.copyWith(
          left: side(least.left),
          right: side(least.right),
        ),
        children: children,
      );
    },
  );
}

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:stube_tokens/stube_tokens.dart';

/// An icon of the shared set (design D19), drawn from the SVG source in `stube_tokens`.
///
/// A name the set does not know draws the generic module icon, as navigation entries do when a
/// module names an icon this release does not ship.
class StubeIcon extends StatelessWidget {
  /// Creates the icon named [name]; [size] defaults to the tokens' medium icon.
  const StubeIcon(
    this.name, {
    super.key,
    this.size,
    this.color,
    this.semanticLabel,
  });

  /// The name in the shared icon set.
  final String name;

  /// Side length in logical pixels.
  final double? size;

  /// The tint; defaults to the ambient icon colour.
  final Color? color;

  /// What the icon means. Without it the icon is decorative and screen readers skip it.
  final String? semanticLabel;

  /// Drawn for a name the set does not know.
  static const fallback = 'grid';

  /// The SVG source [name] draws: its own, or the generic module icon.
  static String sourceOf(String name) =>
      stubeIcons[name] ?? stubeIcons[fallback]!;

  @override
  Widget build(BuildContext context) {
    final side = size ?? StubeDimensions.iconMd;
    final tint = color ?? IconTheme.of(context).color;
    final picture = SvgPicture.string(
      sourceOf(name),
      width: side,
      height: side,
      colorFilter: tint == null
          ? null
          : ColorFilter.mode(tint, BlendMode.srcIn),
    );
    if (semanticLabel == null) return ExcludeSemantics(child: picture);
    return Semantics(label: semanticLabel, child: picture);
  }
}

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
    this.outline,
    this.filled = false,
    this.semanticLabel,
  });

  /// The name in the shared icon set.
  final String name;

  /// Side length in logical pixels.
  final double? size;

  /// The tint; defaults to the ambient icon colour.
  final Color? color;

  /// A ring of this colour around the strokes, for an icon that sits on a picture.
  final Color? outline;

  /// Whether the icon's shapes are filled with its colour, not only stroked.
  final bool filled;

  /// How far [outline] reaches past a stroke on each side, in logical pixels.
  static const outlineWidth = 1.3;

  /// The shared set draws on a grid of this many units.
  static const _grid = 24.0;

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
    var source = sourceOf(name);
    if (filled) {
      source = source.replaceFirst('fill="none"', 'fill="currentColor"');
    }
    Widget draw(String svg, Color? colour, double box) => SvgPicture.string(
      svg,
      width: box,
      height: box,
      colorFilter: colour == null
          ? null
          : ColorFilter.mode(colour, BlendMode.srcIn),
    );
    var picture = draw(source, tint, side);
    if (outline case final ring?) {
      // The ring reaches past the grid where a stroke already touches it, so its copy gets a
      // grid and a box that much wider.
      final reach = outlineWidth * _grid / side;
      final wider = source
          .replaceFirst(
            'viewBox="0 0 24 24"',
            'viewBox="${-reach} ${-reach} '
                '${_grid + 2 * reach} ${_grid + 2 * reach}"',
          )
          .replaceFirstMapped(
            RegExp('stroke-width="([0-9.]+)"'),
            (stroke) =>
                'stroke-width="${double.parse(stroke[1]!) + 2 * reach}"',
          );
      picture = Stack(
        clipBehavior: Clip.none,
        children: <Widget>[
          Positioned(
            left: -outlineWidth,
            top: -outlineWidth,
            child: draw(wider, ring, side + 2 * outlineWidth),
          ),
          picture,
        ],
      );
    }
    if (semanticLabel == null) return ExcludeSemantics(child: picture);
    return Semantics(label: semanticLabel, child: picture);
  }
}

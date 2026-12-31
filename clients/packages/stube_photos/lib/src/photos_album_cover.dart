import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The cover of an album as a small square or an arch: its picture, or the photo icon on the
/// sunken surface when the album has none or its picture could not be loaded.
///
/// It is decorative (a screen reader hears the album's title, not its cover) and takes no
/// permission decision: the caller passes a picture only for a cover the person may see, and
/// `null` for every other case. Search rows use it, and so can an album card.
class PhotosAlbumCover extends StatelessWidget {
  /// Creates a cover showing [image], or the icon when it is null.
  const PhotosAlbumCover({this.image, super.key})
    : fills = false,
      archHeight = null;

  /// Creates a cover that is as large a square as it is given, for an album card.
  const PhotosAlbumCover.fill({this.image, super.key})
    : fills = true,
      archHeight = null;

  /// Creates a cover under a round arch, [height] high and narrower than that.
  const PhotosAlbumCover.arch({required double height, this.image, super.key})
    : fills = false,
      archHeight = height;

  /// The height of an arch; null for a square.
  final double? archHeight;

  /// The height of an arch in a window [windowHeight] high, which leaves pictures to be seen
  /// below it.
  static double archHeightFor(double windowHeight) =>
      math.min(240, windowHeight * 0.32);

  /// The arch a page has room for: large text takes the room, and where only a stamp would be
  /// left, which would still push the pictures off the screen, there is none.
  static double? archRoomOf(BuildContext context) {
    final room =
        archHeightFor(MediaQuery.sizeOf(context).height) /
        math.max(1, MediaQuery.textScalerOf(context).scale(1));
    return room < _smallestArch ? null : room;
  }

  static const _smallestArch = 112.0;

  /// Whether the cover takes its size from the space around it.
  final bool fills;

  /// The cover's side length in logical pixels.
  static const side = 56.0;

  /// The picture, once the thumbnail path gave one.
  final ImageProvider? image;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final picture = image;
    Widget icon() => Center(
      child: StubeIcon(
        'photos',
        size: tokens.iconLg,
        color: scheme.onSurfaceVariant,
      ),
    );
    final arch = archHeight;
    final extent = fills || arch != null ? double.infinity : side;
    return ExcludeSemantics(
      child: _box(
        child: ClipRRect(
          borderRadius: arch == null
              ? BorderRadius.circular(fills ? tokens.radiusMd : tokens.radiusXs)
              : BorderRadius.vertical(
                  top: Radius.circular(arch * _archRatio / 2),
                  bottom: Radius.circular(tokens.radiusMd),
                ),
          child: ColoredBox(
            color: scheme.surfaceContainerLow,
            child: picture == null
                ? icon()
                : Image(
                    image: picture,
                    fit: BoxFit.cover,
                    width: extent,
                    height: extent,
                    // An arch shows the grid's thumbnail until its preview is decoded.
                    gaplessPlayback: arch != null,
                    // Until the first frame the sunken surface alone, so a cover that loads
                    // never flashes the icon. An arch draws nothing by itself until then.
                    frameBuilder: arch != null
                        ? null
                        : (context, child, frame, synchronous) =>
                              synchronous || frame != null
                              ? child
                              : const SizedBox.expand(),
                    errorBuilder: (context, error, stack) => icon(),
                  ),
          ),
        ),
      ),
    );
  }

  static const _archRatio = 0.8;

  Widget _box({required Widget child}) => switch (archHeight) {
    final height? => SizedBox(
      width: height * _archRatio,
      height: height,
      child: child,
    ),
    null when fills => AspectRatio(aspectRatio: 1, child: child),
    null => SizedBox.square(dimension: side, child: child),
  };
}

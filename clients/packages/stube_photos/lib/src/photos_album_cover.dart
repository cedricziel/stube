import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The cover of an album as a small square: its picture, or the photo icon on the sunken surface
/// when the album has none or its picture could not be loaded.
///
/// It is decorative (a screen reader hears the album's title, not its cover) and takes no
/// permission decision: the caller passes a picture only for a cover the person may see, and
/// `null` for every other case. Search rows use it, and so can an album card.
class PhotosAlbumCover extends StatelessWidget {
  /// Creates a cover showing [image], or the icon when it is null.
  const PhotosAlbumCover({this.image, super.key});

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
    return ExcludeSemantics(
      child: SizedBox.square(
        dimension: side,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(tokens.radiusXs),
          child: ColoredBox(
            color: scheme.surfaceContainerLow,
            child: picture == null
                ? icon()
                : Image(
                    image: picture,
                    fit: BoxFit.cover,
                    width: side,
                    height: side,
                    // Until the first frame the sunken surface alone, so a cover that loads
                    // never flashes the icon.
                    frameBuilder: (context, child, frame, synchronous) =>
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
}

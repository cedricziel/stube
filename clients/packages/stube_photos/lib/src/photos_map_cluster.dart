import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';
import 'photos_album_cover_slot.dart';
import 'photos_area_page.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_new_mark.dart';
import 'texts/map_words.dart';

/// Photos taken close together, on the map: the newest of them, and how many they are.
class PhotosMapClusterMark extends StatelessWidget {
  /// Creates the mark; its place is [boxAt] the spot of [cluster].
  const PhotosMapClusterMark({
    required this.cluster,
    required this.covers,
    required this.onTap,
    super.key,
  });

  /// The photos.
  final PhotosMapCluster cluster;

  /// Where the picture comes from.
  final PhotosLibraryThumbnailLoader covers;

  /// Comes closer, or opens the photos.
  final VoidCallback onTap;

  /// The room of a mark whose picture has its middle at [spot]. The count stands out of its
  /// corner.
  static Rect boxAt(Offset spot, StubeTokens tokens) => Rect.fromCenter(
    center: spot,
    width: tokens.space12,
    height: tokens.space12,
  ).inflate(tokens.space2);

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = MapWords.of(context);
    final shown = MaterialLocalizations.of(context)
        .formatDecimal(cluster.count);
    final shape = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(tokens.radiusMd),
      side: BorderSide(color: scheme.surfaceContainerLowest, width: 2),
    );
    return Semantics(
      button: true,
      label: says.cluster(
        photosClusterPlace(cluster) ?? says.somewhere,
        cluster.count,
        shown,
      ),
      onTap: onTap,
      excludeSemantics: true,
      child: Stack(
        fit: StackFit.expand,
        children: [
          Padding(
            padding: EdgeInsets.all(tokens.space2),
            child: Stack(
              fit: StackFit.expand,
              children: [
                PhotosAlbumCoverSlot(
                  loader: covers,
                  item: PhotosTimelineBucketItem(
                    archived: false,
                    favourite: false,
                    hasMotion: false,
                    id: cluster.cover.id,
                    kind: 'image',
                    takenLocal: '',
                    thumbV: cluster.cover.thumbV,
                  ),
                  waiting: false,
                  builder: (_, image) => PhotosAlbumCover.fill(image: image),
                ),
                // Over the picture, so that a press and the focus can be seen.
                Material(
                  type: MaterialType.transparency,
                  shape: shape,
                  clipBehavior: Clip.antiAlias,
                  child: InkWell(onTap: onTap),
                ),
              ],
            ),
          ),
          if (cluster.count > 1)
            Align(
              alignment: AlignmentDirectional.topEnd,
              child: IgnorePointer(child: PhotosNewMark(shown)),
            ),
        ],
      ),
    );
  }
}

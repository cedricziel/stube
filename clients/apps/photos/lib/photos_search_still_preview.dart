import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_thumbnail_loader.dart';

/// One still result of a Photos search, full screen, with Back and nothing else
/// (photos-online-search group 8).
///
/// It shows the `preview` rendition of one asset that a search found, read through the search
/// screen's own loader. It has no timeline item, month, pager, count, zoom, video, original, share
/// or neighbour, and a hit has no `thumb_v`, so no version is sent. The loader, and with it the
/// bytes and the decoded image, belong to the search screen, never to this widget: closing it
/// keeps nothing.
class PhotosSearchStillPreview extends StatelessWidget {
  /// Creates the preview of [item], titled [title], read through [loader].
  const PhotosSearchStillPreview({
    required this.title,
    required this.item,
    required this.loader,
    super.key,
  });

  /// What the person searched for found: the result's title.
  final String title;

  /// The asset, keyed by id; it carries no version.
  final PhotosTimelineBucketItem item;

  /// The screen's preview loader, one asset at a time.
  final PhotosLibraryThumbnailLoader loader;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(title)),
    body: ListenableBuilder(
      listenable: loader,
      builder: (context, _) {
        final image = loader.imageFor(item);
        if (image != null) {
          return Center(
            child: Image(
              image: image,
              fit: BoxFit.contain,
              semanticLabel: title,
            ),
          );
        }
        return const StubeLoading(label: 'Loading photo');
      },
    ),
  );
}

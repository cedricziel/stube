import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';
import 'texts/album_words.dart';

/// One album as a row: cover, title on one line, and below it how many items it holds and, for an
/// album another person shared, who did.
///
/// A screen reader hears one button that reads the title, the count and the sharer together.
class PhotosAlbumRow extends StatelessWidget {
  /// Creates a row; [onOpen] runs on a tap.
  const PhotosAlbumRow({
    required this.title,
    required this.count,
    required this.onOpen,
    this.sharedBy,
    this.cover,
    super.key,
  });

  /// The album's title.
  final String title;

  /// How many photos and videos it holds, for the viewer.
  final int count;

  /// Who shared it with the person; null for an album of their own.
  final String? sharedBy;

  /// The cover picture, or null for the icon.
  final ImageProvider? cover;

  /// Opens the album.
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    final says = AlbumWords.of(context);
    final sharer = sharedBy;
    final details = [
      says.count(count),
      if (sharer != null) says.sharedBy(sharer),
    ];
    return Semantics(
      container: true,
      button: true,
      excludeSemantics: true,
      label: [
        title,
        says.count(count),
        if (sharer != null) says.sharedBySpoken(sharer),
      ].join(', '),
      onTap: onOpen,
      child: InkWell(
        onTap: onOpen,
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: tokens.space5,
            vertical: tokens.space2,
          ),
          child: Row(
            children: <Widget>[
              PhotosAlbumCover(image: cover),
              SizedBox(width: tokens.space3),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: text.bodyLarge,
                    ),
                    Text(
                      details.join(' · '),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: text.bodyMedium?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

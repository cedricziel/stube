import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';
import 'photos_new_mark.dart';

/// One album of a grid: its cover as a large square, the title and one line of details below.
///
/// A screen reader hears one button that reads the title and the details together.
class PhotosAlbumCard extends StatelessWidget {
  /// Creates a card; [onOpen] runs on a tap.
  const PhotosAlbumCard({
    required this.title,
    required this.onOpen,
    this.details = '',
    this.newMark,
    this.cover,
    this.focusNode,
    super.key,
  });

  /// The album's title.
  final String title;

  /// How many items it holds, who shared it and what it is about.
  final String details;

  /// What is new in it, in words.
  final String? newMark;

  /// The cover picture, or null for the icon.
  final ImageProvider? cover;

  /// Takes the focus back after the album closes.
  final FocusNode? focusNode;

  /// Opens the album.
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return MergeSemantics(
      child: Semantics(
        button: true,
        child: InkWell(
          focusNode: focusNode,
          onTap: onOpen,
          borderRadius: BorderRadius.circular(tokens.radiusMd),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              PhotosAlbumCover.fill(image: cover),
              SizedBox(height: tokens.space2),
              Text(
                title,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.titleSmall,
              ),
              if (newMark case final mark?)
                Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: PhotosNewMark(mark),
                ),
              if (details.isNotEmpty)
                Text(
                  details,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

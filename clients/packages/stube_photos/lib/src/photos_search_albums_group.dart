import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_row.dart';
import 'photos_search_albums_controller.dart';
import 'texts/library_words.dart';
import 'texts/search_words.dart';

/// The Albums group above the results of a search: up to [collapsedRows] rows, then a button that
/// shows the rest in place. Without rows it draws nothing. Give it a new key for a new query, so a
/// group a person expanded starts closed again.
class PhotosSearchAlbumsGroup extends StatefulWidget {
  /// Creates the group over [rows].
  const PhotosSearchAlbumsGroup({
    required this.rows,
    required this.coverOf,
    required this.onOpen,
    super.key,
  });

  /// How many rows show before `Show all albums`.
  static const collapsedRows = 3;

  /// The albums found, in the server's order.
  final List<PhotosSearchAlbum> rows;

  /// The cover picture of a row, or null for none or one the person may not see.
  final ImageProvider? Function(PhotosSearchAlbum row) coverOf;

  /// Opens an album.
  final ValueChanged<PhotosSearchAlbum> onOpen;

  @override
  State<PhotosSearchAlbumsGroup> createState() =>
      _PhotosSearchAlbumsGroupState();
}

class _PhotosSearchAlbumsGroupState extends State<PhotosSearchAlbumsGroup> {
  var _expanded = false;

  @override
  Widget build(BuildContext context) {
    final rows = widget.rows;
    if (rows.isEmpty) return const SizedBox.shrink();
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final shown = _expanded
        ? rows
        : rows.take(PhotosSearchAlbumsGroup.collapsedRows).toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Padding(
          padding: EdgeInsetsDirectional.only(
            start: tokens.space5,
            end: tokens.space5,
            top: tokens.space2,
          ),
          child: Semantics(
            header: true,
            child: Text(
              LibraryWords.of(context).albums,
              style: Theme.of(context).textTheme.titleSmall,
            ),
          ),
        ),
        for (final row in shown)
          PhotosAlbumRow(
            key: ValueKey(row.id),
            title: row.title,
            count: row.count,
            sharedBy: row.sharedBy,
            cover: widget.coverOf(row),
            onOpen: () => widget.onOpen(row),
          ),
        if (!_expanded && rows.length > shown.length)
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: Padding(
              padding: EdgeInsetsDirectional.only(start: tokens.space3),
              child: TextButton(
                onPressed: () => setState(() => _expanded = true),
                child: Text(SearchWords.of(context).showAllAlbums(rows.length)),
              ),
            ),
          ),
        SizedBox(height: tokens.space2),
      ],
    );
  }
}

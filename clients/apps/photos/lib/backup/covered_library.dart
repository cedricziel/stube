import 'album_library_source.dart';
import 'library_source.dart';
import 'since_library_source.dart';

/// What a backup covers of [source]: the picked [albums] (`null`: all photos), from [since] on
/// (`null`: all time). A source that cannot list albums is [LibraryAlbumsUnsupported] rather
/// than the whole library.
LibrarySource coveredLibrary(
  LibrarySource source, {
  DateTime? since,
  Set<String>? albums,
}) {
  final picked = albums == null
      ? source
      : SelectedAlbumsSource(_albumSource(source), albums);
  return since == null ? picked : SinceLibrarySource(picked, since);
}

/// The local ids of the assets of [albums] in [source].
Future<Set<String>> assetsOfAlbums(LibrarySource source, Set<String> albums) =>
    _albumSource(source).assetsInAlbums(albums);

LibraryAlbumSource _albumSource(LibrarySource source) =>
    source is LibraryAlbumSource
    ? source
    : throw const LibraryAlbumsUnsupported();

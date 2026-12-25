import 'album_library_source.dart';
import 'library_source.dart';
import 'shared_album_library_source.dart';
import 'since_library_source.dart';

/// What a backup covers of [source]: the picked [albums] (`null`: all photos), then the ticked
/// [sharedAlbums], from [since] on (`null`: all time). A source that cannot list the albums asked
/// for is [LibraryAlbumsUnsupported] rather than the whole library.
LibrarySource coveredLibrary(
  LibrarySource source, {
  DateTime? since,
  Set<String>? albums,
  Set<String>? sharedAlbums,
}) {
  var picked = albums == null
      ? source
      : SelectedAlbumsSource(_albumSource(source), albums);
  if (sharedAlbums != null && sharedAlbums.isNotEmpty) {
    picked = SharedAlbumsSource(picked, _sharedSource(source), sharedAlbums);
  }
  return since == null ? picked : SinceLibrarySource(picked, since);
}

/// The local ids of the assets of [albums] and of [sharedAlbums] in [source].
Future<Set<String>> assetsOfAlbums(
  LibrarySource source,
  Set<String> albums, {
  Set<String>? sharedAlbums,
}) async => {
  if (albums.isNotEmpty) ...await _albumSource(source).assetsInAlbums(albums),
  if (sharedAlbums != null && sharedAlbums.isNotEmpty)
    ...await assetsOfSharedAlbums(source, sharedAlbums),
};

/// The local ids of the assets of [sharedAlbums] in [source].
Future<Set<String>> assetsOfSharedAlbums(
  LibrarySource source,
  Set<String> sharedAlbums,
) async => {
  await for (final listed in _sharedSource(source).sharedListing(sharedAlbums))
    listed.localId,
};

LibraryAlbumSource _albumSource(LibrarySource source) =>
    source is LibraryAlbumSource
    ? source
    : throw const LibraryAlbumsUnsupported();

SharedAlbumSource _sharedSource(LibrarySource source) =>
    source is SharedAlbumSource
    ? source
    : throw const LibraryAlbumsUnsupported();

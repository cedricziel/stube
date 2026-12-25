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

/// The local ids of the assets of [albums] and of [sharedAlbums] in [source]: what a run may
/// send. A shared album that cannot be read adds nothing, so its items wait.
Future<Set<String>> assetsOfAlbums(
  LibrarySource source,
  Set<String> albums, {
  Set<String>? sharedAlbums,
}) async => {
  if (albums.isNotEmpty) ...await _albumSource(source).assetsInAlbums(albums),
  if (sharedAlbums != null && sharedAlbums.isNotEmpty)
    ...await _sharedAssets(_sharedSource(source), sharedAlbums),
};

/// The local ids of the assets of [sharedAlbums] in [source], for a caller that drops what is
/// not among them. Where they cannot be told (no full access, or the phone answers with no
/// shared album at all) this is [LibraryPlatformFailed], never an empty set.
Future<Set<String>> assetsOfSharedAlbums(
  LibrarySource source,
  Set<String> sharedAlbums,
) async {
  final shared = _sharedSource(source);
  if (await shared.access() != LibraryAccess.full ||
      (await shared.sharedAlbums()).isEmpty) {
    throw const LibraryPlatformFailed('SharedAlbumsUnreadable');
  }
  return _sharedAssets(shared, sharedAlbums);
}

Future<Set<String>> _sharedAssets(
  SharedAlbumSource source,
  Set<String> albumIds,
) async => {
  await for (final listed in source.sharedListing(albumIds)) listed.localId,
};

LibraryAlbumSource _albumSource(LibrarySource source) =>
    source is LibraryAlbumSource
    ? source
    : throw const LibraryAlbumsUnsupported();

SharedAlbumSource _sharedSource(LibrarySource source) =>
    source is SharedAlbumSource
    ? source
    : throw const LibraryAlbumsUnsupported();

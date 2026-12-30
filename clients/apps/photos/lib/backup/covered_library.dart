import 'package:flutter/foundation.dart' show setEquals;

import 'album_library_source.dart';
import 'backup_ledger.dart';
import 'library_source.dart';
import 'shared_album_library_source.dart';
import 'since_library_source.dart';

/// What a backup covers of [source]: the picked [albums] (`null`: all photos), then the ticked
/// [sharedAlbums] ([everySharedAlbum]: all the phone has), from [since] on (`null`: all time). A
/// source that cannot list the albums asked for is [LibraryAlbumsUnsupported] rather than the
/// whole library.
LibrarySource coveredLibrary(
  LibrarySource source, {
  DateTime? since,
  Set<String>? albums,
  Set<String>? sharedAlbums,
  void Function()? onSharedUnlisted,
}) {
  var picked = albums == null
      ? source
      : SelectedAlbumsSource(_albumSource(source), albums);
  final nothingShared =
      sharedAlbums == null ||
      sharedAlbums.isEmpty ||
      (setEquals(sharedAlbums, everySharedAlbum) &&
          source is! SharedAlbumSource);
  if (!nothingShared) {
    picked = SharedAlbumsSource(
      picked,
      _sharedSource(source),
      sharedAlbums,
      onUnlisted: onSharedUnlisted,
    );
  }
  return since == null ? picked : SinceLibrarySource(picked, since);
}

/// Whether a whole listing of what a backup covers would have had the item of [row] if the phone
/// still held it, so that its absence means it is gone. With [sharedUnlisted] a shared album
/// could not be listed, which says nothing about the person's own items.
bool listingWouldHave(
  AssetRow row, {
  required bool includeVideos,
  DateTime? since,
  bool sharedUnlisted = false,
}) =>
    !(sharedUnlisted && row.sharedAlbumIds != null) &&
    (includeVideos ||
        (row.resource != 'video' && row.resource != 'paired_video')) &&
    isOnOrAfter(since, row.takenAt ?? row.modifiedAt);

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

/// The local ids [sharedAlbums] hold now, for dropping items that wait and are gone: empty when
/// the albums are gone or left, and null when that cannot be told (no full access, or a listing
/// that failed), so nothing is dropped.
Future<Set<String>?> assetsStillShared(
  LibrarySource source,
  Set<String> sharedAlbums,
) async {
  if (source is! SharedAlbumSource &&
      setEquals(sharedAlbums, everySharedAlbum)) {
    return const {};
  }
  final shared = _sharedSource(source);
  try {
    if (await shared.access() != LibraryAccess.full) return null;
    return await _sharedAssets(shared, sharedAlbums);
  } on LibraryPlatformFailed {
    return null;
  }
}

Future<Set<String>> _sharedAssets(
  SharedAlbumSource source,
  Set<String> albumIds,
) async => {
  await for (final listed in source.sharedListing(
    await sharedAlbumIds(source, albumIds),
  ))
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

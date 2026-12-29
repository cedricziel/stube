import 'library_source.dart';

/// What [_library] covers, followed by the assets of the ticked shared albums (mobile-apps A37).
/// The library comes first, so a shared item never holds up the person's own.
final class SharedAlbumsSource implements LibraryListingSource {
  /// [_library] and then the assets of [albumIds] in [_shared].
  SharedAlbumsSource(
    this._library,
    this._shared,
    this.albumIds, {
    this.onUnlisted,
  });

  final LibrarySource _library;
  final SharedAlbumSource _shared;

  /// The ticked albums' ids, or [everySharedAlbum]. One that is gone from the phone contributes
  /// nothing.
  final Set<String> albumIds;

  /// Told when an album cannot be listed; the listing then goes on without it. Without this the
  /// failure is the listing's.
  final void Function()? onUnlisted;

  @override
  Future<LibraryAccess> access() => _library.access();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      _library.open(localId, resource);

  @override
  Stream<LibraryListing> listing() async* {
    final own = <String>{};
    await for (final listed in _library.listing()) {
      own.add(listed.localId);
      yield listed;
    }
    if (!await _readable()) return;
    // Every album is listed before the first item goes on, so each one says all it is in: it
    // stays wanted while one of them is ticked.
    final found = <String, LibraryListing>{};
    final albums = <String, Set<String>>{};
    // One album at a time, so one that fails does not hide the others.
    final Set<String> ids;
    try {
      ids = await sharedAlbumIds(_shared, albumIds);
    } on LibraryPlatformFailed {
      final unlisted = onUnlisted;
      if (unlisted == null) rethrow;
      unlisted();
      return;
    }
    for (final albumId in ids) {
      try {
        await for (final listed in _shared.sharedListing({albumId})) {
          if (own.contains(listed.localId)) continue;
          found[listed.localId] = listed;
          (albums[listed.localId] ??= {}).add(albumId);
        }
      } on LibraryPlatformFailed {
        final unlisted = onUnlisted;
        if (unlisted == null) rethrow;
        unlisted();
      }
    }
    for (final listed in found.values) {
      yield listed.asShared(albums[listed.localId]!);
    }
  }

  @override
  Future<LibraryAsset?> named(String localId) => _library.namedById(localId);

  @override
  Stream<LibraryAsset> assets() async* {
    yield* _library.assets();
    if (!await _readable()) return;
    await for (final listed in _shared.sharedListing(
      await sharedAlbumIds(_shared, albumIds),
    )) {
      final asset = await _shared.namedAsset(listed);
      if (asset != null) yield asset;
    }
  }

  Future<bool> _readable() async {
    final granted = await _library.access();
    return granted == LibraryAccess.full || granted == LibraryAccess.limited;
  }
}

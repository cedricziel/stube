import 'library_source.dart';

/// What [_library] covers, followed by the assets of the ticked shared albums (mobile-apps A37).
/// The library comes first, so a shared item never holds up the person's own.
final class SharedAlbumsSource implements LibraryListingSource {
  /// [_library] and then the assets of [albumIds] in [_shared].
  SharedAlbumsSource(this._library, this._shared, this.albumIds);

  final LibrarySource _library;
  final SharedAlbumSource _shared;

  /// The ticked albums' ids. One that is gone from the phone contributes nothing.
  final Set<String> albumIds;

  @override
  Future<LibraryAccess> access() => _library.access();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      _library.open(localId, resource);

  @override
  Stream<LibraryListing> listing() async* {
    yield* _library.listing();
    if (await _readable()) yield* _shared.sharedListing(albumIds);
  }

  @override
  Future<LibraryAsset?> named(String localId) => _library.namedById(localId);

  @override
  Stream<LibraryAsset> assets() async* {
    yield* _library.assets();
    if (!await _readable()) return;
    await for (final listed in _shared.sharedListing(albumIds)) {
      final asset = await _shared.namedAsset(listed);
      if (asset != null) yield asset;
    }
  }

  Future<bool> _readable() async {
    final granted = await _library.access();
    return granted == LibraryAccess.full || granted == LibraryAccess.limited;
  }
}

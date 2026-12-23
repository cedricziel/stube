import 'library_source.dart';

/// The library limited to the albums the person picked (mobile-apps A36): an asset in none of
/// [albumIds] is not scanned, recorded, hashed, staged or sent, because the run never sees it.
/// The order is the library's own, and an asset in several picked albums is there once.
final class SelectedAlbumsSource implements LibraryListingSource {
  /// [source] limited to the assets of [albumIds].
  SelectedAlbumsSource(this._source, this.albumIds);

  final LibraryAlbumSource _source;

  /// The picked albums' ids. One that is gone from the phone contributes nothing.
  final Set<String> albumIds;

  @override
  Future<LibraryAccess> access() => _source.access();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      _source.open(localId, resource);

  @override
  Stream<LibraryListing> listing() async* {
    final members = await _members();
    if (members.isEmpty) return;
    await for (final listed in _source.listing()) {
      if (members.contains(listed.localId)) yield listed;
    }
  }

  @override
  Future<LibraryAsset?> named(String localId) => _source.namedById(localId);

  @override
  Stream<LibraryAsset> assets() async* {
    final members = await _members();
    if (members.isEmpty) return;
    await for (final asset in _source.assets()) {
      if (members.contains(asset.localId)) yield asset;
    }
  }

  // Read on every listing: an album gains photos between runs.
  Future<Set<String>> _members() async {
    final granted = await _source.access();
    if (granted != LibraryAccess.full && granted != LibraryAccess.limited) {
      return const {};
    }
    return _source.assetsInAlbums(albumIds);
  }
}

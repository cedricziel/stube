// Selected albums (mobile-apps 44.1, A36): the library limited to the assets of the albums the
// person picked. The order is the library's own, so it stays newest first, and an asset in two
// albums is there once.
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/album_library_source.dart';
import 'package:photos/backup/library_source.dart';

LibraryAsset _asset(String id) => LibraryAsset(
  localId: id,
  kind: LibraryKind.photo,
  originalName: '$id.jpg',
  modifiedAt: DateTime.utc(2026, 1, 1),
);

final class _Albums implements LibraryAlbumSource {
  _Albums(this.library, this.members, {this.level = LibraryAccess.full});

  final List<LibraryAsset> library;
  final Map<String, List<String>> members;
  final LibraryAccess level;
  int asked = 0;

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable(library);

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  Future<LibraryAsset?> named(String localId) async =>
      library.where((a) => a.localId == localId).firstOrNull;

  @override
  Stream<List<int>> open(String localId, String resource) =>
      const Stream.empty();

  @override
  Future<List<LibraryAlbum>> albums() async => [
    for (final MapEntry(:key, :value) in members.entries)
      LibraryAlbum(id: key, name: key, count: value.length),
  ];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async {
    asked++;
    return {for (final id in albumIds) ...?members[id]};
  }
}

void main() {
  final library = [_asset('d'), _asset('c'), _asset('b'), _asset('a')];
  final albums = {
    'camera': ['c', 'a'],
    'favourites': ['d', 'c'],
    'screenshots': ['b'],
  };

  test('selected_albums_list_each_asset_once_newest_first', () async {
    final source = SelectedAlbumsSource(_Albums(library, albums), {
      'camera',
      'favourites',
    });

    expect(await source.listing().map((a) => a.localId).toList(), [
      'd',
      'c',
      'a',
    ]);
    expect(await source.assets().map((a) => a.localId).toList(), [
      'd',
      'c',
      'a',
    ]);
  });

  test('an_asset_outside_the_selection_is_not_listed', () async {
    final source = SelectedAlbumsSource(_Albums(library, albums), {
      'screenshots',
      'gone',
    });

    expect(await source.listing().map((a) => a.localId).toList(), ['b']);
  });

  test('membership_is_read_again_for_every_listing', () async {
    final platform = _Albums(library, {
      'camera': ['a'],
    });
    final source = SelectedAlbumsSource(platform, {'camera'});
    expect(await source.listing().length, 1);

    platform.members['camera'] = ['a', 'b'];

    expect(await source.listing().length, 2);
  });

  test('without_access_no_album_is_asked_for', () async {
    final platform = _Albums(library, albums, level: LibraryAccess.denied);
    final source = SelectedAlbumsSource(platform, {'camera'});

    expect(await source.listing().toList(), isEmpty);
    expect(platform.asked, 0);
  });
}

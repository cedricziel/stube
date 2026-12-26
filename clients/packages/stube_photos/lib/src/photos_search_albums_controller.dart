import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

/// One row of the Albums group of a search: an album the person may open, with what a search hit
/// does not carry (count, cover, who shared it), read from the album routes.
@immutable
final class PhotosSearchAlbum {
  /// Creates a row.
  const PhotosSearchAlbum({
    required this.summary,
    this.coverAssetId,
    this.sharedBy,
  });

  /// The album as the person's own or shared list names it.
  final PhotosAlbumSummary summary;

  /// The module-local id of the cover photo, when the album has one.
  final String? coverAssetId;

  /// The name of the person who shared it; null for the person's own album, and for a name that
  /// could not be read.
  final String? sharedBy;

  /// The album's module-local UUID.
  String get id => summary.id;

  /// The album's title.
  String get title => summary.title;

  /// How many photos and videos it holds, for the viewer.
  int get count => summary.count;
}

/// The module-local id of an album's cover photo, or null for none or a malformed one.
String? albumCoverAssetId(String? id) {
  const prefix = 'stube:photos:asset:';
  if (id == null || !id.startsWith(prefix)) return null;
  final local = id.substring(prefix.length);
  return _uuid.hasMatch(local) ? local : null;
}

final _uuid = RegExp(
  r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
);

/// The albums a search found, in memory for one screen.
///
/// It is asked with each query the photo search sends and keeps to itself: a failure, a refusal or
/// an offline answer leaves no rows and nothing else, and an answer to an older query never
/// replaces the answer to a newer one. A hit becomes a row only when the person's own or shared
/// album list holds it, so nothing is shown that the person may not see; the lists and the
/// member names are read once and again only for a hit they did not hold.
class PhotosSearchAlbumsController extends ChangeNotifier {
  /// Creates the controller over the album search, the album lists and the member names.
  PhotosSearchAlbumsController({
    required this.search,
    required this.lists,
    required this.names,
  });

  /// Searches albums for a query; the client's `searchAlbums`.
  final Future<List<PhotosAlbumHit>> Function(String query) search;

  /// Reads the person's own and shared albums, every page.
  final Future<List<PhotosAlbumSummary>> Function() lists;

  /// Reads the household members' display names by account id.
  final Future<Map<String, String>> Function() names;

  var _query = '';
  var _rows = const <PhotosSearchAlbum>[];
  var _requests = 0;
  var _loading = false;
  var _disposed = false;
  Map<String, PhotosAlbumSummary>? _known;
  Map<String, String>? _names;

  /// The query the rows, or the request in flight, belong to; empty when none.
  String get query => _query;

  /// The rows, in the server's order. Those of the last query stay while the next one loads.
  List<PhotosSearchAlbum> get rows => _rows;

  /// Whether a request is in flight.
  bool get loading => _loading;

  /// Asks for the albums matching [query]. Completes when its answer was used or dropped; it
  /// never throws.
  Future<void> ask(String query) async {
    if (_disposed) return;
    final trimmed = query.trim();
    if (trimmed.isEmpty) return clear();
    if (trimmed == _query) return;
    final request = ++_requests;
    _query = trimmed;
    _loading = true;
    notifyListeners();
    bool stale() => _disposed || request != _requests;
    List<PhotosSearchAlbum> rows;
    try {
      final hits = await search(trimmed);
      if (stale()) return;
      rows = await _rowsFor(hits, stale);
    } on Object {
      rows = const [];
    }
    if (stale()) return;
    _rows = rows;
    _loading = false;
    notifyListeners();
  }

  /// Asks again for the current query and reads the lists again, after an album changed: the
  /// person left a shared one, or its sharing changed.
  Future<void> refresh() async {
    final query = _query;
    if (_disposed || query.isEmpty) return;
    _known = null;
    _query = '';
    await ask(query);
  }

  /// The query went away: no rows, and an answer on its way is dropped.
  void clear() {
    if (_disposed) return;
    _requests++;
    final changed = _query.isNotEmpty || _rows.isNotEmpty || _loading;
    _query = '';
    _rows = const [];
    _loading = false;
    if (changed) notifyListeners();
  }

  Future<List<PhotosSearchAlbum>> _rowsFor(
    List<PhotosAlbumHit> hits,
    bool Function() stale,
  ) async {
    if (hits.isEmpty) return const [];
    var known = _known;
    if (known == null || hits.any((hit) => !known!.containsKey(hit.albumId))) {
      final read = await lists();
      if (stale()) return const [];
      known = _known = {for (final album in read) album.id: album};
    }
    final found = [for (final hit in hits) ?known[hit.albumId]];
    final names = found.any((album) => album.role != 'owner')
        ? await _memberNames()
        : const <String, String>{};
    if (stale()) return const [];
    return [
      for (final album in found)
        PhotosSearchAlbum(
          summary: album,
          coverAssetId: albumCoverAssetId(album.cover),
          sharedBy: album.role == 'owner' ? null : names[album.owner],
        ),
    ];
  }

  /// Names are read once; a read that failed is tried again by the next query.
  Future<Map<String, String>> _memberNames() async {
    final read = _names;
    if (read != null) return read;
    try {
      return _names = await names();
    } on Object {
      return const {};
    }
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

import 'package:photos/import/album_adder.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/upload.dart';

import 'link_support.dart';

/// A synthetic Photos server for the album step: the library (assets by
/// hash), albums and their members, and the stored answer of every
/// idempotency key, replayed for the same body and refused (422) for another.
final class FakeAlbums implements AlbumAdds, LibraryLookup {
  /// Asset ids by BLAKE3: what `assets/lookup` finds.
  final Map<String, String> library = {};

  /// Assets the caller may not see (hidden, trashed): the add skips them as
  /// `not-found`.
  final Set<String> hidden = {};

  /// Assets in the household's library but not the caller's: skipped as
  /// `forbidden`.
  final Set<String> foreign = {};

  /// Members by album id.
  final Map<String, Set<String>> members = {};

  /// Albums the add answers for with an error status (404, 403, 409).
  final Map<String, int> albumStatus = {};

  /// The caller's own albums, as the list shows them.
  final Map<String, AlbumListing> listings = {
    'album-1': const AlbumListing(id: 'album-1', role: 'owner'),
  };

  /// The list answers 403 / fails.
  bool listDenied = false;
  bool listFails = false;

  /// Runs after the list was read, before the answer is handed back: a test
  /// changes the world while the answer is on its way.
  Future<void> Function()? afterList;

  /// How often the list was read.
  int listReads = 0;

  /// Every call, by name: `list`, `lookup` or `add`.
  final List<String> calls = [];

  /// Every add request, in order.
  final List<({String album, List<String> assets, String key})> adds = [];

  /// How often the library was asked.
  int lookups = 0;

  /// Answers handed out first (not stored).
  final List<AlbumAddResponse> script = [];

  /// The next add is carried out and stored, but its answer is lost.
  bool loseNextAnswer = false;

  /// The library lookup answers 403 / fails.
  bool lookupDenied = false;
  bool lookupFails = false;

  /// Runs inside an add after it was answered, before the answer is handed
  /// back: a test lets another run act while this request is in flight.
  Future<void> Function()? afterAdd;

  /// Runs inside a lookup after it was answered, before the answer is handed
  /// back: a test moves the world on here.
  Future<void> Function()? afterLookup;

  final Map<String, ({String body, AlbumAddResponse response})> _stored = {};

  @override
  Future<List<AlbumListing>> list() async {
    calls.add('list');
    listReads++;
    if (listDenied) throw const RemoteAccessDenied();
    if (listFails) throw const RemoteFailure();
    final answer = listings.values.toList();
    await afterList?.call();
    return answer;
  }

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async {
    calls.add('lookup');
    lookups++;
    if (lookupDenied || lookupFails) {
      await afterLookup?.call();
      throw lookupDenied ? const RemoteAccessDenied() : const RemoteFailure();
    }
    final found = {
      for (final h in blake3)
        if (library.containsKey(h)) h: library[h]!,
    };
    await afterLookup?.call();
    return found;
  }

  @override
  Future<AlbumAddResponse> add(
    String albumId,
    List<String> assetIds, {
    required String idempotencyKey,
    bool Function()? pastDeadline,
  }) async {
    final answer = await _answer(albumId, assetIds, idempotencyKey);
    await afterAdd?.call();
    return answer;
  }

  Future<AlbumAddResponse> _answer(
    String albumId,
    List<String> assetIds,
    String idempotencyKey,
  ) async {
    calls.add('add');
    adds.add((album: albumId, assets: assetIds, key: idempotencyKey));
    if (script.isNotEmpty) return script.removeAt(0);
    final body = '$albumId $assetIds';
    final earlier = _stored[idempotencyKey];
    if (earlier != null) {
      return earlier.body == body
          ? earlier.response
          : AlbumAddRejected(
              UploadServerFailure(
                status: 422,
                problemType: '${problemPrefix}idempotency-key-reused',
              ),
            );
    }
    final status = albumStatus[albumId];
    if (status != null) {
      return AlbumAddRejected(
        UploadServerFailure(
          status: status,
          problemType:
              '$problemPrefix${switch (status) {
                404 => 'not-found',
                409 => 'photos:album-limit',
                _ => 'forbidden',
              }}',
        ),
      );
    }
    final held = members.putIfAbsent(albumId, () => {});
    final added = <String>{};
    final skipped = <String, AlbumSkip>{};
    for (final a in assetIds) {
      if (hidden.contains(a) ||
          !library.containsValue(a) && !foreign.contains(a)) {
        skipped[a] = AlbumSkip.notFound;
      } else if (foreign.contains(a)) {
        skipped[a] = AlbumSkip.forbidden;
      } else if (held.contains(a)) {
        skipped[a] = AlbumSkip.alreadyPresent;
      } else {
        held.add(a);
        added.add(a);
      }
    }
    final response = AlbumAdded(added: added, skipped: skipped);
    _stored[idempotencyKey] = (body: body, response: response);
    if (loseNextAnswer) {
      loseNextAnswer = false;
      return const AlbumAddRejected(UploadFailed(UploadFailureKind.network));
    }
    return response;
  }
}

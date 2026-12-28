import 'dart:math';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_sessions.dart';
import 'household_members_client.dart';
import 'owner_album_contents_client.dart';

/// What is new in one album: a few of its pictures and who added them.
final class NewPhotos {
  /// Creates the news of one album.
  const NewPhotos({required this.pictures, this.from});

  /// Up to five thumbnails, as the album lists the pictures.
  final List<Uint8List> pictures;

  /// The one person who added them; null for several people, an unknown one or when not all
  /// new pictures were read.
  final String? from;
}

/// Reads the pictures that are new in the album [albumId] from the album's own list, so it
/// shows nothing the album would not; with [neverOpened] all of them are new. It reads on,
/// for ten pages at most, until it has five of the [count] new ones. Null when those pages
/// list none that can be drawn. Reading does not mark anything seen.
Future<NewPhotos?> readNewPhotos({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession) onAuthenticationFailure,
  required String albumId,
  required bool neverOpened,
  required int count,
}) async {
  final album = OwnerAlbumContentsClient(
    session: session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: onAuthenticationFailure,
  );
  // New pictures can lie anywhere: an album may run oldest first, and old ones can be added.
  final fresh = <PhotosTimelineBucketItem>[];
  final cursors = <String>{};
  String? cursor;
  for (var read = 0; read < 10; read++) {
    if (!isCurrent()) return null;
    final page = await album.listAlbumAssets(
      albumId: albumId,
      cursor: cursor,
      limit: 100,
    );
    fresh.addAll(
      page.items.where((item) => neverOpened || (item.new_ ?? false)),
    );
    cursor = page.nextCursor;
    if (fresh.length >= min(5, count)) break;
    // A server that repeats a cursor would never end.
    if (cursor == null || !cursors.add(cursor)) break;
  }
  final pictures = <Uint8List>[];
  for (final item in fresh.take(5)) {
    try {
      final bytes = BytesBuilder(copy: false);
      await (await album.getAssetThumbnail(
        assetId: item.id,
        variant: 'thumb',
        version: item.thumbV,
      )).forEach(bytes.add);
      pictures.add(bytes.takeBytes());
    } on Object {
      // A picture that cannot be read is left out.
    }
  }
  if (pictures.isEmpty) return null;
  final adders = {for (final item in fresh) item.addedBy};
  String? from;
  // A sender is certain only when no new picture was left unread.
  if (fresh.length >= count && adders.length == 1 && adders.single != null) {
    try {
      final members = await HouseholdMembersClient(
        session: session,
        httpClient: httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ).listMembers();
      for (final member in members) {
        if (member.id == adders.single) from = member.displayName;
      }
    } on Object {
      // The card names nobody then.
    }
  }
  return NewPhotos(pictures: pictures, from: from);
}

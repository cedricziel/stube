import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_sessions.dart';
import 'owner_album_contents_client.dart';

/// Account-bound reads for the online Photos Library.
///
/// Each call is tied to the active account session and refresh generation at
/// the time it starts. The shared account-session client owns token refresh,
/// authenticated transport, and guarded thumbnail stream delivery.
class PhotosLibraryClient {
  /// Creates a Library client for one account session.
  PhotosLibraryClient({
    required AccountSession session,
    required http.Client httpClient,
    required bool Function() isCurrent,
    required this.refreshGeneration,
    this.onReauthenticationRequired,
  }) : _client = OwnerAlbumContentsClient(
         session: session,
         httpClient: httpClient,
         isCurrent: isCurrent,
         onAuthenticationFailure: (_) async {},
         endSessionOnAuthenticationFailure: false,
         onReauthenticationRequired: onReauthenticationRequired,
       );

  final OwnerAlbumContentsClient _client;

  /// Returns the active account's current Library refresh generation.
  final int Function() refreshGeneration;

  /// Called when this account needs to reauthenticate for Library access.
  final Future<void> Function(AccountSession session)?
  onReauthenticationRequired;

  /// Reads the current server-provided month index.
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    String? view,
    String? kind,
  }) {
    final generation = refreshGeneration();
    return _client.listTimelineBuckets(
      view: view,
      kind: kind,
      isFresh: () => refreshGeneration() == generation,
    );
  }

  /// Reads the server-provided contents for [key].
  Future<PhotosTimelineBucketContents> getTimelineBucket({
    required String key,
    String? view,
    String? kind,
  }) {
    final generation = refreshGeneration();
    return _client.getTimelineBucket(
      key: key,
      view: view,
      kind: kind,
      isFresh: () => refreshGeneration() == generation,
    );
  }

  /// Opens a `thumb` stream using the item's server-provided [thumbV].
  ///
  /// A [transfer] lets the caller cancel this call and wait until none of its
  /// HTTP work remains open.
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String thumbV,
    ThumbnailTransfer? transfer,
    bool Function()? canSendRequest,
  }) {
    final generation = refreshGeneration();
    return _client.getAssetThumbnail(
      assetId: assetId,
      variant: 'thumb',
      version: thumbV,
      isFresh: () => refreshGeneration() == generation,
      transfer: transfer,
      canSendRequest: canSendRequest,
    );
  }
}

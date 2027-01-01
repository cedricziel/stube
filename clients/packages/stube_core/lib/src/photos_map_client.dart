import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Where the photos in the account's library were taken, on a map of the world.
final class PhotosMapClient {
  /// Creates a client bound to one account session.
  const PhotosMapClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account that asks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  PhotosApi get _api => PhotosApi(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: httpClient,
      auth: AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    ),
  );

  /// Whether the server has the map and shows it to the account.
  Future<bool> isOffered() async {
    try {
      // The smallest question there is: nobody looks at the answer.
      await clusters(bbox: '0,0,0.001,0.001', zoom: 0);
      return true;
    } on StubeProblem catch (problem) {
      if (problem.status == 403 || problem.status == 404) return false;
      rethrow;
    }
  }

  /// The photos in [bbox] (`west,south,east,north` in degrees), those taken close together as
  /// one cluster, the biggest first. One step of [zoom] halves what is close.
  Future<List<PhotosMapCluster>> clusters({
    required String bbox,
    required int zoom,
  }) async => (await _api.listMapClusters(bbox: bbox, zoom: zoom)).clusters;

  /// The map itself, as GeoJSON with the features `land`, `lakes`, `borders` and `places`.
  Future<Uint8List> basemap() async {
    final bytes = BytesBuilder(copy: false);
    await (await _api.getMapBasemap()).forEach(bytes.add);
    return bytes.takeBytes();
  }
}

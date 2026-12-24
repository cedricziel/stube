import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

final _albumId = RegExp(
  r'^stube:photos:album:([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$',
);

/// The shared albums of people who left the household, for one of its owners.
final class LeftBehindAlbumsClient {
  /// Creates a client bound to one account session.
  const LeftBehindAlbumsClient({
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

  /// All of them. Anyone but a household owner gets a [StubeProblem] with status 403.
  Future<List<PhotosLeftBehindAlbum>> list() =>
      _api.listLeftBehindAlbumsAll().toList();

  /// Ends the album [id] for everyone who sees it. No photo is deleted.
  Future<void> delete(String id) async {
    final local = _albumId.firstMatch(id)?.group(1);
    if (local == null) throw FormatException('Not a Photos album id', id);
    await _api.deleteLeftBehindAlbum(id: local);
  }
}

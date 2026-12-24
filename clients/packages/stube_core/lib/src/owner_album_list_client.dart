import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Authenticated access to the signed-in account's album lists.
class OwnerAlbumListClient {
  /// Creates an owner-list client bound to one account session.
  const OwnerAlbumListClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account and server whose albums can be read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session is still active in its app.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Reads one page of the account's own albums, or with [shared] of those others share with it,
  /// refreshing once through the API client.
  Future<PhotosAlbumPage> listAlbums({
    String? cursor,
    int? limit,
    bool shared = false,
  }) async {
    if (!isCurrent()) throw StateError('account session is no longer active');
    final String? token;
    try {
      token = await session.tokens.accessTokenFor();
    } on Object {
      if (!isCurrent()) throw StateError('account session is no longer active');
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    if (token == null) {
      final revoked = session.tokens.serverConfirmedRevocation;
      if (revoked && isCurrent()) {
        await onAuthenticationFailure(session);
      }
      throw revoked
          ? const StubeProblem(
              type: 'urn:stube:problem:unauthenticated',
              title: 'Sign in required',
              status: 401,
            )
          : const StubeProblem(
              type: 'urn:stube:problem:session-refresh-unavailable',
              title: 'Could not refresh the account session',
              status: 503,
            );
    }
    if (!isCurrent()) throw StateError('account session is no longer active');
    return PhotosApi(
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: httpClient,
        auth: AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ),
    ).listAlbums(
      filter: shared ? 'shared' : 'owned',
      cursor: cursor,
      limit: limit,
    );
  }
}

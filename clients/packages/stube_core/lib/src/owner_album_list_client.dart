import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_sessions.dart';

const _sessionRefreshUnavailable = StubeProblem(
  type: 'urn:stube:problem:session-refresh-unavailable',
  title: 'Could not refresh the account session',
  status: 503,
);

/// Authenticated access to the signed-in account's owner album list.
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

  /// Reads one owner-only page, refreshing once through the API client.
  Future<PhotosAlbumPage> listAlbums({String? cursor, int? limit}) async {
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
      throw _sessionRefreshUnavailable;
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
        auth: _AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ),
    ).listAlbums(filter: 'owned', cursor: cursor, limit: limit);
  }
}

class _AccountSessionAuthHandler implements AuthHandler {
  const _AccountSessionAuthHandler(
    this.session, {
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  final AccountSession session;
  final bool Function() isCurrent;
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  @override
  String? get accessToken => isCurrent() ? session.tokens.accessToken : null;

  @override
  Future<String?> refresh() async {
    if (!isCurrent()) return null;
    final String? token;
    try {
      token = await session.tokens.refresh();
    } on Object {
      if (!isCurrent()) return null;
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        return null;
      }
      throw _sessionRefreshUnavailable;
    }
    if (token == null) {
      if (!isCurrent()) return null;
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        return null;
      }
      throw const StubeProblem(
        type: 'urn:stube:problem:auth-refresh-unavailable',
        title: 'Could not refresh the account session',
        status: 503,
      );
    }
    return isCurrent() ? token : null;
  }

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {
    if (isCurrent()) await onAuthenticationFailure(session);
  }
}

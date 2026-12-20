import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// The asset lookup (`POST /api/photos/v1/assets/lookup`) of one signed-in account session: one
/// request over the account's own server with the session's own access token, and only while
/// [forSession]'s `isCurrent` says this exact session is the run's.
///
/// It carries the request and says what the server answered; reading the answer is the
/// caller's. A status other than `401` comes back as the response. A `401 unauthenticated`
/// refreshes the session's token once, and since the body was streamed it is not sent again:
/// the problem is thrown ([StubeProblem]) and a second `401` ends the account through
/// `onAuthenticationFailure`, as for every other request of the session. A request without a
/// well formed bearer token (none, blank, padded, control or non-ASCII, which are never
/// trimmed into another credential) is never handed to the transport.
final class PhotosLookupClient {
  PhotosLookupClient._(this._client);

  /// A lookup for [session]: its requests go to the account's own server with its token over
  /// [httpClient], and none is sent once [isCurrent] says this session is no longer the active
  /// one. [onAuthenticationFailure] ends the account after the server confirmed it no longer
  /// accepts it.
  factory PhotosLookupClient.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
  }) => PhotosLookupClient._(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: _NeverAnonymous(httpClient),
      auth: _BearerOnly(
        AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ),
    ),
  );

  static const _path = '/api/photos/v1/assets/lookup';

  final StubeClient _client;

  /// Sends [body], the JSON of a lookup, once. [abortTrigger] aborts the request in flight when
  /// it completes.
  Future<http.Response> lookup(List<int> body, {Future<void>? abortTrigger}) =>
      _client.send(
        'POST',
        _path,
        headers: const {
          'content-type': 'application/json',
          'accept': 'application/json',
        },
        body: Stream.value(body),
        contentLength: body.length,
        abortTrigger: abortTrigger,
      );
}

// The session's credential only when it can be sent exactly as it is held.
final class _BearerOnly implements AuthHandler {
  const _BearerOnly(this._inner);

  final AuthHandler _inner;

  @override
  String? get accessToken => _bearer(_inner.accessToken);

  @override
  Future<String?> refresh() async => _bearer(await _inner.refresh());

  @override
  Future<void> startStepUp() => _inner.startStepUp();

  @override
  Future<void> signOut() => _inner.signOut();
}

String? _bearer(String? token) =>
    token != null && _bearerToken.hasMatch(token) ? token : null;

final _bearerToken = RegExp(r'^[\x21-\x7e]+$');
final _bearerHeader = RegExp(r'^Bearer [\x21-\x7e]+$');

// A request that carries no well formed bearer token is never handed to the transport.
final class _NeverAnonymous extends http.BaseClient {
  _NeverAnonymous(this._inner);

  final http.Client _inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final authorization = request.headers['authorization'];
    if (authorization == null || !_bearerHeader.hasMatch(authorization)) {
      throw http.ClientException('no credentials');
    }
    return _inner.send(request);
  }
}

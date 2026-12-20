import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import '../account_sessions.dart';
import 'wire.dart';

/// How one cancel of a server upload ended.
enum UploadCancelKind {
  /// `204`: the upload was open and is cancelled.
  cancelled,

  /// The exact `404 urn:stube:problem:not-found`: the server has no open upload of this account
  /// under that id (unknown, finished, already cancelled, expired or someone else's, which it
  /// does not tell apart). Nothing of the account is left open there.
  notOpen,

  /// Any other answer: a status, and the problem type when the server named one.
  refused,

  /// Not sent: the session is no longer the current one.
  stale,

  /// Not sent: the session holds no usable access token (none, or one that is blank, padded or
  /// not made of visible ASCII, which is never trimmed into another credential).
  noToken,

  /// The request failed before an answer (network, timeout, a transport fault).
  failed,
}

/// What a cancel of a server upload says: a [kind] and, for an answer, only the status, a
/// well-formed problem type and a numeric `Retry-After`. It never holds a response body, a
/// header, a URL, a token or the text of an exception.
final class UploadCancelResult {
  const UploadCancelResult._(
    this.kind, {
    this.status,
    this.problemType,
    this.retryAfter,
  });

  /// How the cancel ended.
  final UploadCancelKind kind;

  /// The HTTP status of an answer.
  final int? status;

  /// The problem type of an error answer, when it is a Stube problem URN.
  final String? problemType;

  /// How long the server asked to wait, at most a day.
  final Duration? retryAfter;

  /// Whether nothing of the account stays open under that upload: it was cancelled, or the
  /// server holds no open upload of the account under that id.
  bool get done =>
      kind == UploadCancelKind.cancelled || kind == UploadCancelKind.notOpen;

  @override
  String toString() =>
      'UploadCancelResult(${kind.name}${status == null ? '' : ', $status'})';
}

/// The `DELETE /api/v1/uploads/{id}` of one signed-in account, over the account's own server
/// and token (`stube-blobs` `upload.rs` `cancel`).
///
/// It sends exactly one request per [cancel]: no redirect is followed, nothing is retried
/// (not a `409`, not a dropped connection), no `Idempotency-Key` is added, and a refused token
/// is never refreshed: the call is the end of a run (a cancel or a sign-out), so it neither
/// rotates the account's tokens nor ends its session. It sends only while [isCurrent] says
/// this exact session is the run's and only with the session's own access token; without
/// either it sends nothing, and a request without a bearer token cannot be made.
///
/// The server cancels only an `open` upload of the caller (account and household); an upload
/// that finished, and every file or blob it produced, is never touched. A second cancel finds
/// nothing open and answers `404`, which is [UploadCancelKind.notOpen].
final class UploadCanceller {
  UploadCanceller._(this._client, this._session, this._isCurrent);

  /// A canceller for [session], sending only while [isCurrent] holds.
  factory UploadCanceller.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
  }) => UploadCanceller._(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: _NeverAnonymous(httpClient),
      auth: _NoRefresh(session, isCurrent),
    ),
    session,
    isCurrent,
  );

  static const _notFound = 'urn:stube:problem:not-found';
  static final _problemType = RegExp(
    r'^urn:stube:problem:[a-z0-9:._-]{1,120}$',
  );

  final StubeClient _client;
  final AccountSession _session;
  final bool Function() _isCurrent;

  /// Cancels the upload at [uploadPath], the route the server gave it (`/api/v1/uploads/`
  /// and a lower case UUID); anything else is an [ArgumentError] and nothing is sent.
  Future<UploadCancelResult> cancel(String uploadPath) async {
    if (!isUploadRoute(uploadPath)) {
      throw ArgumentError('not an upload route');
    }
    if (!_isCurrent()) {
      return const UploadCancelResult._(UploadCancelKind.stale);
    }
    if (!_isBearerToken(_session.tokens.accessToken)) {
      return const UploadCancelResult._(UploadCancelKind.noToken);
    }
    final http.Response response;
    try {
      response = await _client.send('DELETE', uploadPath);
    } on StubeProblem catch (problem) {
      return _refused(problem.status, problem.type, problem.retryAfter);
    } on Object {
      return const UploadCancelResult._(UploadCancelKind.failed);
    }
    if (response.statusCode == 204) {
      return const UploadCancelResult._(
        UploadCancelKind.cancelled,
        status: 204,
      );
    }
    final problem = StubeProblem.fromResponse(response);
    if (response.statusCode == 404 && problem.type == _notFound) {
      return const UploadCancelResult._(
        UploadCancelKind.notOpen,
        status: 404,
        problemType: _notFound,
      );
    }
    return _refused(response.statusCode, problem.type, problem.retryAfter);
  }

  static UploadCancelResult _refused(
    int status,
    String type,
    Duration? retryAfter,
  ) => UploadCancelResult._(
    UploadCancelKind.refused,
    status: status,
    problemType: _problemType.hasMatch(type) ? type : null,
    retryAfter:
        retryAfter == null ||
            retryAfter.isNegative ||
            retryAfter > const Duration(days: 1)
        ? null
        : retryAfter,
  );
}

// The token while the run's session is current, never a new one: a refused token ends the
// call, it is neither refreshed nor is the account signed out.
final class _NoRefresh implements AuthHandler {
  const _NoRefresh(this._session, this._isCurrent);

  final AccountSession _session;
  final bool Function() _isCurrent;

  @override
  String? get accessToken {
    if (!_isCurrent()) return null;
    final token = _session.tokens.accessToken;
    return _isBearerToken(token) ? token : null;
  }

  @override
  Future<String?> refresh() async => null;

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {}
}

// A credential that can be sent as `Authorization: Bearer <token>` exactly as it is held: one or
// more visible ASCII characters. Blank, whitespace, padded, control and non-ASCII tokens are
// refused, never trimmed into a different credential (the manager stores any string it is
// given, and a CR or LF in a header value would split it).
bool _isBearerToken(String? token) =>
    token != null && _bearerToken.hasMatch(token);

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

  @override
  void close() => _inner.close();
}

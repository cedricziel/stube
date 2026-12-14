import 'package:stube_api/stube_api.dart';

import 'account_sessions.dart';

/// A temporary OAuth or token-storage failure that leaves the session intact.
const sessionRefreshUnavailable = StubeProblem(
  type: 'urn:stube:problem:session-refresh-unavailable',
  title: 'Could not refresh the account session',
  status: 503,
);

/// The API runtime's auth bridge for one exact signed-in account session.
class AccountSessionAuthHandler implements AuthHandler {
  /// Creates an auth bridge guarded by the supplied session-current check.
  const AccountSessionAuthHandler(
    this.session, {
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.isFresh,
  });

  /// Session whose credentials are used for requests.
  final AccountSession session;

  /// Returns true only while this exact session remains selected.
  final bool Function() isCurrent;

  /// Ends the matching account session after confirmed authentication failure.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Whether this request's captured generation is still current.
  final bool Function()? isFresh;

  bool get _requestIsCurrent => isCurrent() && (isFresh == null || isFresh!());

  @override
  String? get accessToken =>
      _requestIsCurrent ? session.tokens.accessToken : null;

  @override
  Future<String?> refresh() async {
    if (!_requestIsCurrent) return null;
    final String? token;
    try {
      token = await session.tokens.refresh();
    } on Object {
      if (!_requestIsCurrent) return null;
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        return null;
      }
      throw sessionRefreshUnavailable;
    }
    if (token == null) {
      if (!_requestIsCurrent) return null;
      if (session.tokens.serverConfirmedRevocation) {
        await onAuthenticationFailure(session);
        return null;
      }
      throw sessionRefreshUnavailable;
    }
    return _requestIsCurrent ? token : null;
  }

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {
    if (_requestIsCurrent) await onAuthenticationFailure(session);
  }
}

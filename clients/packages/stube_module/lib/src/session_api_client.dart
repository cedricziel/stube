import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';

/// The client a native module's `ctx.api` is; apps name it through this package.
export 'package:stube_api/stube_api.dart' show StubeClient;

/// An API client for [session]'s household that stops being current with it.
///
/// Requests carry the session's bearer token, a 401 refreshes it once, and a revoked sign-in ends
/// the account through [onAuthenticationFailure], as every other request of the session does. A
/// request that starts once [isCurrent] is false, or after the token moved to another household,
/// sends no token.
StubeClient sessionApiClient(
  AccountSession session, {
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
}) {
  final household = session.tokens.household;
  return StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      // An ended sign-in names no household any more, and still has to be reported.
      isCurrent: () =>
          isCurrent() &&
          (session.tokens.household == household ||
              session.tokens.serverConfirmedRevocation),
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
}

/// What the server says about the token that made the request (`GET /api/v1/me/session`).
final class MySession {
  /// Creates the reading.
  const MySession({
    required this.kind,
    required this.accountId,
    required this.householdId,
    required this.role,
    required this.scopes,
  });

  /// `user` or `link`.
  final String kind;

  /// The account the token belongs to.
  final String accountId;

  /// The household the token is bound to.
  final String householdId;

  /// The role in that household: `owner`, `admin` or `member`.
  final String role;

  /// The scopes the token carries.
  final List<String> scopes;
}

/// Reads [MySession] through [client].
///
/// A problem (403 for a token without `core:read`, 401 after one refresh) reaches the caller as a
/// [StubeProblem]. A reply that names no account, household, role or scopes is a
/// [FormatException]: it proves nothing about the session, so nothing is taken from it.
Future<MySession> readMySession(StubeClient client) =>
    client.get<MySession>('/api/v1/me/session', decode: _mySession);

MySession _mySession(Object? json) {
  if (json is Map<String, Object?>) {
    final account = json['account_id'];
    final household = json['household_id'];
    final role = json['role'];
    final scopes = json['scopes'];
    final kind = json['kind'];
    if (account is String &&
        household is String &&
        role is String &&
        kind is String &&
        scopes is List<Object?> &&
        scopes.every((s) => s is String)) {
      return MySession(
        kind: kind,
        accountId: account,
        householdId: household,
        role: role,
        scopes: [for (final s in scopes) s! as String],
      );
    }
  }
  throw const FormatException('Invalid session');
}

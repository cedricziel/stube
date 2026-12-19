import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Reads the households the signed-in account belongs to (`GET /api/v1/me/households`).
///
/// Exactly one entry has `current` set: the household the account's token is bound to.
class MyHouseholdsClient {
  /// Creates a client bound to one account session.
  const MyHouseholdsClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account and server whose memberships are read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Every household of the account, following the cursor to the last page.
  ///
  /// A token without `core:read` (403) and every other server answer reach the caller as a
  /// [StubeProblem].
  Future<List<MyHousehold>> listHouseholds() => CoreApi(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: httpClient,
      auth: AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    ),
  ).listMyHouseholdsAll().toList();
}

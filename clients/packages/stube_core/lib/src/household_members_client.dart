import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Reads who is in the household (`GET /api/v1/household/members`), and who was.
///
/// Modules name people by account id only, so this is where a client takes their names from.
final class HouseholdMembersClient {
  /// Creates a client bound to one account session.
  const HouseholdMembersClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account whose household is read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Everyone in the household, guests included.
  ///
  /// An answer that is not a list of members is a [FormatException].
  Future<List<HouseholdMember>> listMembers() async {
    try {
      return (await _api.listHouseholdMembers()).items;
    } on TypeError {
      throw const FormatException('Unexpected member list');
    }
  }

  /// Everyone who left the household or was removed from it. Anyone but a household owner gets a
  /// [StubeProblem] with status 403.
  Future<List<FormerHouseholdMember>> listFormerMembers() =>
      _api.listFormerHouseholdMembersAll().toList();

  CoreApi get _api => CoreApi(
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
}

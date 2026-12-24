import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// One person in the household, as every other person in it sees them.
typedef HouseholdMember = ({String id, String displayName, String role});

/// Reads who is in the household (`GET /api/v1/household/members`).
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
  /// The API document gives this route no response type, so the answer is read here; one that is
  /// not a list of members is a [FormatException].
  Future<List<HouseholdMember>> listMembers() =>
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: httpClient,
        auth: AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ).get<List<HouseholdMember>>(
        '/api/v1/household/members',
        decode: (json) => switch (json) {
          {'items': final List<Object?> items} => [
            for (final item in items)
              switch (item) {
                {
                  'id': final String id,
                  'display_name': final String displayName,
                  'role': final String role,
                } =>
                  (id: id, displayName: displayName, role: role),
                _ => throw const FormatException('Unexpected member'),
              },
          ],
          _ => throw const FormatException('Unexpected member list'),
        },
      );
}

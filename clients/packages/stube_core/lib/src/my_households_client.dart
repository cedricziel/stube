import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// A restore of the server from a backup taken at [backupTakenAt].
typedef ServerRestore = ({String id, DateTime backupTakenAt});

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
  Future<List<MyHousehold>> listHouseholds() =>
      CoreApi(_client()).listMyHouseholdsAll().toList();

  /// The restores of the server, oldest first; every household lists the same ones. Empty if
  /// it never was restored, and `null` from a server that does not say. A list that cannot be
  /// read is a [FormatException]: it must not pass for no restore.
  Future<List<ServerRestore>?> listRestores() async {
    final body = await _client().get<Object?>('/api/v1/me/households');
    if (body case {'items': [final Map<String, Object?> first, ...]}
        when first.containsKey('restores')) {
      return switch (first['restores']) {
        null => const [],
        final List<Object?> restores => [
          for (final restore in restores) _restore(restore),
        ],
        _ => throw const FormatException('restores'),
      };
    }
    return null;
  }

  static ServerRestore _restore(Object? json) {
    if (json case {
      'id': final String id,
      'backup_taken_at': final String taken,
    }) {
      return (id: id, backupTakenAt: DateTime.parse(taken).toUtc());
    }
    throw const FormatException('restores');
  }

  StubeClient _client() => StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
}

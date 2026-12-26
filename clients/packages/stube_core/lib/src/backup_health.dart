import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Reads the server's backup report for the signed-in instance administrator.
///
/// Returns null when this session is no longer current or the account does not
/// administer the instance. The report endpoint checks access again.
Future<BackupReport?> readBackupHealth({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession) onAuthenticationFailure,
}) async {
  final client = StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
  final me = await client.get<Object?>('/api/v1/me');
  if (!isCurrent() || me is! Map || me['instance_admin'] != true) return null;
  final report = await CoreApi(client).getBackupStatus();
  return isCurrent() ? report : null;
}

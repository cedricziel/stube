import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Reads one ranked page across the current household's search sources.
Future<SearchResponse> searchHousehold({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession) onAuthenticationFailure,
  required String query,
  String? cursor,
}) => CoreApi(
  StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  ),
).search(query: query, cursor: cursor);

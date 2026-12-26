import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// Account-wide browser sessions and app grants, without credentials.
final class MySessionsClient {
  /// Uses the selected account's authenticated transport.
  MySessionsClient({
    required AccountSession session,
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession) onAuthenticationFailure,
  }) : _client = StubeClient(
         baseUrl: session.server.origin,
         httpClient: httpClient,
         auth: AccountSessionAuthHandler(
           session,
           isCurrent: isCurrent,
           onAuthenticationFailure: onAuthenticationFailure,
         ),
       );

  final StubeClient _client;

  /// Identity returns a single page. The generated list method discards its body.
  Future<List<DeviceSession>> list() async {
    final body = await _client.get<Object?>('/api/v1/me/sessions');
    if (body case {'items': final List<Object?> items, 'next_cursor': null}) {
      return items.map(DeviceSession._parse).toList();
    }
    throw const FormatException('Unexpected session list');
  }

  /// Ends another sign-in. This phone has its own local cleanup flow.
  Future<void> end(DeviceSession other) {
    if (other.current) throw StateError('Current session');
    return CoreApi(_client).endMySession(id: other._id);
  }
}

/// One sign-in as reported by identity.
final class DeviceSession {
  DeviceSession._parse(Object? item) {
    if (item
        case {
          'id': final String id,
          'client': final String name,
          'current': final bool here,
          'created_at': final String created,
          'last_used_at': final String? last,
          'household': final String? home,
          'ip': final String? address,
        }
        when _uuid.hasMatch(id)) {
      _id = id;
      client = name;
      current = here;
      createdAt = DateTime.parse(created);
      lastUsedAt = last == null ? null : DateTime.parse(last);
      household = home;
      ip = address;
      return;
    }
    throw const FormatException('Unexpected session');
  }

  static final _uuid = RegExp(r'^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$');
  late final String _id;

  /// Browser or app name.
  late final String client;

  /// Whether this sign-in made the request.
  late final bool current;

  /// Time the session began.
  late final DateTime createdAt;

  /// Most recent use, if known.
  late final DateTime? lastUsedAt;

  /// Household name for a bound grant.
  late final String? household;

  /// Address for a browser session, if known.
  late final String? ip;
}

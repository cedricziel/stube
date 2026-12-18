import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';

/// The household every [EventSession] belongs to.
const eventHousehold = 'stube:core:household:0190a';

/// A signed-in synthetic account whose access tokens carry an `hh` claim.
class EventSession {
  EventSession._(this.session, this._temp, this._http);

  final AccountSession session;
  final Directory _temp;
  final http.Client _http;

  var _household = eventHousehold;

  /// How many times the token endpoint was asked.
  int refreshes = 0;

  /// The scope the session's events belong to.
  HouseholdScope get scope => HouseholdScope(
    server: session.server.origin,
    account: session.record.accountId,
    household: eventHousehold,
  );

  /// The access token a refresh number [n] issues.
  static String token(int n, {String household = eventHousehold}) =>
      'e30.${base64Url.encode(utf8.encode(jsonEncode({'hh': household, 'n': n}))).replaceAll('=', '')}.sig';

  /// Signs in on [origin]; the token endpoint answers with [refresh] (or with a fresh token).
  static Future<EventSession> open({
    String origin = 'https://events.example.test',
    http.Response Function(int n)? refresh,
  }) async {
    late final EventSession self;
    final temp = await Directory.systemTemp.createTemp('event-stream');
    final client = MockClient((request) async {
      final n = ++self.refreshes;
      final requested = request.bodyFields['household'];
      if (requested != null) self._household = requested;
      return refresh?.call(n) ??
          http.Response(
            jsonEncode({
              'access_token': token(n, household: self._household),
              'refresh_token': 'refresh-$n',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
    });
    final server = Server(
      origin: Uri.parse(origin),
      info: ServerInfo(name: 'Events', version: '1', modules: const {}),
    );
    const accountId = 'stube:identity:account:events';
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: accountId,
      server: server.origin,
      tokenEndpoint: server.origin.resolve('/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: client,
      clock: () => DateTime(2026),
      leeway: Duration.zero,
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token(0),
        refreshToken: 'refresh-0',
        expiresAt: DateTime(2026).add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(subject: accountId, sessionId: 'session-1'),
      server: server.origin,
    );
    self = EventSession._(
      AccountSession(
        record: AccountRecord(server: server.origin, accountId: accountId),
        server: server,
        tokens: tokens,
      ),
      temp,
      client,
    );
    return self;
  }

  Future<void> dispose() async {
    _http.close();
    await _temp.delete(recursive: true);
  }
}

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

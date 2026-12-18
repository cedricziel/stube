import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';

/// A signed-in synthetic account over in-memory secrets, for the Photos search tests.
class SearchSession {
  SearchSession._(this.session, this._temp, this._token);

  /// The signed-in session; its access token is `active-token`.
  final AccountSession session;
  final Directory _temp;
  final http.Client _token;

  /// The (origin, account) this session is.
  DiscoveryIdentity get identity => DiscoveryIdentity(
    origin: session.server.origin,
    accountKey: session.record.accountKey,
  );

  /// Signs in `stube:identity:account:[accountId]` on [origin]. A token request answers [refresh].
  static Future<SearchSession> open({
    String origin = 'https://photos.example.test',
    String accountId = 'stube:identity:account:photos',
    http.Response Function() refresh = _refused,
    List<String> storedSourceTypes = const [],
  }) async {
    final temp = await Directory.systemTemp.createTemp('photos-search');
    final token = MockClient((_) async => refresh());
    final server = Server(
      origin: Uri.parse(origin),
      info: ServerInfo(
        name: 'Photos',
        version: '1',
        modules: const {},
        searchSourceTypes: storedSourceTypes,
      ),
    );
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: accountId,
      server: server.origin,
      tokenEndpoint: server.origin.resolve('/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: token,
      clock: () => DateTime(2026),
      leeway: Duration.zero,
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime(2026).add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: accountId, sessionId: 'session-1'),
      server: server.origin,
    );
    final session = AccountSession(
      record: AccountRecord(server: server.origin, accountId: accountId),
      server: server,
      tokens: tokens,
    );
    return SearchSession._(session, temp, token);
  }

  /// Answers a refresh with a fresh token set.
  static http.Response refreshed() => http.Response(
    jsonEncode({
      'access_token': 'refreshed-token',
      'refresh_token': 'rotated-token',
      'expires_in': 3600,
    }),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _refused() => http.Response('{}', 500);

  Future<void> dispose() async {
    _token.close();
    await _temp.delete(recursive: true);
  }
}

/// A snapshot in which the current round `succeeded` for [identity] with [capabilities].
DiscoverySnapshot confirmedSnapshot(
  DiscoveryIdentity identity, {
  Map<String, Map<String, Object?>> capabilities = const {
    'search': {
      'source_types': ['photos/asset'],
    },
  },
  int generation = 7,
}) => DiscoverySnapshot(
  identity: identity,
  generation: generation,
  status: DiscoveryStatus.succeeded,
  confirmation: DiscoveryConfirmation(identity, generation),
  capabilities: capabilities,
);

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

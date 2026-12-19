import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

const home = 'https://home.example.org';
const account = 'stube:identity:account:alex';

/// An unsigned access token with the household claim the server mints.
String accessFor(String household) {
  String part(Map<String, Object?> json) =>
      base64Url.encode(utf8.encode(jsonEncode(json))).replaceAll('=', '');
  return 'e30.${part({'sub': account, 'hh': household})}.sig';
}

class _Secrets implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// A signed-in [AccountSession] bound to [household].
Future<AccountSession> signedInSession(
  WidgetTester tester,
  Directory locks, {
  required String household,
}) async {
  final server = Server(
    origin: Uri.parse(home),
    info: ServerInfo(name: 'Home', version: '0.1.0', modules: const {}),
    metadata: OpenIdMetadata(
      issuer: Uri.parse(home),
      authorizationEndpoint: Uri.parse('$home/oauth/authorize'),
      tokenEndpoint: Uri.parse('$home/oauth/token'),
      jwksUri: Uri.parse('$home/.well-known/jwks.json'),
    ),
  );
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: account,
    secrets: _Secrets(),
    httpClient: http.Client(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessFor(household),
        refreshToken: 'refresh',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['core:read'],
      ),
      SignedInAccount(
        subject: account,
        sessionId: 'session-1',
        household: household,
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(server: Uri.parse(home), accountId: account),
    server: server,
    tokens: tokens,
  );
}

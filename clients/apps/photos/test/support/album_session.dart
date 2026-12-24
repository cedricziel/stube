import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';

import 'app_fixture.dart';

/// The session of the account [accountId], bound to [household] when one is given. With [revoked]
/// the server refuses to refresh it.
Future<AccountSession> albumSession(
  WidgetTester tester, {
  required String accountId,
  required Directory locks,
  String? household,
  bool revoked = false,
}) async {
  final server = serverAt('https://home.example.org');
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: accountId,
    secrets: FakeSecrets(),
    httpClient: MockClient(
      (_) async => revoked
          ? http.Response('{"error":"invalid_grant"}', 400)
          : http.Response('{}', 500),
    ),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: 'refresh',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: accountId,
        sessionId: 'session',
        household: household,
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: server.origin,
      accountId: accountId,
      name: 'Bea',
    ),
    server: server,
    tokens: tokens,
  );
}

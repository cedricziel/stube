import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'app_fixture.dart';

/// A signed-in synthetic [AccountSession] whose tokens live under [locks].
Future<AccountSession> librarySession(
  WidgetTester tester,
  Directory locks, {
  String account = subject,
  http.Client? tokenClient,
}) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: account,
    secrets: FakeSecrets(),
    httpClient: tokenClient ?? silentNetwork(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: account,
        sessionId: 'synthetic-session-$account',
        household: 'stube:identity:household:h1',
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: account,
      name: 'Synthetic $account',
    ),
    server: server,
    tokens: tokens,
  );
}

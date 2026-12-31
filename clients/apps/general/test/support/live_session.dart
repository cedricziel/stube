import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'fixture.dart';

/// Takes over the Hub session that `scripts/live-server.py` made for [person].
Future<({Server server, AccountSessions sessions, AccountSession session})>
adoptLiveSession({
  required String origin,
  required Map<String, dynamic> person,
  required http.Client client,
  required Phone phone,
}) async {
  final base = Uri.parse(origin);
  Future<Map<String, dynamic>> document(String path) async {
    final response = await client.get(base.resolve(path));
    expect(response.statusCode, 200, reason: path);
    return jsonDecode(response.body) as Map<String, dynamic>;
  }

  final server = Server(
    origin: base,
    info: ServerInfo.fromJson(await document('/.well-known/stube')),
    metadata: OpenIdMetadata.validated(
      await document('/.well-known/openid-configuration'),
      expectedIssuer: base,
    ),
  );
  final hub = (person['hub'] as Map).cast<String, dynamic>();
  final session = (person['session'] as Map).cast<String, dynamic>();
  await phone.accounts.create(recursive: true);
  final sessions = AccountSessions(
    base: phone.accounts,
    secrets: phone.secrets,
    hooks: const AccountSignOutHooks.none(),
    httpClient: client,
  );
  final result = await sessions.adopt(
    server,
    SignInSucceeded(
      tokens: TokenSet(
        accessToken: hub['access_token'] as String,
        refreshToken: hub['refresh_token'] as String,
        expiresAt: DateTime.now().add(
          Duration(seconds: hub['expires_in'] as int? ?? 3600),
        ),
        scopes: (hub['scope'] as String).split(' '),
      ),
      account: SignedInAccount(
        subject: session['account_id'] as String,
        sessionId: '',
        name: session['display_name'] as String?,
        household: session['household_id'] as String?,
      ),
    ),
  );
  expect(result, isA<SessionAdopted>(), reason: 'adopt the live Hub session');
  return (
    server: server,
    sessions: sessions,
    session: (result as SessionAdopted).session,
  );
}

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

class _Browser implements BrowserAuthenticator {
  Uri? opened;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    opened = authorizationUrl;
    return null;
  }
}

void main() {
  const origin = 'https://home.example.org';
  final server = Server(
    origin: Uri.parse(origin),
    info: ServerInfo(
      name: 'Home',
      version: '0.1.0',
      modules: {
        for (final id in ['files', 'music', 'photos'])
          id: ModuleInfo(id: id, version: '0.1.0', apiBase: '/api/$id/v1'),
      },
    ),
    metadata: OpenIdMetadata(
      issuer: Uri.parse(origin),
      authorizationEndpoint: Uri.parse('$origin/oauth/authorize'),
      tokenEndpoint: Uri.parse('$origin/oauth/token'),
      jwksUri: Uri.parse('$origin/.well-known/jwks.json'),
    ),
  );

  Future<Uri?> openBrowserFor(WidgetTester tester, OAuthApp app) async {
    final browser = _Browser();
    final client = MockClient((_) async => http.Response('', 404));
    final flow = SignInFlow(generation: () => 0, hold: (_) {}, log: (_) {});
    addTearDown(flow.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SignInPanel(
            server: server,
            title: 'Sign in',
            app: app,
            sessions: AccountSessions(
              base: Directory.systemTemp,
              secrets: _NoSecrets(),
              hooks: const AccountSignOutHooks.none(),
              httpClient: client,
            ),
            browser: browser,
            httpClient: client,
            flow: flow,
            onSignedIn: (_) {},
          ),
        ),
      ),
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await tester.pump();
    return browser.opened;
  }

  testWidgets('sign_in_asks_for_the_apps_own_callback_and_modules', (
    tester,
  ) async {
    final opened = await openBrowserFor(
      tester,
      const OAuthApp(
        redirect: 'dev.stube.general.auth:/oauth/callback',
        modules: ['files', 'music'],
      ),
    );

    expect(
      opened!.queryParameters['redirect_uri'],
      'dev.stube.general.auth:/oauth/callback',
    );
    final scopes = opened.queryParameters['scope']!.split(' ');
    expect(scopes, containsAll(['files:read', 'music:read']));
    expect(scopes, isNot(contains('photos:read')));
    expect(scopes, isNot(contains('instance:admin')));
  });
}

class _NoSecrets implements SecretStore {
  @override
  Future<String?> read(String key) async => null;

  @override
  Future<void> write(String key, String value) async {}

  @override
  Future<void> delete(String key) async {}
}

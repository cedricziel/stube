import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';

void main() {
  late Phone phone;
  late FakeBrowser browser;
  late FakeServer server;
  late JsonWebKey key;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    phone = await Phone.create();
    browser = FakeBrowser();
    server = FakeServer(key)..browser = browser;
  });

  tearDown(() => phone.dispose());

  Future<void> connect(WidgetTester tester) async {
    platform(TargetPlatform.android);
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    await settle(tester);
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await settle(
      tester,
      done: () => find.text('Sign in').evaluate().isNotEmpty,
    );
  }

  testWidgets('connect_then_sign_in_opens_the_signed_in_page', (tester) async {
    await connect(tester);
    expect(find.text('Connected to https://home.example.org'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () => find.text('Signed in as Alex').evaluate().isNotEmpty,
    );

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(phone.secrets.values.values, contains(refreshToken));
    expect(phone.accountsFile.existsSync(), isTrue);
  });

  testWidgets('the_sign_in_asks_for_the_general_callback', (tester) async {
    await connect(tester);

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () => find.text('Signed in as Alex').evaluate().isNotEmpty,
    );

    final request = browser.opened.single;
    expect(request.queryParameters['redirect_uri'], callback);
    final scopes = request.queryParameters['scope']!.split(' ');
    expect(scopes, containsAll(['files:read', 'photos:read']));
    expect(
      scopes,
      isNot(contains('music:read')),
      reason: 'the server lacks it',
    );
    expect(scopes, isNot(contains('instance:admin')));
  });

  testWidgets('a_sign_in_that_cannot_be_kept_shows_why_and_keeps_nothing', (
    tester,
  ) async {
    await connect(tester);
    phone.secrets.failWrites = true;

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () => find.textContaining("Couldn't").evaluate().isNotEmpty,
    );

    expect(find.textContaining("Couldn't"), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Sign in'), findsOneWidget);
    expect(find.text('Signed in as Alex'), findsNothing);
    expect(phone.secrets.values, isEmpty);
    expect(phone.accountsFile.existsSync(), isFalse);
  });

  testWidgets('closing_the_browser_says_so_and_saves_nothing', (tester) async {
    await connect(tester);
    browser.answer = FakeBrowser.close;

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await settle(
      tester,
      done: () => find.textContaining("didn't complete").evaluate().isNotEmpty,
    );

    expect(find.textContaining("didn't complete"), findsOneWidget);
    expect(phone.secrets.values, isEmpty);
    expect(phone.accountsFile.existsSync(), isFalse);
  });
}

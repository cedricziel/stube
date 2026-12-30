// The Account button of the signed-in screen while a switch is still being saved: a tap that
// reached it then did nothing and left a button that looked usable. The button is off while the
// screen is busy, and opens the menu once it is not.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-account-button');
  });

  tearDown(() async {
    await locks.delete(recursive: true);
  });

  Future<AccountSession> session_(
    WidgetTester tester, {
    String account = subject,
    String token = accessToken,
    FakeSecrets? secrets,
    http.Client? tokenClient,
    DateTime? expiresAt,
    DateTime Function()? clock,
  }) async {
    final server = serverAt(home);
    final tokenClock = clock ?? DateTime.now;
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: account,
      secrets: secrets ?? FakeSecrets(),
      httpClient:
          tokenClient ?? MockClient((_) async => http.Response('{}', 500)),
      tokenEndpoint: server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      clock: tokenClock,
    );
    await tester.runAsync(
      () => tokens.adopt(
        TokenSet(
          accessToken: token,
          refreshToken: 'refresh-$account',
          expiresAt: expiresAt ?? tokenClock().add(const Duration(hours: 1)),
          scopes: const ['photos:read'],
        ),
        SignedInAccount(
          subject: account,
          sessionId: 'session-$account',
          household: 'stube:identity:household:home',
        ),
        server: server.origin,
      ),
    );
    return AccountSession(
      record: AccountRecord(
        server: Uri.parse(home),
        accountId: account,
        name: account == subject ? 'Alex' : 'Sam',
      ),
      server: server,
      tokens: tokens,
    );
  }

  final picker = find.byKey(const ValueKey<String>('photos-settings'));
  final accountButton = find.ancestor(
    of: find.byTooltip(RegExp(r'^(Account|Konto)$')),
    matching: find.byType(IconButton),
  );

  Widget screen(
    AccountSession session,
    http.Client client, {
    required bool busy,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: SignedInScreen(
      session: session,
      httpClient: client,
      isSessionActive: (_) => true,
      onAuthenticationFailure: (_) async {},
      busy: busy,
      accountChoices: [
        (
          accountKey: session.record.accountKey,
          label: 'Alex on home',
          name: 'Alex',
          email: null,
          address: 'home',
          explanation: null,
          onSelected: () {},
        ),
      ],
      libraryContentBuilder: (_) => const Text('Timeline'),
    ),
  );

  testWidgets(
    'the_account_button_is_off_while_a_switch_is_saved_and_opens_the_menu_after',
    (tester) async {
      final client = MockClient((_) async => http.Response('{}', 500));
      addTearDown(client.close);
      final session = await session_(tester);
      await tester.pumpWidget(screen(session, client, busy: true));

      expect(
        tester.widget<IconButton>(accountButton).onPressed,
        isNull,
        reason: 'a tap now would do nothing, so the button says so',
      );
      await tester.tap(accountButton, warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(picker, findsNothing);

      await tester.pumpWidget(screen(session, client, busy: false));
      expect(tester.widget<IconButton>(accountButton).onPressed, isNotNull);
      await tester.tap(accountButton);
      await tester.pumpAndSettle();
      expect(picker, findsOneWidget);
    },
  );

  testWidgets(
    'an_open_menu_stays_when_the_screen_is_rebuilt_with_the_same_choices',
    (tester) async {
      final client = MockClient((_) async => http.Response('{}', 500));
      addTearDown(client.close);
      final session = await session_(tester);
      await tester.pumpWidget(screen(session, client, busy: false));
      await tester.tap(accountButton);
      await tester.pumpAndSettle();
      expect(picker, findsOneWidget);

      await tester.pumpWidget(screen(session, client, busy: false));
      await tester.pumpAndSettle();

      expect(picker, findsOneWidget);
    },
  );

  testWidgets('Settings is in German, its imports too', (tester) async {
    final client = MockClient((_) async => http.Response('{}', 500));
    addTearDown(client.close);
    final session = await session_(tester);
    final offered = ValueNotifier(true);
    final recovery = ValueNotifier<AccountSession?>(session);
    addTearDown(offered.dispose);
    addTearDown(recovery.dispose);
    await tester.pumpWidget(
      StubeLanguageScope(
        language: StubeLanguage.german,
        child: MaterialApp(
          theme: StubeTheme.light(),
          home: SignedInScreen(
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            importsOffered: (_) => offered,
            onImports: (_) {},
            recoveryOffered: recovery,
            onRecoverImports: (_) {},
            libraryContentBuilder: (_) => const Text('Timeline'),
          ),
        ),
      ),
    );
    await tester.tap(accountButton);
    await tester.pumpAndSettle();

    expect(find.widgetWithText(ListTile, 'Geteilte Fotos'), findsOneWidget);
    expect(
      find.widgetWithText(ListTile, 'Unfertige Importe entfernen'),
      findsOneWidget,
    );
  });
}

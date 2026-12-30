import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart' show StubeFilterField;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';

/// [home] as a screen spells it.
const shownHome = 'home.example.org';

/// [home] in the saved list; the address field's hint spells it the same.
final savedHome = find.widgetWithText(ListTile, shownHome);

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
    await passWelcome(tester);
    expect(find.text('Saved servers'), findsNothing);
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await settleOrFail(
      tester,
      done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
      what: 'the sign-in page',
    );
  }

  Future<void> changeAddress(WidgetTester tester) async {
    await tester.tap(find.text('Use a different address'));
    await tester.pumpAndSettle();
  }

  Future<void> openSavedList(WidgetTester tester) async {
    await connect(tester);
    for (final host in ['work.example.org', 'lake.example.org']) {
      await changeAddress(tester);
      await tester.enterText(find.byType(TextField), host);
      await tester.pump();
      await tester.tap(find.text('Connect'));
      await settleOrFail(
        tester,
        done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
        what: 'the sign-in page',
      );
    }
    await changeAddress(tester);
    await tester.enterText(find.byType(TextField), 'draft.example.org');
    await tester.tap(find.text('Saved servers'));
    await tester.pumpAndSettle();
  }

  final filter = find.descendant(
    of: find.byType(StubeFilterField),
    matching: find.byType(TextField),
  );

  testWidgets('filter_saved_servers_before_connect', (tester) async {
    await openSavedList(tester);
    final requests = server.paths.length;
    await tester.enterText(filter, '  WoRK ');
    await tester.pumpAndSettle();
    expect(savedHome, findsNothing);
    expect(find.byTooltip('Copy $shownHome'), findsNothing);
    const work = 'https://work.example.org';
    expect(find.byTooltip('Copy work.example.org'), findsOneWidget);
    await tester.tap(find.text('work.example.org'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      work,
    );
    expect(server.paths, hasLength(requests));
    expect(browser.opened, isEmpty);
  });

  testWidgets('escape_from_copy_restores_saved_servers', (tester) async {
    await openSavedList(tester);
    await tester.enterText(filter, 'work');
    await tester.pumpAndSettle();
    final copy = find.byTooltip('Copy work.example.org');
    final button = Focus.of(tester.element(copy));
    button.requestFocus();
    await tester.pumpAndSettle();
    expect(button.hasPrimaryFocus, isTrue);
    expect(savedHome, findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(savedHome, findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(filter, findsNothing);
    expect(browser.opened, isEmpty);
  });

  testWidgets('dismiss_filtered_servers_preserves_draft', (tester) async {
    await openSavedList(tester);
    await tester.enterText(filter, 'unknown');
    await tester.pumpAndSettle();
    expect(find.text('No matching servers'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(savedHome, findsOneWidget);
    await tester.enterText(filter, 'lake');
    await tester.pump();
    await tester.tap(find.byTooltip('Clear server filter'));
    await tester.pumpAndSettle();
    expect(savedHome, findsOneWidget);
    await tester.enterText(filter, 'lake');
    await tester.pump();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      'draft.example.org',
    );
    await tester.tap(find.text('Saved servers'));
    await tester.pumpAndSettle();
    expect(savedHome, findsOneWidget);
  });

  testWidgets('saved_server_waits_for_connect', (tester) async {
    await connect(tester);
    await changeAddress(tester);
    await tester.enterText(find.byType(TextField), 'work.example.org');
    await tester.pump();
    await tester.tap(find.text('Connect'));
    await settleOrFail(
      tester,
      done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
      what: 'the sign-in page',
    );
    await changeAddress(tester);
    final requests = server.paths.length;
    await tester.tap(find.text('Saved servers'));
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(ListTile),
        matching: find.text('work.example.org'),
      ),
      findsOneWidget,
    );
    await tester.tap(savedHome);
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      home,
    );
    expect(server.paths, hasLength(requests));
    expect(browser.opened, isEmpty);
    expect(phone.secrets.values, isEmpty);
    await tester.tap(find.text('Connect'));
    await settle(tester, done: () => find.text('Found').evaluate().isNotEmpty);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(browser.opened, isEmpty);
  });

  for (final refused in [false, true]) {
    testWidgets(
      refused
          ? 'copy_saved_server_refused_keeps_draft'
          : 'copy_saved_server_keeps_draft',
      (tester) async {
        await connect(tester);
        await changeAddress(tester);
        final requests = server.paths.length;
        const draft = 'work.example.org';
        await tester.enterText(find.byType(TextField), draft);
        final calls = <MethodCall>[];
        final messenger = tester.binding.defaultBinaryMessenger;
        messenger.setMockMethodCallHandler(SystemChannels.platform, (
          call,
        ) async {
          if (call.method.startsWith('Clipboard.')) {
            calls.add(call);
            if (refused) throw PlatformException(code: 'refused');
          }
          return null;
        });
        addTearDown(
          () =>
              messenger.setMockMethodCallHandler(SystemChannels.platform, null),
        );
        await tester.tap(find.text('Saved servers'));
        await tester.pumpAndSettle();
        expect(calls, isEmpty);
        await tester.tap(find.byTooltip('Copy $shownHome'));
        await tester.pumpAndSettle();
        expect(calls.single.method, 'Clipboard.setData');
        expect(calls.single.arguments, {'text': home});
        expect(
          find.text(
            refused
                ? "Couldn't copy the server address."
                : 'Server address copied',
          ),
          findsOneWidget,
        );
        expect(savedHome, findsNothing);
        expect(
          tester.widget<TextField>(find.byType(TextField)).controller!.text,
          draft,
        );
        expect(server.paths, hasLength(requests));
        expect(browser.opened, isEmpty);
      },
    );
  }

  testWidgets('dismiss_saved_servers_keeps_the_draft', (tester) async {
    await connect(tester);
    await changeAddress(tester);
    final requests = server.paths.length;
    await tester.enterText(find.byType(TextField), 'http://unsafe.example.org');
    await tester.pump();
    await tester.tap(find.text('Saved servers'));
    await tester.pumpAndSettle();
    expect(savedHome, findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('http://unsafe.example.org'), findsOneWidget);
    await tester.tap(find.text('Connect'));
    await tester.pumpAndSettle();
    expect(find.textContaining('not secure'), findsOneWidget);
    expect(server.paths, hasLength(requests));
    expect(browser.opened, isEmpty);
  });

  testWidgets('connect_then_sign_in_opens_the_signed_in_page', (tester) async {
    await connect(tester);
    expect(find.text('home.example.org'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in with browser'));
    await settle(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
    );
    await leaveHome(tester);

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(phone.secrets.values.values, contains(refreshToken));
    expect(phone.accountsFile.existsSync(), isTrue);
  });

  testWidgets('the_sign_in_asks_for_the_general_callback', (tester) async {
    await connect(tester);

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in with browser'));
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

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in with browser'));
    await settle(
      tester,
      done: () => find.textContaining("Couldn't").evaluate().isNotEmpty,
    );

    expect(find.textContaining("Couldn't"), findsOneWidget);
    expect(
      find.widgetWithText(FilledButton, 'Sign in with browser'),
      findsOneWidget,
    );
    expect(find.text('Signed in as Alex'), findsNothing);
    expect(phone.secrets.values, isEmpty);
    expect(phone.accountsFile.existsSync(), isFalse);
  });

  testWidgets('closing_the_browser_says_so_and_saves_nothing', (tester) async {
    await connect(tester);
    browser.answer = FakeBrowser.close;

    await tester.tap(find.widgetWithText(FilledButton, 'Sign in with browser'));
    await settle(
      tester,
      done: () => find.textContaining("didn't complete").evaluate().isNotEmpty,
    );

    expect(find.textContaining("didn't complete"), findsOneWidget);
    expect(phone.secrets.values, isEmpty);
    expect(phone.accountsFile.existsSync(), isFalse);
  });
}

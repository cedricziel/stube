import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/home/home_page.dart';
import 'package:general/main.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';

/// The whole path a person takes, from the app's real root: connect, sign in, reach a module the
/// app cannot host yet in the platform browser, find every enabled module in Settings, and see
/// the actions follow the server's list. Only the server, the sign-in browser and the platform
/// browser launcher are fakes.
void main() {
  late Phone phone;
  late FakeBrowser signInBrowser;
  late FakeServer server;
  late JsonWebKey key;
  late List<Uri> launched;
  late FakeCookieStore cookies;
  late bool Function(Uri url) launcherAccepts;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    phone = await Phone.create();
    signInBrowser = FakeBrowser();
    server = FakeServer(key)
      ..browser = signInBrowser
      ..modules = [
        module('photos', name: 'Photos', icon: 'photos'),
        module('files', name: 'Files'),
        module('music', name: 'Music', icon: 'music'),
        module('backups', nav: false),
        module('notes', name: 'Notes', enabled: false),
      ];
    launched = [];
    cookies = FakeCookieStore();
    launcherAccepts = (_) => true;
  });

  tearDown(() => phone.dispose());

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  /// With [settles] false the caller waits itself, as for a sign-out over real files.
  Future<void> backgroundAndBack(
    WidgetTester tester, {
    bool settles = true,
  }) async {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    if (settles) await tester.pumpAndSettle();
  }

  /// Starts the real app on a phone with no account, connects to the server and signs in.
  Future<void> connectAndSignIn(WidgetTester tester) async {
    platform(TargetPlatform.android);
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: signInBrowser,
        webviewCookies: cookies,
        openInBrowser: (url) async {
          launched.add(url);
          return launcherAccepts(url);
        },
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    await passWelcome(tester);
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await settleOrFail(
      tester,
      done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
      what: 'the sign-in page',
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in with browser'));
    await settle(
      tester,
      done: () =>
          find.byType(NavigationBar).evaluate().isNotEmpty ||
          find.byType(StubeProblemView).evaluate().isNotEmpty,
    );
    await leaveHome(tester);
  }

  Future<void> openModulesFromSettings(WidgetTester tester) async {
    await chooseSettings(tester);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Modules'));
    await tester.pumpAndSettle();
  }

  Finder openButton(String name) =>
      find.bySemanticsLabel('Open $name in browser');

  testWidgets('connect_sign_in_then_open_files_in_the_browser', (tester) async {
    await connectAndSignIn(tester);

    // Files is first by name, so its page is the first thing the person sees.
    expect(
      find.text('This app opens here in a later release of General.'),
      findsNothing,
    );
    expect(find.text('Home'), findsWidgets);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(find.textContaining('different household'), findsOneWidget);
    expect(find.text('Browser · Version 0.1.0'), findsNothing);
    expect(find.text('https://home.example.org/app/files'), findsNothing);

    await tester.tap(openButton('Files'));
    await tester.pump();

    expect(launched, [Uri.parse('https://home.example.org/app/files')]);
    expect(launched.single.hasQuery, isFalse);
    expect(launched.single.hasFragment, isFalse);
    expect(launched.single.userInfo, isEmpty);
    for (final secret in [accessToken, refreshToken]) {
      expect('${launched.single}', isNot(contains(secret)));
    }
    expect(
      signInBrowser.opened,
      hasLength(1),
      reason: 'the sign-in browser is not used to open a module',
    );
    expect(
      server.moduleAuthorizations.single,
      startsWith('Bearer '),
      reason: 'the list is read through the account, not through the browser',
    );
  });

  testWidgets('each_destination_opens_its_own_module', (tester) async {
    await connectAndSignIn(tester);

    await tester.tap(inBar('Music'));
    await tester.pumpAndSettle();
    await tester.tap(openButton('Music'));
    await tester.pump();

    expect(launched, [Uri.parse('https://home.example.org/app/music')]);
    expect(
      find.text('https://home.example.org/app/files'),
      findsNothing,
      reason: 'only the selected module is shown',
    );
  });

  testWidgets('settings_opens_the_modules_index_with_every_enabled_module', (
    tester,
  ) async {
    await connectAndSignIn(tester);

    await openModulesFromSettings(tester);

    expect(find.byType(AppBar), findsOneWidget);
    for (final name in ['Files', 'Music', 'Photos', 'backups']) {
      expect(find.text(name), findsOneWidget, reason: name);
    }
    expect(
      find.text('notes'),
      findsNothing,
      reason: 'a module that is off is not listed',
    );
    expect(
      find.text('https://home.example.org/app/backups'),
      findsOneWidget,
      reason: 'an enabled module with no navigation entry is in the index',
    );
    expect(
      inBar('backups'),
      findsNothing,
      reason: 'it was never a destination',
    );
    expect(
      find.text('Browser · Version 0.1.0'),
      findsWidgets,
      reason: 'version and mode live in Settings → Modules',
    );

    await tester.ensureVisible(openButton('Photos'));
    await tester.pumpAndSettle();
    await tester.tap(openButton('Photos'));
    await tester.pump();
    expect(launched, [Uri.parse('https://home.example.org/app/photos')]);

    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(server.moduleAuthorizations, hasLength(1), reason: 'one list');
  });

  testWidgets('refresh_apps_updates_rows_and_tabs_once', (tester) async {
    await connectAndSignIn(tester);
    await openModulesFromSettings(tester);
    final before = server.moduleAuthorizations.length;
    final gate = Completer<void>();
    server.modulesDelay = gate.future;
    server.modules = [module('notes', name: 'Notes')];
    final refresh = find.byTooltip('Refresh apps');
    await tester.tap(refresh);
    await tester.tap(refresh);
    await tester.pump();
    expect(server.moduleAuthorizations, hasLength(before + 1));
    expect(find.bySemanticsLabel('Refreshing apps'), findsOneWidget);
    expect(openButton('Files'), findsOneWidget);
    gate.complete();
    await tester.pumpAndSettle();
    expect(openButton('Files'), findsNothing);
    expect(openButton('Notes'), findsOneWidget);
    expect(refresh, findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(inBar('Notes'), findsOneWidget);
    expect(inBar('Files'), findsNothing);
  });

  testWidgets('refresh_apps_recovers_from_an_empty_list', (tester) async {
    server.modules = [];
    await connectAndSignIn(tester);
    await tester.tap(find.text('Modules'));
    await tester.pumpAndSettle();
    server.modules = [module('files', name: 'Files')];
    await tester.tap(find.byTooltip('Refresh apps'));
    await tester.pumpAndSettle();
    expect(openButton('Files'), findsOneWidget);
  });

  testWidgets('refresh_apps_denied_closes_the_index', (tester) async {
    await connectAndSignIn(tester);
    await openModulesFromSettings(tester);
    server.modulesStatus = 403;
    await tester.tap(find.byTooltip('Refresh apps'));
    await tester.pumpAndSettle();
    expect(find.text('Modules'), findsNothing);
    expect(openButton('Files'), findsNothing);
    expect(find.text('Sign in again'), findsOneWidget);
  });

  testWidgets('a_turned_off_module_loses_its_page_and_its_row_on_refresh', (
    tester,
  ) async {
    await connectAndSignIn(tester);
    launcherAccepts = (_) => false;
    await tester.tap(inBar('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Photos').last);
    await tester.pumpAndSettle();
    await tester.tap(openButton('Photos'));
    await tester.pump();
    expect(find.text("Photos couldn't be opened in the browser."), findsOne);

    server.modules = [
      module('photos', name: 'Photos', enabled: false),
      module('files', name: 'Files'),
      module('music', name: 'Music', icon: 'music'),
      module('backups', nav: false),
    ];
    await backgroundAndBack(tester);

    expect(inBar('Photos'), findsNothing);
    expect(find.text('Photos was turned off'), findsOneWidget);
    expect(openButton('Photos'), findsNothing);
    expect(find.textContaining("couldn't be opened"), findsNothing);
    await leaveHome(tester);
    expect(openButton('Files'), findsOneWidget, reason: 'Home took its place');

    await openModulesFromSettings(tester);
    expect(find.bySemanticsLabel('Turn on Photos'), findsOneWidget);
    expect(openButton('Photos'), findsNothing);
    expect(openButton('Music'), findsOneWidget);

    // The module comes back with a new list: a fresh row, not the old failure.
    server.modules = [module('photos', name: 'Photos', icon: 'photos')];
    await backgroundAndBack(tester);
    expect(openButton('Photos'), findsOneWidget);
    expect(find.textContaining("couldn't be opened"), findsNothing);
    expect(openButton('Music'), findsNothing);
  });

  testWidgets(
    'a_denied_module_list_leaves_no_open_action_and_sign_in_again_restores_it',
    (tester) async {
      await connectAndSignIn(tester);
      await openModulesFromSettings(tester);
      expect(openButton('Files'), findsOneWidget);

      server.modulesStatus = 403;
      await backgroundAndBack(tester);

      expect(find.byType(StubeProblemView), findsOneWidget);
      expect(find.text('Modules'), findsNothing, reason: 'the index is closed');
      expect(openButton('Files'), findsNothing);
      expect(find.text('Open in browser'), findsNothing);
      expect(find.text('https://home.example.org/app/files'), findsNothing);
      expect(launched, isEmpty);

      server.modulesStatus = 200;
      server.modules = [module('files', name: 'Files')];
      await tester.tap(find.text('Sign in again'));
      await settle(
        tester,
        done: () =>
            find.widgetWithText(FilledButton, 'Sign in').evaluate().isNotEmpty,
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
      await settle(
        tester,
        done: () => find.byType(HomePage).evaluate().isNotEmpty,
      );
      await leaveHome(tester);

      await tester.tap(openButton('Files'));
      await tester.pump();
      expect(launched, [Uri.parse('https://home.example.org/app/files')]);
      expect(
        openButton('Music'),
        findsNothing,
        reason: 'the list is the new one',
      );
    },
  );

  testWidgets('a_failed_refresh_keeps_the_actions_and_retry_repeats_the_open', (
    tester,
  ) async {
    await connectAndSignIn(tester);
    await openModulesFromSettings(tester);

    server.modulesStatus = 503;
    await backgroundAndBack(tester);

    expect(find.text("Couldn't refresh your apps."), findsOneWidget);
    expect(openButton('Files'), findsOneWidget, reason: 'the last good list');

    var attempts = 0;
    launcherAccepts = (_) => ++attempts > 1;
    await tester.tap(openButton('Files'));
    await tester.pump();
    expect(find.text("Files couldn't be opened in the browser."), findsOne);

    await tester.tap(find.bySemanticsLabel('Try again with Files'));
    await tester.pump();

    expect(find.textContaining("couldn't be opened"), findsNothing);
    expect(launched, [
      Uri.parse('https://home.example.org/app/files'),
      Uri.parse('https://home.example.org/app/files'),
    ]);

    server.modulesStatus = 200;
    server.modules = [module('notes', name: 'Notes')];
    await tester.tap(find.byTooltip('Refresh apps'));
    await tester.pumpAndSettle();
    expect(openButton('Notes'), findsOneWidget);
    expect(openButton('Files'), findsNothing);
  });

  testWidgets('a_first_list_that_cannot_load_offers_retry_then_the_actions', (
    tester,
  ) async {
    server.modulesStatus = 503;
    await connectAndSignIn(tester);

    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.text('Open in browser'), findsNothing);

    server.modulesStatus = 200;
    await tester.tap(find.text('Retry'));
    await settleOrFail(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);

    expect(openButton('Files'), findsOneWidget);
  });

  testWidgets(
    'a_revoked_sign_in_closes_the_modules_screen_and_asks_to_sign_in',
    (tester) async {
      await connectAndSignIn(tester);
      await openModulesFromSettings(tester);
      expect(openButton('Files'), findsOneWidget);

      server
        ..modulesStatus = 401
        ..signInEnded = true;
      await backgroundAndBack(tester, settles: false);
      await settleOrFail(
        tester,
        done: () => find.text('Modules').evaluate().isEmpty,
        what: 'the sign-out',
      );

      expect(find.text('Modules'), findsNothing);
      expect(find.text('Open in browser'), findsNothing);
      expect(find.byType(AppBar), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('signing_out_leaves_no_module_action_behind', (tester) async {
    await connectAndSignIn(tester);
    await openModulesFromSettings(tester);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(
      tester,
      done: () => find
          .widgetWithText(FilledButton, 'Sign in with browser')
          .evaluate()
          .isNotEmpty,
    );

    expect(find.text('Open in browser'), findsNothing);
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.text('Modules'), findsNothing);
    expect(cookies.clears, 1, reason: 'the web session ends with the account');
  });

  testWidgets('a_web_session_that_cannot_be_cleared_is_named_after_sign_out', (
    tester,
  ) async {
    cookies.failures = 2;
    await connectAndSignIn(tester);
    await chooseSettings(tester);
    await tester.pumpAndSettle();

    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(
      tester,
      done: () => find
          .widgetWithText(FilledButton, 'Sign in with browser')
          .evaluate()
          .isNotEmpty,
    );

    expect(find.byType(NavigationBar), findsNothing);
    expect(find.textContaining("Web sign-in data couldn't"), findsOneWidget);
  });
}

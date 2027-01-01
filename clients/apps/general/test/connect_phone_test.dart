import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/connect_phone_page.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/texts/devices_texts.dart';
import 'package:general/texts/devices_texts_de.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/refusing_client.dart';
import 'support/webview_platform.dart';

const secret = 'stube_app_SECRET';

const apple = TargetPlatformVariant({TargetPlatform.iOS, TargetPlatform.macOS});

/// From the button in the hosted Calendar to a phone that can sign in, through the real shell,
/// bridge and step-up with a synthetic server.
void main() {
  late JsonWebKey key;
  late Phone phone;
  late HouseholdServer server;
  late FakeBrowser browser;
  late AccountSession session;
  late AccountSessions sessions;
  late HostWebViewPlatform platform;
  late HostPageAssets assets;
  late List<String?> copied;
  late RefusingClient refusing;
  var signedOut = 0;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    phone = await Phone.create();
    browser = FakeBrowser();
    server = HouseholdServer()
      ..key = key
      ..browser = browser
      ..modules[homeId] = [
        navModule('calendar', 'Calendar', german: 'Kalender'),
      ]
      ..extraManifestModules.add({
        'id': 'calendar',
        'version': '0.1.0',
        'authorized': true,
        'surface': {
          'nav': {'name': 'Calendar', 'icon': 'calendar'},
          'routes': ['/calendar'],
          'open_with': <Object>[],
          'share_targets': <Object>[],
        },
        'bundle': {
          'entry': '/ui/modules/calendar/index.js',
          'css': <String>[],
          'contract': '^1',
          'runtime': 'shared',
          'windows': {'multi': false},
          'backgrounds': <Object>[],
          'accepts': <String>[],
        },
        'content_reads': <String>[],
      });
    server.appPasswords.addAll([
      appPassword(
        '1',
        'Kitchen phone',
        'calendar',
        used: '2026-12-20T09:30:00Z',
      ),
      appPassword('2', 'Spare phone', 'calendar'),
      appPassword('3', 'Address phone', 'contacts'),
      appPassword('4', 'Cabin phone', 'calendar', household: cabinId),
    ]);
    refusing = RefusingClient(server.client as http.BaseClient);
    signedOut = 0;
    final signedIn = await signInTo(phone, refusing, revokes: true);
    session = signedIn.session;
    sessions = signedIn.sessions;
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
    copied = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String?);
          }
          return null;
        });
  });

  tearDown(() => phone.dispose());

  void post(String method, Map<String, Object?> args, {int id = 1}) =>
      platform.page.post(
        bridgeChannelName,
        jsonEncode({'id': id, 'method': method, 'args': args}),
      );

  Future<void> ask(WidgetTester tester, String module, String? path) async {
    post('openModule', {'moduleId': module, 'path': path}, id: 7);
    for (var i = 0; i < 5; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens the hosted Calendar.
  Future<void> openCalendar(
    WidgetTester tester, {
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: StubeLanguageScope(
            language: language,
            chosen: language,
            child: child!,
          ),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: refusing,
          webSession: WebSessionCleanup(FakeCookieStore()),
          loadHostPage: () async => assets,
          onSignInAgain: () {},
          onSignedOut: (_, _) => signedOut++,
          stepUp: sessions.stepUp(
            session,
            app: generalOAuthApp,
            browser: browser,
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);
    await settleOrFail(
      tester,
      done: () =>
          platform.controllers.isNotEmpty &&
          platform.page.pages.any((p) => p.baseUrl != null),
      what: 'the Calendar page',
    );
    post('session.verify', {'accountId': subject, 'householdId': homeId});
    post('ready', {'route': '/'}, id: 2);
    await settle(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
    );
  }

  /// Opens the page the button in Calendar leads to.
  Future<void> connect(
    WidgetTester tester, {
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    await openCalendar(tester, textScale: textScale, language: language);
    await ask(tester, 'system:settings', '/app-passwords?connect=calendar');
    await settleOrFail(
      tester,
      done: () => find.byType(SelectableText).evaluate().isNotEmpty,
      what: 'the phone setup',
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
    await tester.tap(finder);
    await tester.pump();
    await settleOrFail(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the answer',
    );
    await tester.pumpAndSettle();
  }

  Future<void> create(WidgetTester tester, {String name = 'New phone'}) async {
    await tap(tester, find.text('Create app password'));
    await tester.enterText(find.byType(TextField), name);
    await tester.pump();
    await tap(tester, find.text('Create'));
  }

  testWidgets('shows_values_steps_and_only_this_apps_phones', (tester) async {
    await connect(tester);
    expect(find.text('Connect a phone to Calendar'), findsOneWidget);
    await tap(tester, find.byTooltip('Copy server address'));
    await tap(tester, find.byTooltip('Copy username'));
    expect(copied, ['$home/dav/calendar/', 'alex']);
    expect(find.text('Kitchen phone'), findsOneWidget);
    expect(find.textContaining('Last used'), findsOneWidget);
    expect(find.text('Never used'), findsOneWidget);
    expect(find.text('Address phone'), findsNothing);
    expect(find.text('Cabin phone'), findsNothing);

    await tap(tester, find.text('iPhone'));
    expect(find.textContaining('Add CalDAV Account'), findsOneWidget);
    await tap(tester, find.text('Android'));
    expect(find.textContaining('needs an extra app'), findsOneWidget);
    expect(find.textContaining('Select Private and Household'), findsOneWidget);
    await tap(tester, find.text('Mac'));
    expect(find.textContaining('Private for your own events'), findsOneWidget);
  });

  testWidgets('names_the_other_apps_a_disconnect_cuts_off', (tester) async {
    server.appPasswords
      ..clear()
      ..add(appPassword('1', 'Old phone', 'calendar', others: ['music']));
    await connect(tester);
    expect(find.textContaining('Also opens Music'), findsOneWidget);
    await tap(tester, find.bySemanticsLabel('Disconnect Old phone'));
    expect(find.textContaining('It also stops opening Music.'), findsOneWidget);
  });

  testWidgets(
    'shows_the_steps_for_this_device_first',
    (tester) async {
      await connect(tester);
      final first = switch (debugDefaultTargetPlatformOverride) {
        TargetPlatform.macOS => ('Mac', 'Internet Accounts'),
        TargetPlatform.android => ('Android', 'needs an extra app'),
        _ => ('iPhone', 'then Add Other Account, then Add CalDAV Account'),
      };
      final choice = tester.widget<SegmentedButton<Object?>>(
        find.byWidgetPredicate((widget) => widget is SegmentedButton),
      );
      expect(choice.segments, hasLength(3));
      expect((choice.segments.first.label! as Text).data, first.$1);
      expect(find.textContaining(first.$2), findsOneWidget);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
      TargetPlatform.macOS,
    }),
  );

  testWidgets('names_the_contacts_steps_as_apple_does', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ConnectPhonePage(
          appName: 'Contacts',
          client: AppPasswordsClient(
            session: session,
            household: homeId,
            app: 'contacts',
            httpClient: server.client,
            isCurrent: () => true,
            onAuthenticationFailure: (_) async {},
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.text('Username').evaluate().isNotEmpty,
      what: 'the phone setup',
    );
    await tap(tester, find.text('iPhone'));
    expect(
      find.textContaining('Contacts and Contact Accounts'),
      findsOneWidget,
    );
    expect(
      find.textContaining('then Other, then Add CardDAV Account'),
      findsOneWidget,
    );
    expect(
      find.textContaining('Private for your own contacts'),
      findsOneWidget,
    );
    expect(find.textContaining('another Default Account'), findsOneWidget);
  });

  test('names_the_books_in_german_as_contacts_shows_them', () {
    for (final formal in [false, true]) {
      final steps = GermanDevicesTexts(formal: formal)
          .steps(PhoneSystem.iphone, 'Kontakte', 'CardDAV');
      expect(steps.join(), contains('in „Privat“ oder in „Haushalt“'));
    }
  });

  testWidgets('says_whether_a_phone_can_reach_the_address', (tester) async {
    await connect(tester);
    expect(find.textContaining('also away from home'), findsOneWidget);
    for (final address in [
      'http://home.example',
      'https://localhost:8443',
      'https://127.0.0.2',
      'https://[::1]',
    ]) {
      await tester.pageBack();
      await tester.pumpAndSettle();
      server.publicUrl = address;
      await ask(tester, 'system:settings', '/app-passwords?connect=calendar');
      await settleOrFail(
        tester,
        done: () => find.text('Username').evaluate().isNotEmpty,
        what: 'the phone setup',
      );
      expect(
        find.textContaining('cannot use this address'),
        findsOneWidget,
        reason: address,
      );
      expect(find.textContaining('runs this server'), findsOneWidget);
    }
  });

  testWidgets('hub_reports_a_setup_it_did_not_open', (tester) async {
    await connect(tester);
    platform.page.scripts.clear();
    // The setup is already open, so a second request opens nothing.
    await ask(tester, 'system:settings', '/app-passwords?connect=calendar');
    expect(platform.page.scripts.single, contains('unavailable'));
  });

  testWidgets('hub_opens_only_the_setup_of_the_asking_module', (tester) async {
    await openCalendar(tester);
    for (final (module, path) in [
      ('system:settings', '/app-passwords?connect=contacts'),
      ('system:settings', '/app-passwords'),
      ('system:admin', '/app-passwords?connect=calendar'),
      ('files', null),
    ]) {
      platform.page.scripts.clear();
      await ask(tester, module, path);
      expect(platform.page.scripts.single, contains('unavailable'));
      expect(find.byType(ConnectPhonePage), findsNothing);
    }
  });

  testWidgets('creates_for_one_app_after_a_fresh_sign_in_and_shows_it_once', (
    tester,
  ) async {
    await connect(tester);
    await create(tester);
    expect(browser.opened, hasLength(1));
    expect(server.passwordRequests.map((r) => r.fresh), [false, true]);
    expect(
      server.passwordRequests.first.key,
      isNot(server.passwordRequests.last.key),
      reason: 'the refusal is stored under the first key',
    );
    expect(server.passwordRequests.last.body, {
      'name': 'New phone',
      'scopes': ['calendar:read', 'calendar:write'],
    });
    expect(find.text(secret), findsOneWidget);
    expect(find.text('$home/dav/calendar/'), findsOneWidget);
    await tap(tester, find.byTooltip('Copy app password'));
    expect(copied, [secret]);
    expect(
      platform.page.scripts.join(),
      isNot(contains(secret)),
      reason: 'the module never sees it',
    );
    expect(server.revokedTokens, ['fresh-refresh']);

    // The notice about the copy lies over the buttons for a moment.
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Done'));
    expect(find.text(secret), findsNothing);
    expect(find.text('New phone'), findsOneWidget);
  });

  testWidgets('a_cancelled_sign_in_creates_nothing', (tester) async {
    browser.answer = FakeBrowser.close;
    await connect(tester);
    await create(tester);
    expect(find.text('You did not finish signing in.'), findsOneWidget);
    expect(server.passwordRequests, hasLength(1));
    expect(server.appPasswords, hasLength(4));
    expect(find.text(secret), findsNothing);
  });

  testWidgets('a_denied_creation_shows_no_password', (tester) async {
    server.passwordStatus = 403;
    await connect(tester);
    await create(tester);
    expect(find.byType(StubeMessageBlock), findsOneWidget);
    expect(browser.opened, isEmpty);
    expect(find.text(secret), findsNothing);
  });

  testWidgets('a_lost_reply_is_retried_with_the_same_key', (tester) async {
    server
      ..recentSignIn = true
      // The client sends an unanswered request twice.
      ..lostPasswords = 2;
    await connect(tester);
    await create(tester);
    expect(find.textContaining('Try again'), findsOneWidget);
    await tap(tester, find.text('Create'));
    expect(find.text(secret), findsOneWidget);
    expect(server.passwordRequests, hasLength(3));
    expect(server.passwordRequests.map((r) => r.key).toSet(), hasLength(1));
    await tester.pump(const Duration(seconds: 10));
    await tap(tester, find.text('Done'));
    expect(find.text('New phone'), findsOneWidget);
    expect(find.textContaining('unused'), findsNothing);
  });

  testWidgets('a_lost_reply_after_a_fresh_sign_in_leaves_one_password', (
    tester,
  ) async {
    server.lostPasswords = 2;
    await connect(tester);
    await create(tester);
    await tap(tester, find.text('Create'));
    expect(find.text(secret), findsOneWidget);
    expect(server.appPasswords, hasLength(5));
    expect(browser.opened, hasLength(1));
  });

  testWidgets('cancel_after_a_lost_reply_shows_the_current_list', (
    tester,
  ) async {
    server
      ..recentSignIn = true
      ..lostPasswords = 2;
    await connect(tester);
    await create(tester);
    await tap(tester, find.text('Cancel'));
    expect(find.text('New phone'), findsOneWidget);
    expect(find.textContaining('unused'), findsOneWidget);
    await tap(tester, find.bySemanticsLabel('Disconnect New phone'));
    await tap(tester, find.text('Disconnect phone'));
    expect(find.textContaining('unused'), findsNothing);

    // The value of the disconnected password must not come back.
    await create(tester);
    expect(find.text(secret), findsOneWidget);
    expect(server.passwordRequests.map((r) => r.key).toSet(), hasLength(2));
  });

  testWidgets('leaving_waits_for_the_answer_but_not_forever', (tester) async {
    server
      ..recentSignIn = true
      ..holdPassword = Completer();
    await connect(tester);
    await tap(tester, find.text('Create app password'));
    await tester.enterText(find.byType(TextField), 'New phone');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await settleOrFail(
      tester,
      done: () => server.passwordRequests.isNotEmpty,
      what: 'the creation',
    );
    await tester.pageBack();
    for (var i = 0; i < 3; i++) {
      await tester.pump(const Duration(seconds: 1));
    }
    expect(find.byType(ConnectPhonePage), findsOneWidget);
    expect(find.text('Stop waiting'), findsNothing);

    await tester.pump(const Duration(seconds: 30));
    expect(find.textContaining('no answer yet'), findsOneWidget);
    // A pending answer keeps a spinner turning, so nothing settles here.
    await tester.ensureVisible(find.text('Stop waiting'));
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Stop waiting'));
    await tester.pumpAndSettle();
    expect(find.text('New phone'), findsOneWidget);
    expect(find.textContaining('unused'), findsOneWidget);

    // An answer nobody waits for shows no value.
    server.holdPassword!.complete();
    await tester.pumpAndSettle();
    expect(find.text(secret), findsNothing);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byType(ConnectPhonePage), findsNothing);
  });

  group('a refused phone list', () {
    final stale = find.text('Couldn’t refresh. This may be out of date.');
    final kitchen = find.text('Kitchen phone');
    bool list(String path) => path == '/api/v1/me/app-passwords';

    Future<void> shown(WidgetTester tester, Finder finder) => settleOrFail(
      tester,
      done: () => finder.evaluate().isNotEmpty,
      what: 'the expected widget',
    );

    Future<void> press(WidgetTester tester, String label) async {
      await tester.pump(const Duration(seconds: 10));
      await tester.ensureVisible(find.text(label));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label));
      await tester.pump();
    }

    ButtonStyleButton button(WidgetTester tester, String label) =>
        tester.widget<ButtonStyleButton>(
          find.ancestor(
            of: find.text(label),
            matching: find.bySubtype<ButtonStyleButton>(),
          ),
        );

    /// Creates a password, and has the list refused when it is read again.
    Future<void> refused(WidgetTester tester) async {
      await connect(tester);
      await create(tester);
      refusing.refuses = list;
      expect(find.text(secret), findsOneWidget);
      await press(tester, 'Done');
      await shown(tester, stale);
    }

    testWidgets('keeps the setup, and changes nothing', (tester) async {
      await refused(tester);
      expect(kitchen, findsOneWidget);
      expect(find.text('$home/dav/calendar/'), findsOneWidget);
      expect(find.text(secret), findsNothing);
      expect(button(tester, 'Create app password').onPressed, isNull);
      for (final disconnect in tester.widgetList<TextButton>(
        find.widgetWithText(TextButton, 'Disconnect'),
      )) {
        expect(disconnect.onPressed, isNull);
      }

      refusing.refuses = (_) => false;
      await press(tester, 'Retry');
      await shown(tester, find.text('New phone'));
      expect(stale, findsNothing);
      expect(button(tester, 'Create app password').onPressed, isNotNull);
    });

    testWidgets('is kept when a lost reply cannot be checked', (tester) async {
      server
        ..recentSignIn = true
        ..lostPasswords = 2;
      await connect(tester);
      // Only reading is refused: the creation shares the path.
      await tap(tester, find.text('Create app password'));
      await tester.enterText(find.byType(TextField), 'New phone');
      await tester.pump();
      refusing.refusesReads = list;
      await tap(tester, find.text('Create'));
      await shown(tester, stale);
      expect(kitchen, findsOneWidget);
      expect(button(tester, 'Create').onPressed, isNull);
    });

    for (final status in [403, 404]) {
      testWidgets('goes at once on $status', (tester) async {
        await refused(tester);
        refusing.refuses = (_) => false;
        status == 403 ? refusing.forbids = list : refusing.misses = list;
        await press(tester, 'Retry');
        await settleOrFail(
          tester,
          done: () => kitchen.evaluate().isEmpty && stale.evaluate().isEmpty,
          what: 'the setup to go',
        );
      });
    }

    testWidgets('goes when the sign-in has ended', (tester) async {
      await refused(tester);
      refusing
        ..ended = true
        ..refuses = (path) => path.startsWith('/api/');
      await press(tester, 'Retry');
      await settleOrFail(tester, done: () => signedOut > 0, what: 'sign-out');
      await tester.pump(const Duration(seconds: 1));
      expect(kitchen, findsNothing);
    });
  });

  testWidgets('disconnects_one_phone_after_a_confirmation', (tester) async {
    server.revokePasswordStatus = 403;
    await connect(tester);
    await tap(tester, find.bySemanticsLabel('Disconnect Kitchen phone'));
    await tap(tester, find.text('Cancel'));
    expect(server.appPasswords, hasLength(4));

    await tap(tester, find.bySemanticsLabel('Disconnect Kitchen phone'));
    await tap(tester, find.text('Disconnect phone'));
    expect(find.byType(StubeMessageBlock), findsOneWidget);
    expect(find.text('Kitchen phone'), findsOneWidget);

    server.revokePasswordStatus = null;
    await tap(tester, find.text('Disconnect phone'));
    expect(find.text('Kitchen phone'), findsNothing);
    expect(find.text('Kitchen phone can no longer sign in.'), findsOneWidget);
    expect(server.appPasswords.map((row) => row['id']), ['2', '3', '4']);
  });

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    void check(WidgetTester tester) =>
        expectGerman(tester, formal: language == StubeLanguage.germanFormal);

    testWidgets('connecting_a_phone_is_in_${language.name}', (tester) async {
      server.appPasswords.add(
        appPassword('5', 'Shared phone', 'calendar', others: ['contacts']),
      );
      await connect(tester, textScale: scale, language: language);
      check(tester);
      expect(find.text('Handy verbinden'), findsOneWidget);
      expect(find.textContaining('Handy mit „Kalender“.'), findsOneWidget);
      expect(find.text('Nie verwendet'), findsOneWidget);
      expect(find.textContaining('Zuletzt verwendet am '), findsOneWidget);
      expect(find.textContaining('Öffnet auch Kontakte'), findsOneWidget);
      for (final system in ['iPhone', 'Android', 'Mac']) {
        await tap(tester, find.text(system));
        check(tester);
      }
      await tap(tester, find.byTooltip('Serveradresse kopieren'));
      expect(find.text('Serveradresse kopiert'), findsOneWidget);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();

      await tap(tester, find.text('Trennen').last);
      check(tester);
      await tap(tester, find.text('Handy trennen'));
      expect(
        find.text('Shared phone kann sich nicht mehr anmelden.'),
        findsOneWidget,
      );
      check(tester);

      // A sign-in that was not finished, then one that was.
      browser.answer = FakeBrowser.close;
      await tap(tester, find.text('App-Passwort erstellen'));
      await tester.enterText(find.byType(TextField), 'Neues Handy');
      await tester.pump();
      check(tester);
      await tap(tester, find.text('Erstellen'));
      expect(find.textContaining('nicht abgeschlossen'), findsOneWidget);
      check(tester);
      browser.answer = FakeBrowser.approve;
      await tap(tester, find.text('Erstellen'));
      expect(find.text(secret), findsOneWidget);
      check(tester);
      await tap(tester, find.text('Fertig'));
      check(tester);
    });
  }

  group('set up this device', () {
    late List<Uri> opened;
    late bool opens;

    setUp(() {
      opened = [];
      opens = true;
      server.modules[homeId] = [
        for (final (id, protocol) in [
          ('calendar', 'caldav'),
          ('contacts', 'carddav'),
          ('files', 'webdav'),
        ])
          navModule(id, id)..['protocols'] = [protocol],
      ];
    });

    /// Opens the setup from the page that connects a phone to Calendar.
    Future<void> setUpDevice(
      WidgetTester tester, {
      double textScale = 1,
      StubeLanguage language = StubeLanguage.english,
    }) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(textScale)),
            child: StubeLanguageScope(
              language: language,
              chosen: language,
              child: child!,
            ),
          ),
          home: ConnectPhonePage(
            appName: 'Calendar',
            openInBrowser: (url) async {
              opened.add(url);
              return opens;
            },
            stepUp: sessions.stepUp(
              session,
              app: generalOAuthApp,
              browser: browser,
            ),
            client: AppPasswordsClient(
              session: session,
              household: homeId,
              app: 'calendar',
              httpClient: server.client,
              isCurrent: () => true,
              onAuthenticationFailure: (_) async {},
            ),
          ),
        ),
      );
      await settleOrFail(
        tester,
        done: () => find.byType(SelectableText).evaluate().isNotEmpty,
        what: 'the phone setup',
      );
      await tap(
        tester,
        find.text(
          language == StubeLanguage.english
              ? 'Set up this device'
              : 'Dieses Gerät einrichten',
        ),
      );
      await settleOrFail(
        tester,
        done: () => find.byType(TextField).evaluate().isNotEmpty,
        what: 'the form',
      );
    }

    for (final (language, scale) in [
      (StubeLanguage.german, 1.0),
      (StubeLanguage.germanFormal, 2.0),
    ]) {
      void check(WidgetTester tester) =>
          expectGerman(tester, formal: language == StubeLanguage.germanFormal);

      testWidgets('the_setup_is_in_${language.name}', (tester) async {
        server.appPasswords.add(appPassword('6', 'iPhone', 'calendar'));
        await setUpDevice(tester, textScale: scale, language: language);
        check(tester);
        expect(find.text('Kalender'), findsOneWidget);
        expect(find.text('Kontakte'), findsOneWidget);
        expect(find.textContaining('iPhone ist schon verbunden.'), findsOne);
        await tap(tester, find.text('Kalender'));
        expect(find.textContaining('Verbindung namens iPhone'), findsOne);
        check(tester);
        opens = false;
        await tap(tester, find.text('Weiter'));
        expect(find.textContaining('Browser konnte nicht'), findsOneWidget);
        check(tester);
        opens = true;
        await tap(tester, find.text('Weiter'));
        expect(find.textContaining('geht im Browser weiter'), findsOneWidget);
        check(tester);
      }, variant: const TargetPlatformVariant({TargetPlatform.iOS}));
    }

    testWidgets('opens_the_setup_in_the_browser', (tester) async {
      server
        ..recentSignIn = true
        ..appPasswords.clear();
      await setUpDevice(tester);
      final mac = debugDefaultTargetPlatformOverride == TargetPlatform.macOS;
      final name = mac ? 'Mac' : 'iPhone';
      expect(find.widgetWithText(TextField, name), findsOneWidget);
      expect(find.textContaining('must be Safari'), findsOneWidget);
      expect(find.textContaining('remove that account'), findsOneWidget);
      expect(find.text('Files'), findsNothing);

      await tap(tester, find.text('Contacts'));
      await tap(tester, find.text('Continue'));

      expect(opened, [Uri.parse('$home/device-setup#token-1')]);
      expect(server.setupRequests.single.body, {
        'name': name,
        'apps': ['calendar'],
        'replaces': <String>[],
        'session': 'session-1',
      });
      expect(find.textContaining('continues in your browser'), findsOneWidget);
      expect(find.textContaining('token-1'), findsNothing);
      expect(browser.opened, isEmpty);
    }, variant: apple);

    testWidgets('says_that_a_left_out_app_leaves_the_device', (tester) async {
      server.appPasswords
        ..clear()
        ..add(appPassword('1', 'iPhone', 'calendar'));
      await setUpDevice(tester);
      final line = find.textContaining('leave out is removed from this device');
      // A device that was set up before gets every app again.
      for (final box in tester.widgetList<CheckboxListTile>(
        find.byType(CheckboxListTile),
      )) {
        expect(box.value, isTrue);
      }
      expect(line, findsNothing);
      await tap(tester, find.text('Contacts'));
      expect(line, findsOneWidget);
      await tap(tester, find.text('Contacts'));
      expect(line, findsNothing);
    }, variant: apple);

    testWidgets('an_android_phone_keeps_a_left_out_app', (tester) async {
      await setUpDevice(tester);
      await tap(tester, find.text('Contacts'));
      expect(find.textContaining('leave out is removed'), findsNothing);
    });

    testWidgets('sets_up_an_android_phone', (tester) async {
      server.recentSignIn = true;
      await setUpDevice(tester);
      expect(find.textContaining('Install the app DAVx5'), findsOneWidget);
      expect(find.textContaining('Safari'), findsNothing);
      await tap(tester, find.text('Continue'));
      expect(server.setupRequests.single.body, containsPair('name', 'Android'));
      expect(opened, hasLength(1));
    });

    testWidgets('signs_in_again_first', (tester) async {
      await setUpDevice(tester);
      await tap(tester, find.text('Continue'));

      expect(browser.opened, hasLength(1));
      expect(server.setupRequests.map((r) => r.fresh), [false, true]);
      expect(
        server.setupRequests.last.body,
        containsPair('session', 'session-1'),
      );
      expect(server.revokedTokens, ['fresh-refresh']);
      expect(opened.single.fragment, 'token-2');
    }, variant: apple);

    testWidgets('a_refusal_opens_nothing', (tester) async {
      server.setupStatus = 429;
      await setUpDevice(tester);
      await tap(tester, find.text('Continue'));
      expect(find.byType(StubeMessageBlock), findsOneWidget);
      expect(opened, isEmpty);

      server.setupStatus = null;
      browser.answer = FakeBrowser.close;
      await tap(tester, find.text('Continue'));
      expect(find.text('You did not finish signing in.'), findsOneWidget);
      expect(opened, isEmpty);

      server.recentSignIn = true;
      opens = false;
      await tap(tester, find.text('Continue'));
      expect(find.textContaining('Could not open the browser'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('$home/dav/calendar/'), findsOneWidget);
    }, variant: apple);

    testWidgets('asks_before_replacing_a_device', (tester) async {
      server
        ..recentSignIn = true
        ..appPasswords.clear()
        ..appPasswords.addAll([
          appPassword('1', 'Kitchen', 'calendar'),
          appPassword('2', 'Kitchen', 'contacts'),
          appPassword('3', 'Kitchen', 'calendar', household: cabinId),
        ]);
      await setUpDevice(tester);
      expect(find.textContaining('already connected'), findsNothing);

      await tester.enterText(find.byType(TextField), 'kitchen');
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Kitchen is already connected'),
        findsOneWidget,
      );
      await tap(tester, find.text('Contacts'));
      expect(find.textContaining('so it stays'), findsOneWidget);
      await tap(tester, find.text('Contacts'));
      await tap(tester, find.text('Replace and continue'));

      expect(
        server.setupRequests.single.body,
        containsPair('replaces', ['1', '2']),
      );
      expect(opened, hasLength(1));
    }, variant: apple);

    testWidgets('fits_large_text', (tester) async {
      server
        ..recentSignIn = true
        ..appPasswords.add(appPassword('9', 'Mac', 'calendar'))
        ..appPasswords.add(appPassword('8', 'iPhone', 'contacts'));
      await setUpDevice(tester, textScale: 2);
      await tap(tester, find.text('Replace and continue'));
      expect(opened, hasLength(1));
      expect(tester.takeException(), isNull);
    }, variant: apple);
  });

  testWidgets('no_setup_for_an_unusable_address', (tester) async {
    server.publicUrl = 'http://home.example';
    await connect(tester);
    expect(find.text('Create app password'), findsOneWidget);
    expect(find.text('Set up this device'), findsNothing);
  }, variant: apple);

  testWidgets('fits_large_text', (tester) async {
    server.recentSignIn = true;
    await connect(tester, textScale: 2);
    await create(tester);
    expect(find.text(secret), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}

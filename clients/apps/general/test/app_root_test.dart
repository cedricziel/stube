import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_place.dart' show filesPlaceChannel;
import 'package:general/general_storage.dart';
import 'package:general/main.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_ui/stube_ui.dart'
    show StubeLanguage, StubeLanguageScope, StubeScaffold, StubeSheet;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';

void main() {
  late Phone phone;
  late FakeBrowser browser;

  setUp(() async {
    phone = await Phone.create();
    browser = FakeBrowser();
  });

  tearDown(() => phone.dispose());

  /// Starts the app and waits for [waitFor] (named [what]), what the test asserts on next, and
  /// fails loudly if it never comes, so a slow machine cannot reach the assertion early.
  Future<FakeServer> launch(
    WidgetTester tester, {
    required Finder waitFor,
    required String what,
    Future<AppStorage> Function()? openStorage,
    List<Map<String, Object?>>? notifications,
    Future<bool> Function(Uri url)? openInBrowser,
    String? language,
  }) async {
    final server = FakeServer(JsonWebKey.generate('RS256', keyBitLength: 2048))
      ..notifications = notifications
      ..language = language;
    // A household with a module has the tabs and their top bar.
    if (notifications != null) server.modules = [module('files')];
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: openStorage ?? phone.open,
        secrets: phone.secrets,
        browser: browser,
        openInBrowser: openInBrowser,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    await settleOrFail(
      tester,
      done: () => waitFor.evaluate().isNotEmpty,
      what: what,
    );
    return server;
  }

  /// An Apple Runner that counts backup-exclusion checks and answers [answer].
  int Function() runner(
    bool Function() answer, {
    TargetPlatform targetPlatform = TargetPlatform.iOS,
  }) {
    platform(targetPlatform);
    var checks = 0;
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(generalStorageChannel, (call) async {
      checks++;
      return answer();
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(generalStorageChannel, null),
    );
    return () => checks;
  }

  testWidgets('app_switcher_names_stube_hub', (tester) async {
    await launch(tester, waitFor: find.text('Stube Hub'), what: 'the welcome');
    expect(
      tester.widget<MaterialApp>(find.byType(MaterialApp)).title,
      'Stube Hub',
    );
  });

  testWidgets('macos_launch_shows_server_entry', (tester) async {
    final checks = runner(() => true, targetPlatform: TargetPlatform.macOS);

    await launch(
      tester,
      waitFor: find.text('Connect to your Stube'),
      what: 'the macOS Hub welcome',
    );

    await tester.tap(find.text('Send a file as a guest'));
    await tester.pumpAndSettle();
    expect(find.text('Paste request link'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(checks(), 1);
    expect(find.text('Connect to your Stube'), findsOneWidget);
    expect(
      tester.widget<MaterialApp>(find.byType(MaterialApp)).title,
      'Stube Hub',
    );
  });

  testWidgets('macos_account_storage_requests_native_exclusion', (
    tester,
  ) async {
    final checks = runner(() => true, targetPlatform: TargetPlatform.macOS);

    await launch(
      tester,
      waitFor: find.text('Connect to your Stube'),
      what: 'the macOS Hub welcome',
    );

    expect(checks(), 1);
    expect(phone.accounts.existsSync(), isTrue);
  });

  testWidgets('macos_account_storage_refuses_unconfirmed_exclusion', (
    tester,
  ) async {
    final checks = runner(() => false, targetPlatform: TargetPlatform.macOS);

    await launch(
      tester,
      waitFor: find.text('Try again'),
      what: 'the retry page',
    );

    expect(checks(), 1);
    expect(phone.accountsFile.existsSync(), isFalse);
    expect(phone.accounts.existsSync(), isFalse);
    expect(phone.secrets.reads, 0);
  });

  testWidgets('a_live_session_opens_the_signed_in_page', (tester) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);

    await launch(
      tester,
      waitFor: find.byType(StubeScaffold),
      what: 'the signed-in shell',
    );
    await leaveHome(tester);

    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.text('Home'), findsWidgets);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(find.text('Sign in'), findsNothing, reason: 'no sign-in is asked');
  });

  testWidgets('a_server_with_the_list_gets_a_bell_with_its_count', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);

    await launch(
      tester,
      notifications: [
        {
          'id': 'stube:core:notification:1',
          'kind': 'photos.album-added',
          'category': 'photos-albums',
          'title': 'New photos',
          'body': '',
          'created_at': '2026-03-02T10:00:00Z',
        },
      ],
      waitFor: find.byTooltip('Notifications, 1 unread'),
      what: 'the bell with its count',
    );
  });

  testWidgets('the_notices_are_asked_for_in_the_language_of_the_phone', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    tester.platformDispatcher.localesTestValue = const [Locale('de', 'AT')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await real(tester, phone.seed);

    final server = await launch(
      tester,
      notifications: const [],
      waitFor: find.byTooltip('Mitteilungen'),
      what: 'the bell',
    );

    await settleOrFail(
      tester,
      done: () => server.noticeLanguages.isNotEmpty,
      what: 'the read of the count',
    );
    expect(server.noticeLanguages.toSet(), {'de'});
  });

  testWidgets('a_refused_folder_creates_no_account_and_offers_retry', (
    tester,
  ) async {
    runner(() => false);

    await launch(
      tester,
      waitFor: find.text('Try again'),
      what: 'the retry page',
    );

    expect(find.textContaining("can't keep your sign-in"), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(phone.accountsFile.existsSync(), isFalse);
    expect(phone.accounts.existsSync(), isFalse);
    expect(phone.secrets.reads, 0, reason: 'no credential is read');
  });

  testWidgets('retry_checks_the_folder_again', (tester) async {
    var allowed = false;
    final checks = runner(() => allowed);
    await launch(
      tester,
      waitFor: find.text('Try again'),
      what: 'the retry page',
    );
    expect(checks(), 1);

    allowed = true;
    await tester.tap(find.text('Try again'));
    await settleOrFail(
      tester,
      done: () => find.text('Connect to your Stube').evaluate().isNotEmpty,
      what: 'the welcome',
    );

    expect(checks(), 2, reason: 'one check per attempt');
    expect(find.text('Connect to your Stube'), findsOneWidget);
  });

  testWidgets('an_unavailable_account_deletes_nothing_and_offers_retry', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    final before = phone.files();
    phone.secrets.failReads = true;

    await launch(
      tester,
      waitFor: find.textContaining("can't be used right now"),
      what: 'the unavailable-account page',
    );

    expect(find.textContaining("can't be used right now"), findsOneWidget);
    expect(phone.files(), before, reason: 'no record or folder was touched');
    expect(phone.secrets.values, isNotEmpty, reason: 'the token is kept');

    phone.secrets.failReads = false;
    await tester.tap(find.text('Try again'));
    await settleOrFail(
      tester,
      done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
      what: 'the signed-in page',
    );
    await leaveHome(tester);
    expect(find.text('Signed in as Alex'), findsOneWidget);
  });

  testWidgets('a_signed_out_account_shows_its_servers_sign_in', (tester) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    phone.secrets.values.clear();
    final before = phone.files();

    await launch(
      tester,
      waitFor: find.text('Sign in to home.example.org'),
      what: 'the sign-in page',
    );

    expect(find.text('Sign in to home.example.org'), findsOneWidget);
    expect(find.text('Sign in again to continue.'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Sign in'), findsOneWidget);
    expect(phone.files(), before, reason: 'the record and folder are kept');
  });

  testWidgets('only_a_sign_out_takes_stube_out_of_the_files_app', (
    tester,
  ) async {
    runner(() => true, targetPlatform: TargetPlatform.iOS);
    final calls = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(filesPlaceChannel, (call) async {
      calls.add(call.method);
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(filesPlaceChannel, null),
    );
    await real(tester, phone.seed);
    phone.secrets.failReads = true;
    await launch(
      tester,
      waitFor: find.textContaining("can't be used right now"),
      what: 'the unavailable-account page',
    );
    expect(calls, isEmpty);

    phone.secrets
      ..failReads = false
      ..values.clear();
    await tester.tap(find.text('Try again'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sign in to home.example.org').evaluate().isNotEmpty,
      what: 'the sign-in page',
    );
    expect(calls, ['turnOff']);
  });

  testWidgets('a_signed_out_account_without_its_server_sees_no_welcome', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    phone.secrets.values.clear();
    await real(
      tester,
      () => File('${phone.accounts.parent.path}/servers.json').delete(),
    );

    await launch(
      tester,
      waitFor: find.byType(FilledButton),
      what: 'a page with a way on',
    );

    expect(find.text('Connect to your Stube'), findsNothing);
  });

  testWidgets('a_first_launch_opens_a_pasted_invitation', (tester) async {
    platform(TargetPlatform.android);
    final opened = <Uri>[];
    await launch(
      tester,
      waitFor: find.text('I have an invitation link'),
      what: 'the welcome',
      openInBrowser: (url) async {
        opened.add(url);
        return true;
      },
    );

    await tester.tap(find.text('I have an invitation link'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byType(TextField),
      'https://home.example.org/invite/abc',
    );
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Open invitation'));
    await settleOrFail(
      tester,
      done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
      what: 'the sign-in step',
    );

    expect(opened, [Uri.parse('https://home.example.org/invite/abc')]);
  });

  testWidgets('unreadable_account_data_sees_no_welcome', (tester) async {
    platform(TargetPlatform.android);
    await real(tester, () async {
      await phone.accounts.create(recursive: true);
      await phone.accountsFile.writeAsString('{"accounts":[{"v":"later"}]}');
    });

    await launch(
      tester,
      waitFor: find.byType(FilledButton),
      what: 'a page with a way on',
    );

    expect(find.text('Connect to your Stube'), findsNothing);
    expect(find.byType(TextField), findsOneWidget);
  });

  testWidgets('no_saved_server_shows_the_welcome', (tester) async {
    platform(TargetPlatform.android);

    await launch(
      tester,
      waitFor: find.text('Connect to your Stube'),
      what: 'the welcome',
    );

    expect(
      find.text(
        "Your family's files and apps, kept on your own server at home.",
      ),
      findsOneWidget,
    );
    expect(find.byType(TextField), findsNothing);
    expect(phone.files(), isEmpty, reason: 'nothing is stored before a server');
  });

  testWidgets("follows the phone's language", (tester) async {
    platform(TargetPlatform.android);
    final device = tester.platformDispatcher;
    addTearDown(device.clearLocalesTestValue);
    device.localesTestValue = const [Locale('de', 'AT'), Locale('en', 'GB')];

    await launch(
      tester,
      waitFor: find.text('Mit deinem Stube verbinden'),
      what: 'the German welcome',
    );
    expect(
      find.textContaining('Die Dateien und Apps deiner Familie'),
      findsOneWidget,
    );

    device.localesTestValue = const [Locale('en', 'GB')];
    await tester.pumpAndSettle();
    expect(find.text('Connect to your Stube'), findsOneWidget);
  });

  Future<void> askToSignOut(WidgetTester tester) async {
    await leaveHome(tester);
    await tester.tap(find.text('Abmelden'));
    await tester.pumpAndSettle();
  }

  Future<void> choiceShown(WidgetTester tester, StubeLanguage choice) =>
      settleOrFail(
        tester,
        done: () =>
            tester
                .widget<StubeLanguageScope>(find.byType(StubeLanguageScope))
                .language ==
            choice,
        what: 'the choice to apply',
      );

  testWidgets("uses the account's choice after sign-in", (tester) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    await launch(
      tester,
      waitFor: find.byType(StubeScaffold),
      what: 'the signed-in shell',
      language: 'de-x-formal',
    );
    await choiceShown(tester, StubeLanguage.germanFormal);

    await askToSignOut(tester);
    expect(find.text('Von home.example.org abmelden?'), findsOneWidget);
    expect(find.textContaining('Ihre Daten bleiben'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Abmelden'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sign in to home.example.org').evaluate().isNotEmpty,
      what: "the sign-in page in the phone's language",
    );
    expect(
      phone.files().keys.where((path) => path.endsWith('/language')),
      isEmpty,
      reason: 'signing out removes the choice from the phone',
    );
  });

  testWidgets('offers four languages and saves the choice', (tester) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    final server = await launch(
      tester,
      waitFor: find.byType(StubeScaffold),
      what: 'the signed-in shell',
      language: 'en',
    );
    await choiceShown(tester, StubeLanguage.english);
    await leaveHome(tester);
    await tester.ensureVisible(find.text('Language'));
    await tester.tap(find.text('Language'));
    await tester.pumpAndSettle();
    for (final name in [
      'Same as this device',
      'English',
      'Deutsch (du)',
      'Deutsch (Sie)',
    ]) {
      expect(
        find.descendant(of: find.byType(StubeSheet), matching: find.text(name)),
        findsOneWidget,
      );
    }

    await tester.tap(find.text('Deutsch (Sie)'));
    await choiceShown(tester, StubeLanguage.germanFormal);
    await tester.pumpAndSettle();
    expect(server.accountChanges, [
      {'language': 'de-x-formal'},
    ]);
    expect(find.text('Sprache'), findsOneWidget);
    expect(find.text('Deutsch (Sie)'), findsOneWidget);
    expect(find.text('Abmelden'), findsOneWidget);
  });

  testWidgets('starts offline in the chosen language', (tester) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    await launch(
      tester,
      waitFor: find.byType(StubeScaffold),
      what: 'the signed-in shell',
      language: 'de',
    );
    await choiceShown(tester, StubeLanguage.german);
    await tester.pumpWidget(const SizedBox.shrink());

    await launch(
      tester,
      waitFor: find.byType(StubeScaffold),
      what: 'the signed-in shell without an answer',
    );
    await askToSignOut(tester);
    expect(find.text('Von home.example.org abmelden?'), findsOneWidget);
  });

  testWidgets('asks to sign in again in German', (tester) async {
    platform(TargetPlatform.android);
    final device = tester.platformDispatcher;
    addTearDown(device.clearLocalesTestValue);
    device.localesTestValue = const [Locale('de', 'DE')];
    await real(tester, phone.seed);
    phone.secrets.values.clear();

    await launch(
      tester,
      waitFor: find.text('Bei home.example.org anmelden'),
      what: 'the German sign-in page',
    );

    expect(
      find.text('Melde dich noch einmal an, um weiterzumachen.'),
      findsOneWidget,
    );
    expect(find.widgetWithText(FilledButton, 'Anmelden'), findsOneWidget);
  });

  testWidgets('a_universal_link_is_never_also_a_flutter_route', (tester) async {
    // iOS must not turn an `/app/…` link into a route (Info.plist), and if one ever came, the
    // app has no page for it: it keeps its own page and builds no route for the link.
    const route =
        '/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001';
    tester.platformDispatcher.defaultRouteNameTestValue = route;
    addTearDown(tester.platformDispatcher.clearDefaultRouteNameTestValue);

    await launch(
      tester,
      waitFor: find.text('Connect to your Stube'),
      what: 'the welcome',
    );

    expect(tester.takeException(), isNull);
    expect(find.byType(MaterialApp), findsOneWidget);
    expect(find.text('Connect to your Stube'), findsOneWidget);

    final message = const JSONMethodCodec().encodeMethodCall(
      const MethodCall('pushRouteInformation', {'location': route}),
    );
    await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
      'flutter/navigation',
      message,
      (_) {},
    );
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(find.text('Connect to your Stube'), findsOneWidget);
  });
}

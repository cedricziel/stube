// A canonical Files link tapped on the build-time app-link domain (mobile-apps task 26.1e).
// Android verifies the domain and hands `ACTION_VIEW` of the link to `MainActivity`; it rides
// the same Android intake and inbox as a shared text, so the review screen and the check behind
// its Open button are the ones of 26.1a and 26.1b (open_link_test.dart). This file proves what is
// new: what Android may hand to the app for a web link (manifest and Kotlin, as text, since
// there is no Android SDK to build with) and, from the real app root, the cold, warm and
// signed-out journeys.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/main.dart';
import 'package:general/open_link_page.dart';
import 'package:general/shared_link.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';

const _folder =
    'https://home.example.org/app/files/folder/stube:files:folder:0190aaaa-0000-7000-8000-000000000001';

String _read(String path) => File(path).readAsStringSync();

class _FakeSharedText implements SharedTextSource {
  _FakeSharedText([this.waiting]);

  String? waiting;
  final _arrivals = StreamController<void>.broadcast();

  @override
  Stream<void> get arrivals => _arrivals.stream;

  @override
  Future<String?> take() async {
    final text = waiting;
    waiting = null;
    return text;
  }

  void deliver(String text) {
    waiting = text;
    _arrivals.add(null);
  }
}

void main() {
  group('what Android may hand to the app for a web link', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');
    final main = RegExp(
      r'<activity\s+android:name="\.MainActivity"[\s\S]*?</activity>',
    ).firstMatch(manifest)!.group(0)!;
    final filters = [
      for (final m in RegExp(
        r'<intent-filter[\s\S]*?</intent-filter>',
      ).allMatches(main))
        m.group(0)!,
    ];
    final web = [
      for (final f in filters)
        if (f.contains('android:scheme="https"')) f,
    ];
    final callback = RegExp(
      r'<activity[^>]*android:name="com\.linusu\.flutter_web_auth_2\.CallbackActivity"[\s\S]*?</activity>',
    ).firstMatch(manifest)!.group(0)!;
    final kotlin = _read(
      'android/app/src/main/kotlin/dev/stube/general/SharedText.kt',
    );
    final code = kotlin.replaceAll(RegExp(r'/\*[\s\S]*?\*/'), '');
    final activity = _read(
      'android/app/src/main/kotlin/dev/stube/general/MainActivity.kt',
    );
    final prefixes = [
      for (final f in web)
        for (final m in RegExp(r'android:pathPrefix="([^"]+)"').allMatches(f))
          m[1]!,
    ];

    /// What Android's own matching does with a declared filter: the scheme, the host and a path
    /// prefix. A path that matches none of them is never handed to the app.
    bool matches(String scheme, String host, String path) =>
        scheme == 'https' &&
        host == r'${filesLinkDomain}' &&
        prefixes.any(path.startsWith);

    test('one_verified_https_filter_takes_only_the_two_files_paths', () {
      expect(web, hasLength(1), reason: 'one web filter on MainActivity');
      final filter = web.single;
      expect(filter, contains('android:autoVerify="true"'));
      expect(filter, contains('android.intent.action.VIEW'));
      expect(filter, contains('android.intent.category.DEFAULT'));
      expect(
        filter,
        contains('android.intent.category.BROWSABLE'),
        reason: 'a link tapped in the browser or another app must reach it',
      );
      expect(
        RegExp(r'android:host="([^"]+)"').allMatches(filter).map((m) => m[1]),
        [r'${filesLinkDomain}'],
        reason: 'the host is the build setting, not a literal',
      );
      expect(prefixes, ['/app/files/file/', '/app/files/folder/']);
      for (final broader in [
        'android:path=',
        'android:pathPattern',
        'android:pathAdvancedPattern',
        'android:pathSuffix',
        'android:mimeType',
        'android:port',
        'dev.stube.general',
        'oauth',
      ]) {
        expect(filter, isNot(contains(broader)), reason: broader);
      }
    });

    test('other_modules_and_unsupported_links_match_no_filter', () {
      const id = 'stube:files:folder:0190aaaa-0000-7000-8000-000000000001';
      for (final path in [
        '/app/files/folder/$id',
        '/app/files/file/stube:files:file:0190aaaa-0000-7000-8000-000000000002',
        '/app/files/folder/stube%3Afiles%3Afolder%3A0190',
      ]) {
        expect(
          matches('https', r'${filesLinkDomain}', path),
          isTrue,
          reason: path,
        );
      }
      for (final path in [
        '/app/photos/asset/stube:photos:asset:0190aaaa-0000-7000-8000-000000000003',
        '/app/music/track/x',
        '/app/system/settings',
        '/app/files',
        '/app/files/',
        '/app/files/folder',
        '/app/files/filex/y',
        '/app/files/trash/y',
        '/app/files-other/folder/y',
        '/app',
        '/',
        '/oauth/app-callback/general',
        '/oauth/app-callback/photos',
        '/.well-known/assetlinks.json',
        '/share/abc',
      ]) {
        expect(
          matches('https', r'${filesLinkDomain}', path),
          isFalse,
          reason: path,
        );
      }
      expect(
        matches('http', r'${filesLinkDomain}', '/app/files/folder/x'),
        isFalse,
      );
      expect(matches('https', 'evil.example', '/app/files/folder/x'), isFalse);
    });

    test('the_sign_in_callback_stays_on_its_own_activity_and_path', () {
      expect(callback, contains('android:path="/oauth/app-callback/general"'));
      expect(callback, isNot(contains('/app/')));
      expect(callback, isNot(contains('pathPrefix')));
      expect(
        main,
        isNot(contains('/oauth')),
        reason: 'the code returns only to the callback activity',
      );
      expect(
        RegExp(r'<activity(?!-)\b').allMatches(manifest),
        hasLength(2),
        reason: 'no activity was added for a web link',
      );
      expect(
        RegExp(r'android:host="\$\{appLinkDomain\}"').allMatches(manifest),
        hasLength(1),
        reason: 'the registered OAuth domain belongs only to the callback',
      );
      expect(generalOAuthApp.callbackPath, '/oauth/app-callback/general');
    });

    test('flutter_does_not_route_a_web_link_to_the_navigator_by_itself', () {
      expect(
        manifest,
        contains(
          '<meta-data\n                android:name="flutter_deeplinking_enabled"\n                android:value="false"/>',
        ),
        reason: 'a routed link would skip the review screen',
      );
      expect(
        activity.indexOf('sharedText?.offer(intent, notify = true)'),
        lessThan(activity.indexOf('super.onNewIntent(intent)')),
        reason: 'the intent is taken before the engine can route it',
      );
    });

    test('the_other_filters_are_unchanged', () {
      final views = [
        for (final f in filters)
          if (f.contains('android.intent.action.VIEW')) f,
      ];
      expect(views, hasLength(2));
      final scheme = views.singleWhere(
        (f) => f.contains('android:scheme="dev.stube.general"'),
      );
      expect(scheme, isNot(contains('BROWSABLE')));
      expect(scheme, isNot(contains('android:host')));
      expect(
        filters.where((f) => f.contains('android.intent.action.SEND')),
        hasLength(1),
      );
    });

    test('the_domain_the_filter_matches_is_the_domain_the_code_checks', () {
      expect(
        main,
        contains(
          '<meta-data\n                android:name="dev.stube.general.APP_LINK_DOMAIN"\n                android:value="\${filesLinkDomain}"/>',
        ),
      );
      expect(activity, contains('"dev.stube.general.APP_LINK_DOMAIN"'));
      expect(
        activity,
        contains(
          'SharedText(flutterEngine.dartExecutor.binaryMessenger, appLinkDomain())',
        ),
      );
      expect(
        RegExp(r'filesLinkDomain"\] = ')
            .allMatches(_read('android/app/build.gradle.kts')),
        hasLength(1),
        reason: 'the Files domain can change independently of sign-in',
      );
    });

    test('the_intake_does_not_trust_the_filter_for_an_explicit_intent', () {
      expect(code, contains('uri.scheme == "https"'));
      expect(code, contains('uri.host == appLinkDomain'));
      expect(code, contains('uri.encodedPath'));
      expect(code, contains('uri.userInfo == null'));
      expect(code, contains(r"contains('\\')"));
      expect(
        [for (final m in RegExp(r'"(/app/[^"]+)"').allMatches(code)) m[1]],
        prefixes,
        reason: 'the code names the paths the filter names, and no others',
      );
      expect(
        code,
        contains('appLinkDomain.isNullOrBlank()'),
        reason: 'a build without a domain accepts no web link',
      );
    });

    test(
      'a_web_link_is_forgotten_with_its_intent_and_never_started_or_logged',
      () {
        expect(code, contains('FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY'));
        expect(code, contains('intent.data = null'));
        expect(code, contains('OVER_LIMIT'));
        for (final forbidden in [
          'startActivity',
          'Log.',
          'println',
          'getCallingPackage',
          'referrer',
          'EXTRA_STREAM',
          'clipData',
          'File(',
          'SharedPreferences',
          'Uri.parse',
          'toUri',
        ]) {
          expect(code, isNot(contains(forbidden)), reason: forbidden);
        }
      },
    );
  });

  group('from the real app root', () {
    late Phone phone;
    late FakeServer server;
    late FakeBrowser signInBrowser;
    late JsonWebKey key;

    setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

    setUp(() async {
      phone = await Phone.create();
      signInBrowser = FakeBrowser();
      server = FakeServer(key)
        ..browser = signInBrowser
        ..modules = [module('files', name: 'Files')];
    });

    tearDown(() => phone.dispose());

    /// Starts the app. [waitFor] (named [what]) is what the test asserts on next: it waits for
    /// exactly that and fails loudly if it never comes, so a slow machine cannot reach the
    /// assertion early. [diskDelay] holds the storage open back, as a slow phone does.
    Future<void> launch(
      WidgetTester tester,
      _FakeSharedText source, {
      required Finder waitFor,
      required String what,
      Duration diskDelay = Duration.zero,
    }) async {
      final disk = Completer<void>();
      await real(tester, () async {
        Timer(diskDelay, disk.complete);
      });
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        StubeApp(
          httpClient: server.client,
          openStorage: () async {
            await disk.future;
            return phone.open();
          },
          secrets: phone.secrets,
          browser: signInBrowser,
          webviewCookies: FakeCookieStore(),
          debugServers: false,
          sharedText: source,
          themeMode: ThemeMode.light,
        ),
      );
      await settleOrFail(
        tester,
        done: () => waitFor.evaluate().isNotEmpty,
        what: what,
      );
    }

    final reviewed = find.textContaining("Files isn't available here");
    final shell = find.byType(NavigationBar);
    final connect = find.text('Connect to your Stube');

    testWidgets('a_web_link_that_started_the_app_waits_for_the_account', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      await launch(
        tester,
        _FakeSharedText(_folder),
        waitFor: reviewed,
        what: 'the review of the link',
      );

      expect(reviewed, findsOneWidget, reason: 'cold start reaches the review');
    });

    testWidgets(
      'a_web_link_that_started_a_slow_phone_still_reaches_the_review',
      (tester) async {
        platform(TargetPlatform.android);
        await real(tester, phone.seed);

        await launch(
          tester,
          _FakeSharedText(_folder),
          waitFor: reviewed,
          what: 'the review of the link',
          diskDelay: const Duration(seconds: 4),
        );

        expect(reviewed, findsOneWidget, reason: 'the wait is for the review');
      },
    );

    testWidgets('a_web_link_while_the_app_runs_reaches_the_review', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText();
      await launch(tester, source, waitFor: shell, what: 'the signed-in shell');
      expect(reviewed, findsNothing);

      source.deliver(_folder);
      await settleOrFail(
        tester,
        done: () => reviewed.evaluate().isNotEmpty,
        what: 'the review of the link',
      );

      expect(reviewed, findsOneWidget, reason: 'warm start reaches the review');
    });

    testWidgets('a_web_link_with_no_one_signed_in_is_dropped', (tester) async {
      platform(TargetPlatform.android);
      final source = _FakeSharedText();
      await launch(tester, source, waitFor: connect, what: 'the welcome');
      expect(connect, findsOneWidget);

      source.deliver(_folder);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      await passWelcome(tester);
      await tester.enterText(find.byType(TextField), 'home.example.org');
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await settleOrFail(
        tester,
        done: () => find.text('Sign in with browser').evaluate().isNotEmpty,
        what: 'the sign-in page',
      );
      await tester.tap(
        find.widgetWithText(FilledButton, 'Sign in with browser'),
      );
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );

      expect(find.byType(NavigationBar), findsOneWidget);
      expect(reviewed, findsNothing);
      expect(find.byType(OpenLinkPage), findsNothing);
    });
  });
}

// A Files link that another tool built as `dev.stube.general:/open?url=<encoded web URL>`
// (mobile-apps task 26.1c). The wrapper rides the same Android intake and the same inbox as a
// shared text, so this file proves the three pieces that are new: the strict reading of the
// wrapper (pure), what Android may hand to the app for it (manifest and Kotlin, as text, since
// there is no Android SDK to build with), and, from the real app root, the cold, warm, signed-out
// and refused journeys. The review screen and the check behind its Open button are the ones of
// 26.1a and 26.1b and are proved in open_link_test.dart.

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
final _wrapped = wrap(_folder);

/// The link another tool builds for [url]: the whole web URL percent-encoded once.
String wrap(String url) =>
    'dev.stube.general:/open?url=${Uri.encodeComponent(url)}';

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
  group('reading the wrapper', () {
    test('the_encoded_web_url_is_what_the_person_reviews', () {
      expect(textToReview(_wrapped), _folder);
    });

    test('a_plain_shared_text_is_reviewed_as_it_is', () {
      for (final text in [
        _folder,
        'Look at this $_folder',
        'https://dev.stube.general/open?url=x',
        'dev.stube.other:/open?url=https%3A%2F%2Fa',
        ' dev.stube.general:/open?url=https%3A%2F%2Fa',
        '',
      ]) {
        expect(textToReview(text), text);
      }
    });

    test('the_url_is_decoded_exactly_once', () {
      // An address whose own query carries an encoded character keeps it.
      const inner = 'https://home.example.org/app/files/folder/x?a=%2F';
      expect(textToReview(wrap(inner)), inner);
    });

    test('non_ascii_is_decoded_as_utf8', () {
      expect(
        textToReview(wrap('https://home.example.org/app/files/Fotos-ä')),
        'https://home.example.org/app/files/Fotos-ä',
      );
    });

    const refused = <String, String>{
      'a_foreign_authority':
          'dev.stube.general://evil/open?url=https%3A%2F%2Fa',
      'an_empty_authority': 'dev.stube.general:///open?url=https%3A%2F%2Fa',
      'another_path': 'dev.stube.general:/launch?url=https%3A%2F%2Fa',
      'a_longer_path': 'dev.stube.general:/open/more?url=https%3A%2F%2Fa',
      'a_trailing_slash': 'dev.stube.general:/open/?url=https%3A%2F%2Fa',
      'a_scheme_in_capitals': 'DEV.STUBE.GENERAL:/open?url=https%3A%2F%2Fa',
      'no_query': 'dev.stube.general:/open',
      'an_empty_url': 'dev.stube.general:/open?url=',
      'another_parameter': 'dev.stube.general:/open?next=https%3A%2F%2Fa',
      'an_extra_parameter': 'dev.stube.general:/open?url=https%3A%2F%2Fa&x=1',
      'a_repeated_url': 'dev.stube.general:/open?url=https%3A%2F%2Fa&url=b',
      'an_extra_parameter_first':
          'dev.stube.general:/open?x=1&url=https%3A%2F%2Fa',
      'a_fragment': 'dev.stube.general:/open?url=https%3A%2F%2Fa#x',
      'an_unencoded_address': 'dev.stube.general:/open?url=https://home/app',
      'a_plus_for_a_space': 'dev.stube.general:/open?url=https%3A%2F%2Fa+b',
      'a_stray_percent': 'dev.stube.general:/open?url=https%3A%2F%2Fa%',
      'a_bad_percent_escape': 'dev.stube.general:/open?url=https%3A%2F%2Fa%zz',
      'malformed_utf8': 'dev.stube.general:/open?url=https%3A%2F%2Fa%ff%fe',
      'a_newline': 'dev.stube.general:/open?url=https%3A%2F%2Fa%0Ab',
      'a_space': 'dev.stube.general:/open?url=https%3A%2F%2Fa%20b',
      'a_tab': 'dev.stube.general:/open?url=https%3A%2F%2Fa%09b',
      'a_nul': 'dev.stube.general:/open?url=https%3A%2F%2Fa%00',
      'a_text_after_it': 'dev.stube.general:/open?url=https%3A%2F%2Fa b',
    };
    for (final MapEntry(:key, :value) in refused.entries) {
      test('refused_$key', () => expect(textToReview(value), isNull));
    }

    test('a_decoded_url_over_the_limit_is_refused_not_cut', () {
      final fits = 'https://home.example.org/${'a' * (2048 - 25)}';
      expect(fits.length, 2048);
      expect(textToReview(wrap(fits)), fits);
      expect(textToReview(wrap('${fits}a')), isNull);
      expect(textToReview(wrap('https://x/${'ä' * 5000}')), isNull);
    });

    test('a_wrapper_inside_a_wrapper_is_not_unwrapped_again', () {
      expect(textToReview(wrap(_wrapped)), _wrapped);
      // The screen's own check then refuses it: it is not an https link.
    });
  });

  group('what Android may hand to the app for it', () {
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
    // The https filter for Files links (26.1e) is proved in open_link_app_links_test.dart.
    final views = [
      for (final f in filters)
        if (f.contains('android.intent.action.VIEW') &&
            !f.contains('android:scheme="https"'))
          f,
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

    test('one_view_filter_takes_this_scheme_and_nothing_else', () {
      expect(views, hasLength(1));
      final view = views.single;
      expect(
        RegExp(r'android:scheme="([^"]+)"').allMatches(view).map((m) => m[1]),
        ['dev.stube.general'],
      );
      expect(view, contains('android.intent.category.DEFAULT'));
      expect(
        view,
        isNot(contains('BROWSABLE')),
        reason: 'a web page cannot start it; a shortcut or another app can',
      );
      for (final unused in ['android:host', 'android:path', 'mimeType']) {
        expect(view, isNot(contains(unused)), reason: unused);
      }
      expect(view, isNot(contains('autoVerify')));
      expect(view, isNot(contains('https')));
    });

    test('the_text_share_filter_is_unchanged', () {
      final sends = [
        for (final f in filters)
          if (f.contains('android.intent.action.SEND')) f,
      ];
      expect(sends, hasLength(1));
      expect(sends.single, contains('android:mimeType="text/plain"'));
      expect(sends.single, isNot(contains('android:scheme')));
    });

    test('oauth_stays_on_the_claimed_https_callback_only', () {
      expect(callback, isNot(contains('dev.stube.general')));
      expect(callback, contains('android:scheme="https"'));
      expect(callback, contains('android:path="/oauth/app-callback/general"'));
      expect(
        RegExp(r'<activity(?!-)\b').allMatches(manifest),
        hasLength(2),
        reason: 'no activity was added for a scheme link',
      );
      expect(
        manifest.split('android:scheme="dev.stube.general"'),
        hasLength(2),
        reason: 'the scheme is declared once, on MainActivity',
      );
      expect(generalOAuthApp.callbackPath, '/oauth/app-callback/general');
    });

    test('flutter_does_not_route_a_link_to_the_navigator_by_itself', () {
      expect(
        manifest,
        contains(
          '<meta-data\n                android:name="flutter_deeplinking_enabled"\n                android:value="false"/>',
        ),
        reason: 'a routed link would skip the review screen',
      );
      expect(
        manifest,
        isNot(
          contains(
            'flutter_deeplinking_enabled"\n                android:value="true"',
          ),
        ),
      );
    });

    test('the_intake_takes_only_the_exact_shape_and_forgets_it', () {
      expect(code, contains('Intent.ACTION_VIEW'));
      expect(code, contains('"dev.stube.general"'));
      expect(code, contains('"/open"'));
      expect(code, contains('authority == null'));
      expect(code, contains('FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY'));
      expect(code, contains('intent.data = null'));
      for (final forbidden in [
        'startActivity',
        'Log.',
        'println',
        'getCallingPackage',
        'referrer',
        'EXTRA_STREAM',
        'clipData',
        'File(',
      ]) {
        expect(code, isNot(contains(forbidden)), reason: forbidden);
      }
    });

    test('an_intent_is_taken_before_flutter_can_route_it', () {
      final offer = activity.indexOf(
        'sharedText?.offer(intent, notify = true)',
      );
      final route = activity.indexOf('super.onNewIntent(intent)');
      expect(offer, greaterThan(-1));
      expect(route, greaterThan(-1));
      expect(
        offer,
        lessThan(route),
        reason: 'super.onNewIntent hands the data to the engine as a route',
      );
    });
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

    /// Starts the app. With [waitFor] (named [what]) the test waits for exactly what it asserts on
    /// next and fails loudly if it never comes, so a slow machine cannot reach an assertion early.
    Future<void> launch(
      WidgetTester tester,
      _FakeSharedText source, {
      Finder? waitFor,
      String what = '',
    }) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        StubeApp(
          httpClient: server.client,
          openStorage: phone.open,
          secrets: phone.secrets,
          browser: signInBrowser,
          webviewCookies: FakeCookieStore(),
          debugServers: false,
          sharedText: source,
          themeMode: ThemeMode.light,
        ),
      );
      if (waitFor != null) {
        await settleOrFail(
          tester,
          done: () => waitFor.evaluate().isNotEmpty,
          what: what,
        );
      } else {
        await settle(tester);
      }
    }

    final reviewed = find.textContaining("Files isn't available here");
    final shell = find.byType(NavigationBar);

    testWidgets('a_scheme_link_that_started_the_app_waits_for_the_account', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);

      await launch(
        tester,
        _FakeSharedText(_wrapped),
        waitFor: reviewed,
        what: 'the review of the link',
      );

      expect(reviewed, findsOneWidget, reason: 'cold start reaches the review');
    });

    testWidgets('a_scheme_link_while_the_app_runs_reaches_the_review', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText();
      await launch(tester, source, waitFor: shell, what: 'the signed-in shell');
      expect(reviewed, findsNothing);

      source.deliver(_wrapped);
      await settleOrFail(
        tester,
        done: () => reviewed.evaluate().isNotEmpty,
        what: 'the review of the link',
      );

      expect(reviewed, findsOneWidget, reason: 'warm start reaches the review');
    });

    testWidgets('a_malformed_scheme_link_shows_nothing_and_is_not_kept', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText();
      await launch(tester, source, waitFor: shell, what: 'the signed-in shell');

      for (final bad in [
        'dev.stube.general://evil/open?url=${Uri.encodeComponent(_folder)}',
        'dev.stube.general:/open?url=${Uri.encodeComponent(_folder)}&url=x',
        'dev.stube.general:/open?url=%zz',
      ]) {
        source.deliver(bad);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
      }

      expect(reviewed, findsNothing);
      expect(find.byType(OpenLinkPage), findsNothing);
      expect(find.byType(NavigationBar), findsOneWidget);
    });

    testWidgets('a_scheme_link_with_no_one_signed_in_is_dropped', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      final source = _FakeSharedText();
      await launch(
        tester,
        source,
        waitFor: find.text('Connect to your Stube'),
        what: 'the welcome',
      );
      expect(find.text('Connect to your Stube'), findsOneWidget);

      source.deliver(_wrapped);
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

    testWidgets('a_text_share_still_works_beside_a_scheme_link', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText(_folder);

      await launch(
        tester,
        source,
        waitFor: reviewed,
        what: 'the review of the link',
      );

      expect(reviewed, findsOneWidget);
    });
  });
}

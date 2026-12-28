import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/incoming_links.dart';
import 'package:general/main.dart';
import 'package:general/shared_link.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';

/// The two link intakes, Android's reviewed one and iOS's opened one, wired into the one real app
/// root (mobile-apps tasks 26.1c and 26.1d). The sources are fakes, so the platform is Android
/// throughout: iOS's storage check needs the Runner. A link nobody can use yet is dropped by
/// both, so neither can reach whoever signs in later.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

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

  const wrapper = 'dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org';
  final delivered = find.textContaining("can't open this link in Hub yet");
  final noFiles = find.textContaining("Files isn't available here");

  /// Starts the app and waits for [waitFor] (named [what]), what the test asserts on next, and
  /// fails loudly if it never comes, so a slow machine cannot reach the assertion early.
  Future<void> launch(
    WidgetTester tester, {
    required Finder waitFor,
    required String what,
    _Links? links,
    _Shared? shared,
    List<Uri>? opened,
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
        linkSource: links,
        openInBrowser: (url) async {
          opened?.add(url);
          return true;
        },
        sharedText: shared ?? _Shared(),
        themeMode: ThemeMode.light,
      ),
    );
    await settleOrFail(
      tester,
      done: () => waitFor.evaluate().isNotEmpty,
      what: what,
    );
  }

  Future<void> signIn(WidgetTester tester) async {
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
    await settleOrFail(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
  }

  testWidgets(
    'signed_out_universal_link_never_reaches_the_browser_after_sign_in',
    (tester) async {
      platform(TargetPlatform.android);
      final links = _Links();
      final opened = <Uri>[];
      await launch(
        tester,
        links: links,
        opened: opened,
        waitFor: find.text('Connect to your Stube'),
        what: 'the welcome',
      );
      expect(find.text('Connect to your Stube'), findsOneWidget);
      links.arrive('https://home.example.org/app/music');
      await tester.pump();
      await signIn(tester);
      await tester.pumpAndSettle();
      expect(opened, isEmpty);
      links.arrive('https://home.example.org/app/music');
      await settle(tester, done: () => opened.isNotEmpty);
      expect(opened.single.path, '/app/music');
    },
  );

  testWidgets(
    'an_ios_link_with_no_one_signed_in_is_dropped_not_kept_for_later',
    (tester) async {
      platform(TargetPlatform.android);
      final links = _Links();
      await launch(
        tester,
        links: links,
        waitFor: find.text('Connect to your Stube'),
        what: 'the welcome',
      );
      expect(find.text('Connect to your Stube'), findsOneWidget);

      links.arrive(wrapper);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      await signIn(tester);

      expect(find.byType(NavigationBar), findsOneWidget);
      expect(delivered, findsNothing, reason: 'the earlier link is gone');
      expect(noFiles, findsNothing);
    },
  );

  testWidgets(
    'an_ios_link_that_started_the_app_waits_for_the_restored_account',
    (tester) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);

      await launch(
        tester,
        links: _Links(waiting: wrapper),
        waitFor: delivered,
        what: 'the delivered link',
      );

      expect(delivered, findsOneWidget);
    },
  );

  testWidgets('an_android_share_and_an_ios_link_each_use_their_own_intake', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    await real(tester, phone.seed);
    final links = _Links();
    final shared = _Shared();
    await launch(
      tester,
      links: links,
      shared: shared,
      waitFor: find.byType(NavigationBar),
      what: 'the signed-in shell',
    );

    // Android's channel never carries an iOS link and iOS's never carries a share.
    shared.share(wrapper);
    await settle(tester, done: () => noFiles.evaluate().isNotEmpty);

    expect(noFiles, findsOneWidget, reason: 'Android reviews, so it waits');
    expect(delivered, findsNothing, reason: 'nothing reached the iOS check');
    expect(links.delivered, isEmpty);
  });
}

/// Stands where the iOS Runner's channel is.
class _Links implements LinkSource {
  _Links({this.waiting});

  String? waiting;
  final delivered = <String>[];
  void Function(String link)? _onLink;

  @override
  Future<void> listen(void Function(String link) onLink) async {
    _onLink = onLink;
    final link = waiting;
    waiting = null;
    if (link != null) onLink(link);
  }

  void arrive(String link) {
    delivered.add(link);
    _onLink?.call(link);
  }
}

/// Stands where the Android intake is.
class _Shared implements SharedTextSource {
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

  void share(String text) {
    waiting = text;
    _arrivals.add(null);
  }
}

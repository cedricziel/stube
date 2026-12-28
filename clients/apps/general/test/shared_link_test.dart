// A link shared to Hub from another app (mobile-apps task 26.1b). The shell-level journey, with
// the review screen and the check, is in open_link_test.dart; this file proves the pieces around
// it: what Android may hand to the app, the app root's rule for when a shared text may be kept,
// and the channel the text comes through.

import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:general/open_link_page.dart';
import 'package:general/shared_link.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';

const _channel = MethodChannel('dev.stube.general/shared_text');

String _read(String path) => File(path).readAsStringSync();

/// A source the test fills, standing where the Android intake is.
class _FakeSharedText implements SharedTextSource {
  _FakeSharedText([this.waiting]);

  String? waiting;
  int takes = 0;
  Completer<void>? delay;
  final _arrivals = StreamController<void>.broadcast();

  @override
  Stream<void> get arrivals => _arrivals.stream;

  @override
  Future<String?> take() async {
    takes++;
    final text = waiting;
    waiting = null;
    if (delay != null) await delay!.future;
    return text;
  }

  /// Another app shares [text] while Hub runs.
  void share(String text) {
    waiting = text;
    _arrivals.add(null);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('what Android may hand to the app', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');
    final main = RegExp(
      r'<activity\s+android:name="\.MainActivity"[\s\S]*?</activity>',
    ).firstMatch(manifest)!.group(0)!;
    final filters = RegExp(r'<intent-filter[\s\S]*?</intent-filter>')
        .allMatches(main)
        .map((m) => m.group(0)!)
        .toList();

    test('hub_takes_one_send_of_plain_text_and_nothing_else_from_a_share', () {
      final sends = [
        for (final f in filters)
          if (f.contains('android.intent.action.SEND')) f,
      ];
      expect(sends, hasLength(1));
      expect(
        RegExp(r'android:mimeType="([^"]+)"')
            .allMatches(sends.single)
            .map((m) => m[1]),
        ['text/plain'],
        reason: 'PDFs use a separate alias',
      );
      expect(
        main,
        isNot(contains('SEND_MULTIPLE')),
        reason: 'multiple PDFs use the file share alias',
      );
      expect(sends.single, contains('android.intent.category.DEFAULT'));
      expect(sends.single, isNot(contains('BROWSABLE')));
    });

    test('the_native_intake_reads_text_only_and_logs_and_launches_nothing', () {
      final source = _read(
        'android/app/src/main/kotlin/dev/stube/general/SharedText.kt',
      );
      final code = source.replaceAll(RegExp(r'/\*[\s\S]*?\*/'), '');
      expect(code, contains('Intent.ACTION_SEND'));
      expect(code, contains('"text/plain"'));
      for (final forbidden in [
        'EXTRA_STREAM',
        'clipData',
        'startActivity',
        'Log.',
        'println',
        'SharedPreferences',
        'File(',
      ]) {
        expect(code, isNot(contains(forbidden)), reason: forbidden);
      }
      expect(
        code,
        contains('FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY'),
        reason: 'an old intent from Recents is not a new share',
      );
      final activity = _read(
        'android/app/src/main/kotlin/dev/stube/general/MainActivity.kt',
      );
      expect(activity, contains('savedInstanceState == null'));
      expect(activity, contains('onNewIntent'));
    });
  });

  group('the channel', () {
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

    test('take_returns_the_shared_text_once_the_platform_forgot_it', () async {
      var waiting = 'https://home.example.org/app/files/folder/x';
      messenger.setMockMethodCallHandler(_channel, (call) async {
        expect(call.method, 'take');
        final text = waiting;
        waiting = '';
        return text.isEmpty ? null : text;
      });
      final source = PlatformSharedText();

      expect(
        await source.take(),
        'https://home.example.org/app/files/folder/x',
      );
      expect(await source.take(), isNull);
    });

    test('a_platform_without_the_intake_has_nothing_to_take', () async {
      messenger.setMockMethodCallHandler(_channel, null);
      expect(await PlatformSharedText().take(), isNull);
    });

    test('a_share_while_the_app_runs_is_announced_without_its_text', () async {
      final source = PlatformSharedText();
      final arrived = source.arrivals.first;

      await messenger.handlePlatformMessage(
        _channel.name,
        const StandardMethodCodec().encodeMethodCall(
          const MethodCall('arrived'),
        ),
        (_) {},
      );

      await arrived.timeout(const Duration(seconds: 1));
    });
  });

  group('the inbox', () {
    test('a_newer_text_replaces_an_older_one_and_taking_forgets_it', () {
      final inbox = SharedLinkInbox();
      var heard = 0;
      inbox.addListener(() => heard++);

      inbox
        ..offer('one')
        ..offer('two');

      expect(heard, 2);
      expect(inbox.take(), 'two');
      expect(inbox.take(), isNull);
      expect(inbox.hasPending, isFalse);
    });

    test('a_late_share_is_dropped_after_a_household_change', () async {
      final inbox = SharedLinkInbox();
      final gate = Completer<void>();
      final source = _FakeSharedText('previous household')..delay = gate;
      final delivery = inbox.receive(source);
      inbox.clear();
      inbox.offer('current household');
      gate.complete();
      await delivery;
      expect(inbox.take(), 'current household');
    });

    test('clearing_drops_a_waiting_text', () {
      final inbox = SharedLinkInbox()..offer('one');
      inbox.clear();
      expect(inbox.take(), isNull);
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

    /// The app root with Files not hosted, so a delivered share ends in a plain, observable
    /// message instead of a web page.
    /// Starts the app and waits for [waitFor] (named [what]), what the test asserts on next, and
    /// fails loudly if it never comes, so a slow machine cannot reach the assertion early.
    Future<void> launch(
      WidgetTester tester,
      _FakeSharedText source, {
      required Finder waitFor,
      required String what,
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
      await settleOrFail(
        tester,
        done: () => waitFor.evaluate().isNotEmpty,
        what: what,
      );
    }

    final delivered = find.textContaining("Files isn't available here");

    testWidgets('a_share_that_started_the_app_waits_for_the_restored_account', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText('https://home.example.org/app/files/x');

      await launch(
        tester,
        source,
        waitFor: delivered,
        what: 'the delivered share',
      );

      expect(delivered, findsOneWidget);
      expect(source.waiting, isNull, reason: 'taken once');
    });

    testWidgets('a_share_while_signed_in_reaches_the_open_screen', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText();
      await launch(
        tester,
        source,
        waitFor: find.byType(NavigationBar),
        what: 'the signed-in shell',
      );
      expect(delivered, findsNothing);

      source.share('https://home.example.org/app/files/x');
      await settle(tester, done: () => delivered.evaluate().isNotEmpty);

      expect(delivered, findsOneWidget);
    });

    testWidgets('a_share_with_no_one_signed_in_is_dropped_not_kept_for_later', (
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

      source.share('https://home.example.org/app/files/x');
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 50));
      expect(delivered, findsNothing);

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
      expect(delivered, findsNothing, reason: 'the earlier share is gone');
      expect(find.byType(OpenLinkPage), findsNothing);
    });

    testWidgets('a_share_in_the_background_is_taken_when_the_app_returns', (
      tester,
    ) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      final source = _FakeSharedText();
      await launch(
        tester,
        source,
        waitFor: find.byType(NavigationBar),
        what: 'the signed-in shell',
      );

      source.waiting = 'https://home.example.org/app/files/x';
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
      await settle(tester, done: () => delivered.evaluate().isNotEmpty);

      expect(delivered, findsOneWidget);
    });
  });
}

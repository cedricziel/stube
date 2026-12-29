import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/texts/en.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';

void main() {
  group('WebSessionCleanup', () {
    late FakeCookieStore cookies;
    late WebSessionCleanup cleanup;

    setUp(() {
      cookies = FakeCookieStore();
      cleanup = WebSessionCleanup(
        cookies,
        timeout: const Duration(milliseconds: 50),
      );
    });

    test('a_clear_empties_the_store_and_leaves_nothing_pending', () async {
      expect(await cleanup.clear(), isTrue);

      expect(cookies.clears, 1);
      expect(cleanup.pending, isFalse);
    });

    test('a_failed_clear_is_tried_once_more', () async {
      cookies.failures = 1;

      expect(await cleanup.clear(), isTrue);

      expect(cookies.clears, 2);
      expect(cleanup.pending, isFalse);
    });

    test('a_clear_that_keeps_failing_stays_pending_and_never_throws', () async {
      cookies.failures = 2;

      expect(await cleanup.clear(), isFalse);

      expect(cookies.clears, 2);
      expect(cleanup.pending, isTrue);
    });

    test('a_clear_that_stalls_is_given_up_and_stays_pending', () async {
      cookies.stalls = true;

      expect(await cleanup.clear(), isFalse);

      expect(cleanup.pending, isTrue);
    });

    test('settle_clears_only_what_an_earlier_clear_left', () async {
      expect(await cleanup.settle(), isTrue);
      expect(
        cookies.clears,
        0,
        reason: 'nothing was left, so nothing is wiped',
      );

      cookies.failures = 2;
      await cleanup.clear();
      expect(cleanup.pending, isTrue);

      expect(await cleanup.settle(), isTrue);
      expect(cookies.clears, 3);
      expect(cleanup.pending, isFalse);
    });

    test('clears_run_one_after_another', () async {
      final gate = cookies.hold = Completer<void>();
      final first = cleanup.clear();
      final second = cleanup.clear();
      await Future<void>.delayed(const Duration(milliseconds: 10));
      expect(cookies.clears, 1, reason: 'the second waits for the first');

      gate.complete();
      expect(await first, isTrue);
      expect(await second, isTrue);
      expect(cookies.clears, 2);
    });

    test('the_sign_out_hook_clears_and_swallows_a_failure', () async {
      final account = AccountRecord(
        server: Uri.parse(home),
        accountId: subject,
      );
      await cleanup.hooks.clearWebviewCookies(account);
      expect(cookies.clears, 1);

      cookies.failures = 2;
      await cleanup.hooks.clearWebviewCookies(account);
      expect(cleanup.pending, isTrue);
    });

    test(
      'the_notice_names_a_pending_clear_and_keeps_any_other_notice',
      () async {
        expect(cleanup.withNotice(null, const EnglishHubTexts()), isNull);
        expect(
          cleanup.withNotice('Sign in again.', const EnglishHubTexts()),
          'Sign in again.',
        );

        cookies.failures = 2;
        await cleanup.clear();

        expect(
          cleanup.withNotice(null, const EnglishHubTexts()),
          contains("couldn't be removed"),
        );
        expect(
          cleanup.withNotice('Sign in again.', const EnglishHubTexts()),
          startsWith('Sign in again. '),
        );
      },
    );
  });

  group('in the shell', () {
    late Phone phone;
    late HouseholdServer server;
    late FakeCookieStore cookies;
    late WebSessionCleanup cleanup;
    late AccountSession session;
    late AccountSessions sessions;
    final signedOut = <String?>[];

    setUp(() async {
      phone = await Phone.create();
      server = HouseholdServer();
      cookies = FakeCookieStore();
      cleanup = WebSessionCleanup(cookies);
      final signedIn = await signInTo(
        phone,
        server.client,
        hooks: cleanup.hooks,
        signOutLockTimeout: const Duration(milliseconds: 150),
      );
      session = signedIn.session;
      sessions = signedIn.sessions;
      signedOut.clear();
    });

    tearDown(() => phone.dispose());

    Future<void> open(WidgetTester tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server.client,
            webSession: cleanup,
            onSignInAgain: () {},
            onSignedOut: (_, notice) => signedOut.add(notice),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Settings'),
        ),
      );
      await settle(
        tester,
        done: () => find.text('Household').evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
    }

    Future<void> switchTo(WidgetTester tester, String name) async {
      await tester.tap(find.text('Household'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: find.byType(StubeSheet), matching: find.text(name)),
      );
      await tester.pump();
      await settle(
        tester,
        done: () =>
            find.textContaining('Switching to').evaluate().isEmpty &&
            find.byType(StubeLoading).evaluate().isEmpty,
      );
      await tester.pumpAndSettle();
    }

    Future<void> signOut(WidgetTester tester) async {
      await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settle(
        tester,
        done: () =>
            signedOut.isNotEmpty ||
            find.textContaining('Try again').evaluate().isNotEmpty,
      );
      await tester.pumpAndSettle();
    }

    bool keepsSignIn() =>
        phone.secrets.values.keys.any((k) => k.startsWith('stube.refresh.'));

    testWidgets('sign_out_blocks_module_navigation_until_cleanup_finishes', (
      tester,
    ) async {
      await open(tester);
      final gate = cookies.hold = Completer<void>();
      final files = tester.getCenter(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Files'),
        ),
      );
      await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settle(tester, done: () => cookies.clears == 1);
      await tester.tapAt(files);
      await tester.pump();
      gate.complete();
      await settle(tester, done: () => signedOut.isNotEmpty);
      expect(signedOut, [null]);
      expect(find.text('Open in browser'), findsNothing);
    });

    testWidgets('actual_sign_out_clears_the_webview_cookies', (tester) async {
      await open(tester);
      expect(cookies.clears, 0, reason: 'opening the app wipes nothing');

      await signOut(tester);

      expect(signedOut, [null]);
      expect(cookies.clears, 1);
      expect(cleanup.pending, isFalse);
      expect(keepsSignIn(), isFalse);
    });

    testWidgets('a_sign_out_whose_clear_fails_is_still_signed_out', (
      tester,
    ) async {
      cookies.failures = 2;
      await open(tester);

      await signOut(tester);

      expect(signedOut, [null], reason: 'the person is signed out regardless');
      expect(cleanup.pending, isTrue);
      expect(keepsSignIn(), isFalse);
    });

    testWidgets('a_blocked_sign_out_leaves_the_session_and_its_cookies', (
      tester,
    ) async {
      await open(tester);
      final lock = File(
        '${phone.accounts.path}/locks/'
        '${base64Url.encode(utf8.encode(session.record.accountKey)).replaceAll('=', '')}.lock',
      );
      await real(tester, () => lock.writeAsString('another task'));

      await signOut(tester);

      expect(signedOut, isEmpty);
      expect(cookies.clears, 0);
      expect(keepsSignIn(), isTrue);
      expect(find.textContaining('another task'), findsOneWidget);
    });

    testWidgets('a_sign_out_that_cannot_remove_the_secret_keeps_the_cookies', (
      tester,
    ) async {
      await open(tester);
      phone.secrets.failDeletes = true;

      await signOut(tester);

      expect(signedOut, isEmpty);
      expect(cookies.clears, 0);
      expect(cleanup.pending, isFalse);
    });

    testWidgets('a_successful_switch_clears_the_old_households_web_session', (
      tester,
    ) async {
      await open(tester);

      await switchTo(tester, 'Cabin');

      expect(server.exchanges, [cabinId]);
      expect(cookies.clears, 1);
      expect(find.text('Switched to Cabin'), findsOneWidget);
      expect(keepsSignIn(), isTrue, reason: 'the sign-in itself is kept');
    });

    testWidgets('the_old_page_stays_covered_until_the_cookies_are_cleared', (
      tester,
    ) async {
      await open(tester);
      cookies.hold = Completer<void>();
      final gate = cookies.hold!;

      await tester.tap(find.text('Household'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(StubeSheet),
          matching: find.text('Cabin'),
        ),
      );
      await settle(tester, done: () => cookies.clears == 1);
      await tester.pump();

      expect(find.text('Switching to Cabin…'), findsOneWidget);

      gate.complete();
      await settle(
        tester,
        done: () => find.text('Switching to Cabin…').evaluate().isEmpty,
      );
      await tester.pumpAndSettle();
      expect(find.text('Switched to Cabin'), findsOneWidget);
    });

    testWidgets('a_switch_whose_clear_fails_still_switches_and_says_so', (
      tester,
    ) async {
      cookies.failures = 2;
      await open(tester);

      await switchTo(tester, 'Cabin');

      expect(server.exchanges, [cabinId]);
      expect(cleanup.pending, isTrue);
      expect(find.textContaining('Switched to Cabin'), findsOneWidget);
      expect(find.textContaining("couldn't be removed"), findsOneWidget);
    });

    testWidgets('a_refused_switch_clears_nothing_and_stays_usable', (
      tester,
    ) async {
      server.exchangeRefusal = (status: 400, error: 'invalid_target');
      await open(tester);

      await switchTo(tester, 'Cabin');

      expect(cookies.clears, 0);
      expect(find.text('Flat'), findsOneWidget);
      expect(find.text('Sign out'), findsOneWidget);
    });

    testWidgets('a_failed_switch_clears_nothing_and_stays_usable', (
      tester,
    ) async {
      server.exchangeRefusal = (status: 503, error: 'temporarily_unavailable');
      await open(tester);

      await switchTo(tester, 'Cabin');

      expect(cookies.clears, 0);
      expect(find.text('Flat'), findsOneWidget);
    });

    testWidgets('choosing_the_current_household_clears_nothing', (
      tester,
    ) async {
      await open(tester);

      await switchTo(tester, 'Flat');

      expect(cookies.clears, 0);
      expect(server.exchanges, isEmpty);
    });

    testWidgets('a_pending_clear_is_retried_when_the_shell_opens', (
      tester,
    ) async {
      cookies.failures = 2;
      await real(tester, cleanup.clear);
      expect(cleanup.pending, isTrue);
      final before = cookies.clears;

      await open(tester);

      expect(cleanup.pending, isFalse);
      expect(cookies.clears, before + 1);
    });
  });
}

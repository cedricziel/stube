import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';

/// Sessions whose sign-in is kept, or refused for [refuse].
class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.refuse)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final AdoptFailure? refuse;

  @override
  Future<AdoptResult> adopt(
    Server server,
    SignInSucceeded result, {
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async {
    final failure = refuse;
    return failure != null
        ? AdoptFailed(failure)
        : super.adopt(
            server,
            result,
            isCurrent: isCurrent,
            onCommitAccepted: onCommitAccepted,
          );
  }
}

void main() {
  late JsonWebKey key;
  late Phone phone;
  late FakeBrowser browser;
  late FakeServer server;
  AdoptFailure? refuse;
  late List<String> logged;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    phone = await Phone.create();
    browser = FakeBrowser();
    server = FakeServer(key)..browser = browser;
    refuse = null;
    logged = [];
  });

  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;
  final alexKey = accountKeyFor(Uri.parse(home), subject);

  /// A saved, checked server the person chose to follow and has not signed in to.
  Future<void> followHome(WidgetTester tester) async {
    await real(tester, () => phone.seed(signIn: false));
    selectionFile().writeAsStringSync(
      jsonEncode({'account': null, 'pendingServer': home}),
    );
  }

  Future<void> pumpApp(WidgetTester tester) async {
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        lockTimeout: const Duration(milliseconds: 500),
        selectionLog: logged.add,
        createSessions: (base) => _Sessions(base, phone.secrets, refuse),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder signIn() => find.widgetWithText(FilledButton, 'Sign in');
  Finder textButton(String label) => find.widgetWithText(TextButton, label);
  bool signedInAsAlex() =>
      find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty;

  /// Taps Sign in and waits until [said] shows.
  Future<void> attempt(WidgetTester tester, String said) async {
    await tester.tap(signIn());
    await settle(tester, done: () => text(said).evaluate().isNotEmpty);
    await elapse(tester);
  }

  /// What an attempt that ended without an account must leave: the words once and read out, the
  /// selection, the files and the secrets as they were, the step's exits, and focus on Sign in.
  Future<void> expectNothingChanged(
    WidgetTester tester,
    String said, {
    required String selection,
    required Map<String, String> files,
    required Map<String, String> secrets,
  }) async {
    expect(text(said), findsOneWidget);
    expectLiveNotice(tester, said);
    expect(find.textContaining('SENTINEL'), findsNothing);
    expect(find.textContaining('/data/'), findsNothing);
    expect(find.textContaining('evil.example'), findsNothing);
    expect(
      logged,
      isEmpty,
      reason: 'an attempt that ends says so on screen only',
    );
    for (final secret in [
      'code-1',
      browser.opened.last.queryParameters['state']!,
      browser.opened.last.queryParameters['code_challenge']!,
      refreshToken,
      accessToken,
      'session-1',
    ]) {
      expect(said, isNot(contains(secret)), reason: 'notices carry no secret');
      expect(logged.join(), isNot(contains(secret)));
    }
    expect(said, isNot(contains('http')));
    expect(said, isNot(contains('?')));
    expect(selectionFile().readAsStringSync(), selection);
    expect(phone.files(), files);
    expect(phone.secrets.values, secrets);
    expect(
      textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
      findsOneWidget,
    );
    expect(textButton('Use a different address'), findsOneWidget);
    expect(tester.widget<FilledButton>(signIn()).onPressed, isNotNull);
    final focused = FocusManager.instance.primaryFocus!.context!;
    expect(
      find.descendant(
        of: find.byElementPredicate((e) => e == focused),
        matching: find.text('Sign in'),
      ),
      findsOneWidget,
      reason: 'focus is back on Sign in',
    );
  }

  group('a sign-in the server ends', () {
    final problems = <String, (void Function(FakeBrowser, FakeServer), String)>{
      'state_mismatch': (
        (b, s) => b.answer = FakeBrowser.wrongState,
        "That sign-in didn't match this one, so nothing was kept. Try again.",
      ),
      'issuer_mismatch': (
        (b, s) => b.answer = FakeBrowser.otherIssuer,
        'That sign-in came from somewhere else, so nothing was kept. Try again, or use a different address.',
      ),
      'access_denied': (
        (b, s) => b.answer = FakeBrowser.refused('access_denied'),
        "The server didn't let you in. Try again, or ask whoever runs it.",
      ),
      'authorization_failed': (
        (b, s) => b.answer = FakeBrowser.refused('server_error'),
        "The server couldn't start the sign-in. Try again.",
      ),
      'token_request_failed': (
        (b, s) => s.tokenStatus = 500,
        "The server didn't finish the sign-in. Try again.",
      ),
      'invalid_id_token': (
        (b, s) => s.wrongNonce = true,
        "The server's answer couldn't be trusted, so nothing was kept. Try again, or use a different address.",
      ),
    };

    for (final entry in problems.entries) {
      testWidgets('${entry.key}_says_so_and_keeps_nothing', (tester) async {
        final semantics = tester.ensureSemantics();
        await followHome(tester);
        await pumpApp(tester);
        final (setup, said) = entry.value;
        setup(browser, server);
        final selection = selectionFile().readAsStringSync();
        final files = phone.files();
        final secrets = Map.of(phone.secrets.values);

        await attempt(tester, said);

        await expectNothingChanged(
          tester,
          said,
          selection: selection,
          files: files,
          secrets: secrets,
        );
        semantics.dispose();
      });
    }
  });

  testWidgets('native_launch_failure_shows_safe_diagnostic_and_keeps_nothing', (
    tester,
  ) async {
    const said =
        "The system couldn't start sign-in. Return to Stube and try again. "
        '[AUTH_SESSION_START_REJECTED]';
    await followHome(tester);
    browser.failure = const BrowserAuthenticationException(
      BrowserAuthenticationFailure.sessionStartRejected,
    );
    await pumpApp(tester);
    final selection = selectionFile().readAsStringSync();
    final files = phone.files();
    final secrets = Map.of(phone.secrets.values);

    await attempt(tester, said);

    await expectNothingChanged(
      tester,
      said,
      selection: selection,
      files: files,
      secrets: secrets,
    );
  });

  testWidgets(
    'native_cancellation_shows_neutral_diagnostic_and_keeps_nothing',
    (tester) async {
      const said =
          "Sign-in didn't complete. Try again if you still want to sign in. "
          '[AUTH_SESSION_CANCELLED]';
      await followHome(tester);
      browser.failure = const BrowserAuthenticationException(
        BrowserAuthenticationFailure.sessionCancelled,
      );
      await pumpApp(tester);
      final selection = selectionFile().readAsStringSync();
      final files = phone.files();
      final secrets = Map.of(phone.secrets.values);

      await attempt(tester, said);

      await expectNothingChanged(
        tester,
        said,
        selection: selection,
        files: files,
        secrets: secrets,
      );
    },
  );

  group('a sign-in this phone cannot keep', () {
    final copies = <AdoptFailure, String>{
      AdoptFailure.serverNotReady: "This server's sign-in setup isn't ready. Try again, or use a different address.",
      AdoptFailure.issuerMismatch: "This server's sign-in doesn't match its address, so nothing was kept. Use a different address.",
      AdoptFailure.noRefreshToken: "The server wouldn't keep you signed in, so nothing was kept. Try again.",
      AdoptFailure.invalidAccount: "The server didn't say who signed in, so nothing was kept. Try again.",
      AdoptFailure.accountLocked:
          'Another task is signing in to this account. Try again in a moment.',
      AdoptFailure.storageUnavailable:
          "Couldn't use this phone's storage to keep your sign-in. Try again.",
      AdoptFailure.accountNotSaved:
          "Couldn't save your sign-in on this phone. Try again.",
      AdoptFailure.inconsistent:
          "Your sign-in couldn't be kept cleanly. Try again to finish it.",
      AdoptFailure.abandoned: 'That sign-in ended before it could be kept.',
    };

    test('every_reason_has_its_own_words', () {
      expect(copies.keys.toSet(), AdoptFailure.values.toSet());
      expect(copies.values.toSet(), hasLength(AdoptFailure.values.length));
    });

    for (final entry in copies.entries) {
      testWidgets('${entry.key.name}_says_so_and_keeps_nothing', (
        tester,
      ) async {
        final semantics = tester.ensureSemantics();
        await followHome(tester);
        refuse = entry.key;
        await pumpApp(tester);
        final selection = selectionFile().readAsStringSync();
        final files = phone.files();
        final secrets = Map.of(phone.secrets.values);

        await attempt(tester, entry.value);

        await expectNothingChanged(
          tester,
          entry.value,
          selection: selection,
          files: files,
          secrets: secrets,
        );
        semantics.dispose();
      });
    }
  });

  group('an incomplete browser flow', () {
    testWidgets('offers another try and changes nothing', (tester) async {
      final semantics = tester.ensureSemantics();
      await followHome(tester);
      await pumpApp(tester);
      browser.answer = FakeBrowser.close;
      final selection = selectionFile().readAsStringSync();
      final files = phone.files();
      final secrets = Map.of(phone.secrets.values);

      const said =
          "Sign-in didn't complete. Try again if you still want to sign in.";
      await attempt(tester, said);

      await expectNothingChanged(
        tester,
        said,
        selection: selection,
        files: files,
        secrets: secrets,
      );
      expect(server.tokenRequests, isEmpty);
      semantics.dispose();
    });

    testWidgets('a_restart_and_a_later_sign_in_selects_the_new_account', (
      tester,
    ) async {
      await followHome(tester);
      await pumpApp(tester);
      browser.answer = FakeBrowser.close;
      const said =
          "Sign-in didn't complete. Try again if you still want to sign in.";
      await attempt(tester, said);
      expect(text(said), findsOneWidget);
      expect(
        stored()['pendingServer'],
        home,
        reason: 'cancelling is not leaving',
      );

      await tester.pumpWidget(const SizedBox());
      browser.answer = FakeBrowser.approve;
      await pumpApp(tester);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
        reason: 'still followed',
      );
      await tester.tap(signIn());
      await settle(tester, done: signedInAsAlex);
      await elapse(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      await settleOrFail(
        tester,
        done: () =>
            stored()['account'] == alexKey.toString() &&
            stored()['pendingServer'] == null,
        what: 'the signed-in account to reach the selection file',
      );
      expect(stored(), {'account': alexKey.toString(), 'pendingServer': null});
    });
  });

  group('trying again', () {
    testWidgets('after_a_failure_the_next_attempt_can_finish', (tester) async {
      await followHome(tester);
      await pumpApp(tester);
      browser.answer = FakeBrowser.wrongState;
      await attempt(
        tester,
        "That sign-in didn't match this one, so nothing was kept. Try again.",
      );

      browser.answer = FakeBrowser.approve;
      await tester.tap(signIn());
      await settle(tester, done: signedInAsAlex);
      await elapse(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(browser.opened, hasLength(2));
      await settleOrFail(
        tester,
        done: () =>
            stored()['account'] == alexKey.toString() &&
            stored()['pendingServer'] == null,
        what: 'the signed-in account to reach the selection file',
      );
      expect(stored(), {'account': alexKey.toString(), 'pendingServer': null});
    });

    testWidgets('a_new_attempt_clears_the_last_words', (tester) async {
      await followHome(tester);
      await pumpApp(tester);
      browser.answer = FakeBrowser.close;
      const said =
          "Sign-in didn't complete. Try again if you still want to sign in.";
      await attempt(tester, said);
      expect(text(said), findsOneWidget);
      browser.gate = Completer<void>();

      await tester.tap(signIn());
      await tester.pump();

      expect(browser.opened, hasLength(2), reason: 'the retry started');
      expect(text(said), findsNothing);
      expect(tester.widget<FilledButton>(signIn()).onPressed, isNull);
      browser.gate!.complete();
      await settle(tester, done: () => text(said).evaluate().isNotEmpty);
      await elapse(tester);

      expect(text(said), findsOneWidget);
      expect(tester.widget<FilledButton>(signIn()).onPressed, isNotNull);
    });
  });

  group('while the browser is open', () {
    testWidgets('a_second_tap_opens_nothing_and_sign_in_waits', (tester) async {
      await followHome(tester);
      await pumpApp(tester);
      browser.gate = Completer<void>();

      await tester.tap(signIn());
      await tester.pump();
      await tester.tap(signIn(), warnIfMissed: false);
      await tester.pump();

      expect(
        browser.opened,
        hasLength(1),
        reason: 'a second tap opens nothing',
      );
      expect(tester.widget<FilledButton>(signIn()).onPressed, isNull);

      browser.gate!.complete();
      await settle(tester, done: signedInAsAlex);
      await elapse(tester);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(browser.opened, hasLength(1));
    });

    testWidgets('two_taps_in_the_same_frame_open_one_browser', (tester) async {
      await followHome(tester);
      await pumpApp(tester);
      browser.gate = Completer<void>();

      await tester.tap(signIn());
      await tester.tap(signIn(), warnIfMissed: false);
      await tester.pump();

      expect(browser.opened, hasLength(1));
      browser.gate!.complete();
      await settle(tester, done: signedInAsAlex);
      await elapse(tester);
      expect(browser.opened, hasLength(1));
      expect(server.tokenRequests, hasLength(1));
    });
  });
}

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

const _failed =
    "The server wouldn't keep you signed in, so nothing was kept. Try again.";
const _notRemembered =
    "Signed in. This phone couldn't save which account to open next time.";

/// Sessions whose sign-in is kept or refused as the test says.
class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.refuse)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final bool refuse;

  @override
  Future<AdoptResult> adopt(
    Server server,
    SignInSucceeded result, {
    bool Function()? isCurrent,
    FutureOr<void> Function()? onCommitAccepted,
  }) async => refuse
      ? const AdoptFailed(AdoptFailure.noRefreshToken)
      : super.adopt(
          server,
          result,
          isCurrent: isCurrent,
          onCommitAccepted: onCommitAccepted,
        );
}

void main() {
  late JsonWebKey key;
  late Phone phone;
  late FakeBrowser browser;
  late FakeServer server;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    phone = await Phone.create();
    browser = FakeBrowser();
    server = FakeServer(key)..browser = browser;
  });

  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;
  final alexKey = accountKeyFor(Uri.parse(home), subject);

  /// A saved, checked server the person chose to follow and has not signed in to.
  Future<void> followHome(WidgetTester tester, {String? account}) async {
    await real(tester, () => phone.seed(signIn: false));
    selectionFile().writeAsStringSync(
      jsonEncode({'account': account, 'pendingServer': home}),
    );
  }

  Future<void> pumpApp(
    WidgetTester tester, {
    bool refuseAdopt = false,
    Future<void> Function(File, String)? write,
    List<String>? log,
  }) async {
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        lockTimeout: const Duration(milliseconds: 500),
        selectionWrite: write,
        selectionLog: log?.add,
        createSessions: (base) => _Sessions(base, phone.secrets, refuseAdopt),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder button(String label) => find.widgetWithText(FilledButton, label);

  Future<void> tapSignIn(
    WidgetTester tester,
    bool Function() done, {
    String label = 'Sign in',
  }) async {
    await tester.tap(button(label));
    await settle(tester, done: done);
    await elapse(tester);
  }

  bool signedInAsAlex() =>
      find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty;

  group('signing in from the sign-in step', () {
    testWidgets('opens_the_browser_and_lands_on_the_signed_in_screen', (
      tester,
    ) async {
      await followHome(tester);
      await pumpApp(tester);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );

      await tapSignIn(tester, signedInAsAlex);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      final request = browser.opened.single;
      expect(request.origin, home);
      expect(request.path, '/oauth/authorize');
      expect(request.queryParameters['client_id'], appClientId);
      expect(
        request.queryParameters['redirect_uri'],
        'dev.stube.photos.auth:/oauth/callback',
      );
      expect(request.queryParameters['code_challenge_method'], 'S256');
      expect(
        request.queryParameters['scope'],
        allOf(contains('offline_access'), isNot(contains('instance:admin'))),
      );
      expect(server.tokenRequests.single['code'], 'code-1');
      await settleOrFail(
        tester,
        done: () =>
            stored()['account'] == alexKey.toString() &&
            stored()['pendingServer'] == null,
        what: 'the signed-in account to reach the selection file',
      );
      expect(
        stored(),
        {'account': alexKey.toString(), 'pendingServer': null},
        reason:
            'the account is the one to open next time, and nothing is pending',
      );
    });

    testWidgets(
      'closing_the_app_as_the_signed_in_screen_appears_keeps_the_new_account',
      (tester) async {
        await real(tester, () async {
          await phone.seed(signIn: false);
          await phone.sessions().adopt(
            serverAt(home),
            signedIn(
              account: 'stube:identity:account:dan',
              name: 'Dan',
              sid: 'sid-dan',
              refresh: 'refresh-dan',
            ),
          );
        });
        selectionFile().writeAsStringSync(
          jsonEncode({'account': null, 'pendingServer': home}),
        );
        final writing = Completer<void>();
        final release = Completer<void>();
        var closed = false;
        await pumpApp(
          tester,
          // A closed app writes nothing more: what is still waiting is lost.
          write: (file, contents) async {
            if (contents.contains('"account":"$alexKey"')) {
              writing.complete();
              await release.future;
            }
            if (!closed) await file.writeAsString(contents);
          },
        );

        await tapSignIn(tester, () => writing.isCompleted);
        expect(writing.isCompleted, isTrue);
        expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
        expect(
          tester.widget<FilledButton>(button('Sign in')).onPressed,
          isNull,
          reason: 'no second sign-in while the choice is saved',
        );
        release.complete();
        await settle(tester, done: signedInAsAlex);
        expect(signedInAsAlex(), isTrue);
        closed = true;
        await tester.pumpWidget(const SizedBox());

        await pumpApp(tester);
        await settle(tester, done: signedInAsAlex);
        await elapse(tester);
        expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
        expect(browser.opened, hasLength(1), reason: 'no second sign-in');
      },
    );

    for (final fails in [false, true]) {
      testWidgets(
        'a_save_that_hangs_holds_the_sign_in_step_for_five_seconds_only'
        '${fails ? '_and_says_when_it_failed' : ''}',
        (tester) async {
          await followHome(tester);
          final writing = Completer<void>();
          final release = Completer<void>();
          final written = Completer<void>();
          await pumpApp(
            tester,
            write: (file, contents) async {
              final choice = contents.contains('"account":"$alexKey"');
              if (choice) {
                writing.complete();
                await release.future;
              }
              await file.writeAsString(contents);
              if (choice) written.complete();
            },
          );
          await tapSignIn(tester, () => writing.isCompleted);
          await tester.pump(const Duration(seconds: 3));
          expect(signedInAsAlex(), isFalse, reason: 'still waiting');

          await tester.pump(const Duration(seconds: 3));
          await elapse(tester);
          expect(signedInAsAlex(), isTrue, reason: 'not kept for ever');
          expect(find.textContaining("couldn't save"), findsNothing);

          if (fails) {
            release.completeError(const FileSystemException('full'));
          } else {
            release.complete();
          }
          await settle(
            tester,
            done: () => fails
                ? find
                      .textContaining("Signed in. This phone couldn't save")
                      .evaluate()
                      .isNotEmpty
                : written.isCompleted,
          );
          if (!fails) expect(stored()['account'], alexKey.toString());
          await elapse(tester);
          expect(signedInAsAlex(), isTrue);
          expect(
            find.textContaining("Signed in. This phone couldn't save"),
            fails ? findsOneWidget : findsNothing,
          );
        },
      );
    }

    testWidgets('a_choice_that_cannot_be_saved_still_signs_in', (tester) async {
      await followHome(tester);
      await pumpApp(
        tester,
        write: (file, contents) async =>
            throw const FileSystemException('full'),
      );

      await tapSignIn(tester, signedInAsAlex);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(
        find.textContaining("Signed in. This phone couldn't save"),
        findsOneWidget,
      );
      expect(find.textContaining('Sign in failed'), findsNothing);
    });

    testWidgets(
      'the_new_account_beats_an_older_live_one_now_and_after_a_restart',
      (tester) async {
        await real(tester, () async {
          await phone.seed(signIn: false);
          await phone.sessions().adopt(
            serverAt(home),
            signedIn(
              account: 'stube:identity:account:dan',
              name: 'Dan',
              sid: 'sid-dan',
              refresh: 'refresh-dan',
            ),
          );
        });
        selectionFile().writeAsStringSync(
          jsonEncode({'account': null, 'pendingServer': home}),
        );
        await pumpApp(tester);
        expect(
          text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(find.textContaining('Open Dan'), findsOneWidget);

        await tapSignIn(tester, signedInAsAlex);

        expect(
          find.bySemanticsLabel('Account, Alex'),
          findsOneWidget,
          reason: 'at once',
        );
        await tester.pumpWidget(const SizedBox());
        await pumpApp(tester);

        await settle(tester, done: signedInAsAlex);
        await elapse(tester);
        expect(
          find.bySemanticsLabel('Account, Alex'),
          findsOneWidget,
          reason: 'after a restart',
        );
        expect(browser.opened, hasLength(1), reason: 'no second sign-in');
        expect(phone.secrets.values.values, contains(refreshToken));
      },
    );

    testWidgets('a_sign_in_that_cannot_be_kept_leaves_the_selection_alone', (
      tester,
    ) async {
      await followHome(tester);
      final before = selectionFile().readAsStringSync();
      await pumpApp(tester, refuseAdopt: true);
      final files = phone.files();

      await tapSignIn(tester, () => text(_failed).evaluate().isNotEmpty);

      expect(text(_failed), findsOneWidget);
      expect(
        button('Sign in'),
        findsOneWidget,
        reason: 'the person can try again',
      );
      expect(selectionFile().readAsStringSync(), before);
      expect(
        phone.files()[selectionFile().path.substring(phone.root.path.length)],
        before,
      );
      expect(
        phone.files().keys,
        files.keys,
        reason: 'nothing else was written',
      );
    });

    testWidgets('a_selection_that_cannot_be_saved_keeps_the_person_signed_in', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await followHome(tester);
      final before = selectionFile().readAsStringSync();
      final log = <String>[];
      await pumpApp(
        tester,
        write: (file, contents) async =>
            throw const FileSystemException('SENTINEL /data/user/0/x'),
        log: log,
      );

      await tapSignIn(tester, signedInAsAlex);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expectLiveNotice(tester, _notRemembered);
      expect(find.textContaining('SENTINEL'), findsNothing);
      expect(log, ['selection_write_failed']);
      expect(selectionFile().readAsStringSync(), before);
      expect(
        phone.secrets.values.values,
        contains(refreshToken),
        reason: 'still signed in',
      );
      semantics.dispose();
    });
  });

  group('signing in right after connecting', () {
    testWidgets('a_new_server_signs_in_from_the_connected_step', (
      tester,
    ) async {
      await pumpApp(tester);
      await passWelcome(tester);
      await tester.enterText(find.byType(TextField), 'home.example.org');
      await tester.pump();
      await tester.tap(button('Connect'));
      await settle(tester, done: () => text('Found').evaluate().isNotEmpty);
      expect(text(shownAddress(Uri.parse(home))), findsOneWidget);

      await tapSignIn(tester, signedInAsAlex, label: 'Sign in with browser');

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(
        browser.opened.single.queryParameters['scope'],
        allOf(contains('photos:read'), contains('files:read')),
      );
      expect(stored()['account'], alexKey.toString());
    });
  });
}

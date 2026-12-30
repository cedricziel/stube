// What the app does at start: open its private folder (kept out of backups
// first), read the saved servers, restore the saved accounts, and route
// (mobile-apps group 17, "restore at start").

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_storage.dart';
import 'package:photos/backup/run_keeper.dart' show noticeLanguageChannel;
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;

  setUp(() async {
    phone = await Phone.create();
  });

  tearDown(() async {
    await phone.dispose();
  });

  Future<void> pumpApp(
    WidgetTester tester, {
    Future<AppStorage> Function()? open,
    AccountSessions Function(Directory base)? createSessions,
    bool dark = false,
    http.Client? client,
    Future<bool> Function(Uri url)? openInBrowser,
  }) async {
    await tester.pumpWidget(
      StubeApp(
        httpClient: client ?? silentNetwork(),
        openInBrowser: openInBrowser,
        openStorage: open ?? phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        createSessions: createSessions,
        themeMode: dark ? ThemeMode.dark : ThemeMode.light,
      ),
    );
    await settle(tester);
  }

  /// Taps and lets the start it triggers finish.
  Future<void> tapAndSettle(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder button(String label) => find.widgetWithText(FilledButton, label);

  group('routing', () {
    testWidgets('nothing_saved_opens_welcome', (tester) async {
      await pumpApp(tester);

      expect(text('Stube Photos'), findsOneWidget);
      expect(
        text("Your family's photos, kept on your own server at home."),
        findsOneWidget,
      );
      expect(button('Connect to your Stube'), findsOneWidget);
      expect(find.byType(TextField), findsNothing);
    });

    testWidgets('a_first_launch_joins_with_a_pasted_invitation', (
      tester,
    ) async {
      final opened = <Uri>[];
      http.Response json(Object body) => http.Response(
        jsonEncode(body),
        200,
        headers: {'content-type': 'application/json'},
      );
      await pumpApp(
        tester,
        client: MockClient(
          (request) async => switch (request.url.path) {
            '/.well-known/stube' => json({
              'name': 'stube',
              'version': '0.1.0',
              'modules': const <Object?>[],
              'links': {
                'openid-configuration':
                    '$home/.well-known/openid-configuration',
              },
            }),
            '/.well-known/openid-configuration' => json({
              'issuer': home,
              'authorization_endpoint': '$home/oauth/authorize',
              'token_endpoint': '$home/oauth/token',
              'jwks_uri': '$home/.well-known/jwks.json',
            }),
            _ => http.Response('', 404),
          },
        ),
        openInBrowser: (url) async {
          opened.add(url);
          return true;
        },
      );

      await tapAndSettle(tester, text('I have an invitation link'));
      await tester.enterText(find.byType(TextField), '$home/invite/abc');
      await tester.pump();
      await tester.tap(button('Open invitation'));
      await settle(
        tester,
        done: () => button('Sign in with browser').evaluate().isNotEmpty,
      );

      expect(opened, [Uri.parse('$home/invite/abc')]);
      expect(
        text("When you've joined, come back here and sign in."),
        findsOneWidget,
      );
    });

    testWidgets('a_saved_session_opens_the_signed_in_screen', (tester) async {
      await real(tester, () => phone.seed());

      await pumpApp(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(text('Find your Stube'), findsNothing);
    });

    testWidgets('a_signed_out_account_asks_to_sign_in_again', (tester) async {
      await real(tester, () => phone.seed());
      phone.secrets.values.clear();

      await pumpApp(tester);

      expect(
        text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
      expect(text('You were signed out. Sign in again.'), findsOneWidget);
      expect(button('Sign in'), findsOneWidget);
      expect(text('Find your Stube'), findsNothing);
      final focus = FocusManager.instance.primaryFocus!.context!;
      expect(
        find.descendant(
          of: find.byElementPredicate((e) => e == focus),
          matching: text('Sign in to ${shownAddress(Uri.parse(home))}'),
        ),
        findsOneWidget,
        reason: 'focus starts on the heading',
      );
    });

    testWidgets('an_unfinished_sign_in_says_so', (tester) async {
      await real(tester, () => phone.seed());
      final key = accountKeyFor(Uri.parse(home), subject);
      File(
        '${phone.accounts.path}/accounts/$key/${AccountSessions.pendingMarker}',
      ).writeAsStringSync('{}');

      await pumpApp(tester);

      expect(
        text("Your last sign-in didn't finish. Sign in again."),
        findsOneWidget,
      );
      expect(button('Sign in'), findsOneWidget);
      expect(phone.secrets.values[phone.secretKeyOf(subject)], refreshToken);
    });

    testWidgets("follows the phone's language", (tester) async {
      final device = tester.platformDispatcher;
      addTearDown(device.clearLocalesTestValue);
      device.localesTestValue = const [Locale('de', 'AT'), Locale('en', 'GB')];
      await pumpApp(tester);
      expect(button('Mit deinem Stube verbinden'), findsOneWidget);
      expect(
        text('Die Fotos deiner Familie, auf eurem eigenen Server zu Hause.'),
        findsOneWidget,
      );

      device.localesTestValue = const [Locale('en', 'GB')];
      await tester.pumpAndSettle();
      expect(button('Connect to your Stube'), findsOneWidget);
    });

    testWidgets("uses the account's choice after sign-in", (tester) async {
      platform(TargetPlatform.android);
      final semantics = tester.ensureSemantics();
      await real(tester, phone.seed);
      String segment(Map<String, Object?> claims) =>
          base64Url.encode(utf8.encode(jsonEncode(claims))).replaceAll('=', '');
      final asked = <String>[];
      final client = MockClient((request) async {
        final path = request.url.path;
        final Map<String, Object?> body;
        switch (path) {
          case '/oauth/token':
            asked.add(path);
            body = {
              'access_token':
                  'e30.${segment({'sub': subject, 'sid': 'session-1', 'hh': 'stube:identity:household:h1'})}.sig',
              'refresh_token': refreshToken,
              'expires_in': 3600,
            };
          case '/api/v1/me/session':
            asked.add(path);
            body = {
              'kind': 'user',
              'account_id': subject,
              'client_id': 'stube-app-photos',
              'household_id': 'stube:identity:household:h1',
              'language': 'de-x-formal',
              'role': 'member',
              'scopes': ['core:read'],
            };
          default:
            return http.Response('', 404);
        }
        return http.Response(
          jsonEncode(body),
          200,
          headers: {'content-type': 'application/json'},
        );
      });
      await pumpApp(tester, client: client);
      await settle(
        tester,
        done: () =>
            tester
                .widget<StubeLanguageScope>(find.byType(StubeLanguageScope))
                .language ==
            StubeLanguage.germanFormal,
      );
      expect(asked.first, '/oauth/token', reason: 'not without a sign-in');
      expect(asked.where((path) => path.endsWith('/session')), hasLength(1));

      await tester.tap(find.bySemanticsLabel('Konto, Alex'));
      await tester.pumpAndSettle();
      await tester.tap(text('Abmelden'));
      await tester.pumpAndSettle();
      expect(text('Von Stube Photos abmelden?'), findsOneWidget);
      expect(
        find.textContaining('Wenn Sie sich wieder anmelden'),
        findsOneWidget,
      );
      semantics.dispose();
    });

    testWidgets('offers four languages and saves the choice', (tester) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);
      String? language = 'en';
      final changes = <Object?>[];
      String segment(Map<String, Object?> claims) =>
          base64Url.encode(utf8.encode(jsonEncode(claims))).replaceAll('=', '');
      final client = MockClient((request) async {
        final Map<String, Object?> body;
        switch (request.url.path) {
          case '/oauth/token':
            body = {
              'access_token':
                  'e30.${segment({'sub': subject, 'sid': 'session-1', 'hh': 'stube:identity:household:h1'})}.sig',
              'refresh_token': refreshToken,
              'expires_in': 3600,
            };
          case '/api/v1/me/session':
            body = {
              'kind': 'user',
              'account_id': subject,
              'client_id': 'stube-app-photos',
              'household_id': 'stube:identity:household:h1',
              'language': language,
              'role': 'member',
              'scopes': ['core:read'],
            };
          case '/api/v1/me' when request.method == 'PATCH':
            final change = jsonDecode(request.body) as Map<String, Object?>;
            changes.add(change);
            language = change['language'] as String?;
            body = {
              'id': subject,
              'username': 'alex',
              'display_name': 'Alex',
              'email': null,
              'email_verified': false,
              'instance_admin': false,
              'language': language,
            };
          default:
            return http.Response('', 404);
        }
        return http.Response(
          jsonEncode(body),
          200,
          headers: {'content-type': 'application/json'},
        );
      });
      // The phone words its own notifications in it, also without the app.
      final told = <Object?>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(noticeLanguageChannel, (call) async {
        told.add(call.arguments);
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(noticeLanguageChannel, null),
      );
      Future<void> chosen(StubeLanguage? choice) => settleOrFail(
        tester,
        done: () =>
            tester
                .widget<StubeLanguageScope>(find.byType(StubeLanguageScope))
                .chosen ==
            choice,
        what: 'the choice to apply',
      );
      await pumpApp(tester, client: client);
      await chosen(StubeLanguage.english);
      await tester.tap(find.byTooltip(RegExp(r'^(Account|Konto)$')));
      await tester.pumpAndSettle();
      await tester.tap(text('Language'));
      await tester.pumpAndSettle();
      for (final name in [
        'Same as this device',
        'English',
        'Deutsch (du)',
        'Deutsch (Sie)',
      ]) {
        expect(
          find.descendant(of: find.byType(StubeSheet), matching: text(name)),
          findsOneWidget,
        );
      }

      await tester.tap(text('Deutsch (du)'));
      await chosen(StubeLanguage.german);
      await tester.pumpAndSettle();
      expect(told.last, 'de');
      expect(find.widgetWithText(AppBar, 'Einstellungen'), findsOneWidget);
      expect(text('Deutsch (du)'), findsOneWidget);

      await tester.tap(text('Sprache'));
      await tester.pumpAndSettle();
      await tester.tap(text('Wie auf diesem Gerät'));
      await chosen(null);
      await tester.pumpAndSettle();
      expect(told.last, isNull);
      expect(find.widgetWithText(AppBar, 'Settings'), findsOneWidget);
      expect(changes, [
        {'language': 'de'},
        {'language': null},
      ]);
    });

    testWidgets('a_saved_server_without_an_account_sees_no_welcome', (
      tester,
    ) async {
      await real(
        tester,
        () =>
            FileServerStorage(File('${phone.root.path}/servers.json'))
                .save([serverAt(home)]),
      );

      await pumpApp(tester);

      expect(text('Find your Stube'), findsOneWidget);
      expect(button('Connect to your Stube'), findsNothing);
    });

    testWidgets('a_saved_account_on_an_unknown_server_asks_for_the_address', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      await real(
        tester,
        () =>
            FileServerStorage(File('${phone.root.path}/servers.json')).save([]),
      );

      await pumpApp(tester);

      expect(text('Find your Stube'), findsOneWidget);
      expect(
        text(
          "This account's server isn't saved on this phone. "
          'Enter its address to sign in again.',
        ),
        findsOneWidget,
      );
    });

    testWidgets(
      'a_saved_server_with_a_foreign_sign_in_setup_cannot_be_checked',
      (tester) async {
        await real(tester, () => phone.seed());
        await real(
          tester,
          () =>
              FileServerStorage(File('${phone.root.path}/servers.json'))
                  .save([serverAt(home, issuer: 'https://evil.example.org')]),
        );

        await pumpApp(tester);

        // The server list keeps the address but drops the sign-in setup it cannot trust, so the
        // server is saved and cannot be checked: not "isn't saved".
        expect(
          text("Couldn't check $shownHome right now. Try again."),
          findsOneWidget,
        );
        expect(button('Try again'), findsOneWidget);
        expect(text('Find your Stube'), findsNothing);
        expect(button('Sign in'), findsNothing);
      },
    );

    testWidgets('an_unreadable_keystore_offers_try_again_and_changes_nothing', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      phone.secrets.failReads = true;
      final before = phone.files();

      await pumpApp(tester);

      expect(
        text("Couldn't read your saved sign-in from this phone. Try again."),
        findsOneWidget,
      );
      expect(phone.files(), before, reason: 'nothing deleted or rewritten');

      phone.secrets.failReads = false;
      await tapAndSettle(tester, button('Try again'));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });

    testWidgets('an_account_in_use_by_another_task_offers_try_again', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      final key = accountKeyFor(Uri.parse(home), subject);
      final name = base64Url.encode(utf8.encode(key)).replaceAll('=', '');
      File('${phone.accounts.path}/locks/$name.lock')
          .writeAsStringSync('another task');

      await pumpApp(tester);
      // A lock is waited for before it is said.
      await tester.pump(const Duration(seconds: 31));
      await settle(tester);

      expect(
        text('Another task is using your account. Try again in a moment.'),
        findsOneWidget,
      );
      expect(button('Try again'), findsOneWidget);
    });

    testWidgets('saved_accounts_that_cannot_be_read_offer_try_again', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      File('${phone.accountsFile.path}.lock').writeAsStringSync('another');

      await pumpApp(tester);

      expect(
        text(
          'Another task is using your saved accounts. Try again in a moment.',
        ),
        findsOneWidget,
      );

      File('${phone.accountsFile.path}.lock').deleteSync();
      await tapAndSettle(tester, button('Try again'));
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });

    testWidgets('use_a_different_address_leaves_the_sign_in_step', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      phone.secrets.values.clear();
      await pumpApp(tester);

      await tester.tap(find.text('Use a different address'));
      await tester.pumpAndSettle();

      expect(text('Find your Stube'), findsOneWidget);
    });
  });

  group('account storage is gated on the backup exclusion', () {
    const refusal =
        "Can't keep your account private on this phone right now. Try again.";

    /// Records every construction and builds the real sessions.
    List<Directory> spyOn() => [];

    testWidgets('a_refused_grant_on_an_empty_folder_builds_nothing', (
      tester,
    ) async {
      platform(TargetPlatform.linux);
      final built = spyOn();

      await pumpApp(
        tester,
        createSessions: (base) {
          built.add(base);
          return phone.sessions();
        },
      );

      expect(text(refusal), findsOneWidget);
      expect(button('Try again'), findsOneWidget);
      expect(built, isEmpty, reason: 'AccountSessions is never constructed');
      expect(phone.secrets.reads, 0);
      expect(phone.accounts.existsSync(), isFalse);
      expect(text('Find your Stube'), findsNothing);
    });

    testWidgets('a_refused_grant_over_saved_accounts_reads_none_of_them', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      final before = phone.files();
      final readsBefore = phone.secrets.reads;
      platform(TargetPlatform.linux);
      final built = spyOn();

      await pumpApp(
        tester,
        createSessions: (base) {
          built.add(base);
          return phone.sessions();
        },
      );

      expect(text(refusal), findsOneWidget);
      expect(built, isEmpty);
      expect(phone.secrets.reads, readsBefore, reason: 'no secret read');
      expect(phone.files(), before, reason: 'no account file changed');
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);
    });

    testWidgets('retry_then_a_granted_folder_routes_as_usual', (tester) async {
      await real(tester, () => phone.seed());
      platform(TargetPlatform.linux);
      final built = spyOn();
      await pumpApp(
        tester,
        createSessions: (base) {
          built.add(base);
          return phone.sessions();
        },
      );
      expect(text(refusal), findsOneWidget);

      platform(TargetPlatform.android);
      await tapAndSettle(tester, button('Try again'));

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(built.map((d) => d.path), [phone.accounts.path]);
    });

    testWidgets('a_failed_retry_stays_unavailable_and_builds_nothing', (
      tester,
    ) async {
      platform(TargetPlatform.linux);
      final built = spyOn();
      await pumpApp(
        tester,
        createSessions: (base) {
          built.add(base);
          return phone.sessions();
        },
      );

      await tapAndSettle(tester, button('Try again'));

      expect(text(refusal), findsOneWidget);
      expect(built, isEmpty);
    });
  });

  group('opening the private folder', () {
    testWidgets('nothing_is_read_or_built_before_the_folder_is_excluded', (
      tester,
    ) async {
      await real(tester, () => phone.seed());
      final gate = Completer<void>();
      final events = <String>[];
      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          openStorage: () async {
            events.add('opening');
            await gate.future;
            events.add('opened');
            return phone.open();
          },
        ),
      );
      await tester.pump();

      expect(events, ['opening']);
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(text('Find your Stube'), findsNothing);
      expect(find.bySemanticsLabel('Account, Alex'), findsNothing);

      gate.complete();
      await settle(tester);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });

    testWidgets('a_folder_that_cannot_be_opened_offers_try_again', (
      tester,
    ) async {
      var attempts = 0;
      await pumpApp(
        tester,
        open: () async {
          attempts++;
          if (attempts == 1) {
            throw const FileSystemException('denied');
          }
          return phone.open();
        },
      );

      expect(
        text("Stube Photos can't use this phone's storage. Try again."),
        findsOneWidget,
      );
      expect(
        find.textContaining('denied'),
        findsNothing,
        reason: 'no raw text',
      );

      await tapAndSettle(tester, button('Try again'));

      expect(button('Connect to your Stube'), findsOneWidget);
      expect(attempts, 2);
    });

    testWidgets('opening_the_app_writes_nothing_to_the_folder', (tester) async {
      await pumpApp(tester);

      expect(phone.files(), isEmpty);
    });
  });

  group('looks', () {
    for (final dark in [false, true]) {
      testWidgets('sign_in_step_${dark ? 'dark' : 'light'}_is_readable', (
        tester,
      ) async {
        final handle = tester.ensureSemantics();
        await real(tester, () => phone.seed());
        phone.secrets.values.clear();
        await pumpApp(tester, dark: dark);

        await expectLater(tester, meetsGuideline(textContrastGuideline));
        await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
        expect(
          tester.getSize(find.text('Use a different address')).height,
          greaterThan(0),
        );
        final target = tester.getSize(
          find.widgetWithText(TextButton, 'Use a different address'),
        );
        expect(target.height, greaterThanOrEqualTo(kMinInteractiveDimension));
        handle.dispose();
      });

      testWidgets('retry_screen_${dark ? 'dark' : 'light'}_is_readable', (
        tester,
      ) async {
        final handle = tester.ensureSemantics();
        await real(tester, () => phone.seed());
        phone.secrets.failReads = true;
        await pumpApp(tester, dark: dark);

        await expectLater(tester, meetsGuideline(textContrastGuideline));
        await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
        final target = tester.getSize(button('Try again'));
        expect(target.height, greaterThanOrEqualTo(kMinInteractiveDimension));
        handle.dispose();
      });
    }

    void narrowAndLarge(WidgetTester tester) {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    }

    testWidgets('sign_in_step_on_a_long_address_fits_320dp_at_2x_text', (
      tester,
    ) async {
      narrowAndLarge(tester);
      const longHost =
          'https://a-very-long-host-name.household-photos.example.org';
      await real(tester, () async {
        await phone.seed(servers: [serverAt(longHost)], signIn: false);
        await phone.sessions().adopt(serverAt(longHost), signedIn());
      });
      phone.secrets.values.clear();

      await pumpApp(tester);

      expect(tester.takeException(), isNull);
      expect(find.textContaining('Sign in to'), findsOneWidget);
      await tester.ensureVisible(find.text('Use a different address'));
      expect(tester.takeException(), isNull);
    });

    testWidgets('the_retry_and_refusal_screens_fit_320dp_at_2x_text', (
      tester,
    ) async {
      narrowAndLarge(tester);
      await real(tester, () => phone.seed());
      phone.secrets.failReads = true;

      await pumpApp(tester);

      expect(tester.takeException(), isNull);
      expect(button('Try again'), findsOneWidget);

      platform(TargetPlatform.linux);
      await tester.pumpWidget(const SizedBox());
      await pumpApp(tester);
      expect(tester.takeException(), isNull);
      expect(
        text(
          "Can't keep your account private on this phone right now. "
          'Try again.',
        ),
        findsOneWidget,
      );
    });
  });
}

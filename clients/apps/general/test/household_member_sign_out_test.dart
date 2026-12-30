import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart';
import 'package:general/main.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';

const sam = 'stube:core:account:sam';

/// A browser that stays open until the test answers for the person.
class OpenBrowser extends FakeBrowser {
  Completer<void>? stays;

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    final callback = await super.authenticate(authorizationUrl);
    await stays?.future;
    return callback;
  }
}

void main() {
  late JsonWebKey key;
  late Phone phone;
  late HouseholdServer server;
  late OpenBrowser browser;
  late AccountSession session;
  late AccountSessions sessions;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

  setUp(() async {
    phone = await Phone.create();
    browser = OpenBrowser();
    server = HouseholdServer()
      ..key = key
      ..browser = browser;
    final signedIn = await signInTo(phone, server.client, revokes: true);
    session = signedIn.session;
    sessions = signedIn.sessions;
    server.roster
      ..add(rosterMember(sam, 'sam', 'Sam Reed', 'member'))
      ..add(rosterMember('stube:core:account:kim', 'kim', 'Kim Ash', 'owner'));
  });

  tearDown(() => phone.dispose());

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Finder signOut(String name) =>
      find.bySemanticsLabel('Sign $name out of all devices');

  Future<void> open(
    WidgetTester tester, {
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    final german = language != StubeLanguage.english;
    final members = german ? 'Mitglieder des Haushalts' : 'Household members';
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: StubeLanguageScope(language: language, child: child!),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
          stepUp: sessions.stepUp(
            session,
            app: generalOAuthApp,
            browser: browser,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tap(
      tester,
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text(german ? 'Einstellungen' : 'Settings'),
      ),
    );
    await settle(tester, done: () => find.text(members).evaluate().isNotEmpty);
    await tap(tester, find.text(members));
  }

  Future<void> confirm(WidgetTester tester, {String label = 'Sign out'}) async {
    final button = find.widgetWithText(FilledButton, label);
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pump();
  }

  /// Confirms and waits until the page says how it ended.
  Future<void> confirmAndFinish(
    WidgetTester tester, {
    String label = 'Sign out',
  }) async {
    await confirm(tester, label: label);
    await settleOrFail(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the end of the sign-out',
    );
    await tester.pumpAndSettle();
  }

  /// The app's own sign-in is untouched and no other one is left.
  void expectOwnSessionOnly() {
    expect(phone.secrets.values.values, [refreshToken]);
    expect(server.revokedTokens, isNot(contains(refreshToken)));
    expect(session.tokens.accessToken, accessFor(homeId));
  }

  testWidgets('sign_out_member_after_confirmation_and_fresh_sign_in', (
    tester,
  ) async {
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    expect(find.text('Sign Sam Reed out of all devices?'), findsOneWidget);
    expect(find.textContaining('lose access to Flat until'), findsOneWidget);
    expect(browser.opened, isEmpty, reason: 'the confirmation comes first');
    await tap(tester, find.text('Cancel'));
    expect(server.signOutRequests, isEmpty);

    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(browser.opened, hasLength(1));
    expect(server.signOuts, [(id: sam, revokeApps: false)]);
    expect(
      find.text('Sam Reed was signed out of Flat on all devices.'),
      findsOneWidget,
    );
    expect(find.text('Sam Reed'), findsOneWidget, reason: 'still a member');
    expect(server.revokedTokens, ['fresh-refresh']);
    expectOwnSessionOnly();
  });

  for (final (language, textScale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('the_members_page_is_in_${language.name}', (tester) async {
      final formal = language == StubeLanguage.germanFormal;
      final english = RegExp(
        r'\b(the|your|you|and|is|are|not|to|from|for|again|this|now|member|sign|used|expires|remove|cancel)\b',
        caseSensitive: false,
      );
      final informal = RegExp(
        r'\b(du|dein\w*|dir|dich|versuche|prüfe|verwende|gib|melde|schick|sieh)\b',
        caseSensitive: false,
      );
      void allGerman() {
        final texts = tester
            .widgetList<RichText>(find.byType(RichText))
            .map((text) => text.text.toPlainText())
            .where((text) => !text.startsWith('@'))
            .toList();
        expect(texts, isNotEmpty);
        expect(texts.where(english.hasMatch), isEmpty);
        if (formal) expect(texts.where(informal.hasMatch), isEmpty);
      }

      Future<void> press(Finder finder) async {
        await tap(tester, finder);
        expect(tester.takeException(), isNull);
        allGerman();
      }

      Finder button(String label) => find.widgetWithText(FilledButton, label);

      server.roster.first['role'] = 'owner';
      server.householdRole = 'owner';
      server.pendingInvites['a'] = {
        'id': 'a',
        'role': 'guest',
        'expires_at': '2027-01-03T12:00:00Z',
        'max_uses': 1,
        'uses': 0,
        'created_at': '2026-12-27T12:00:00Z',
        'url': '$home/invite/secret-link',
      };
      await open(tester, textScale: textScale, language: language);
      allGerman();
      expect(
        find.text('@alex · Haushaltsleitung (${formal ? 'Sie' : 'du'})'),
        findsOneWidget,
      );
      expect(find.textContaining('0 von 1 verwendet'), findsOneWidget);

      browser.answer = FakeBrowser.close;
      await press(find.bySemanticsLabel('Sam Reed auf allen Geräten abmelden'));
      expect(find.textContaining('Zugriff auf „Flat“, bis'), findsOneWidget);
      await confirmAndFinish(tester, label: 'Abmelden');
      expect(
        find.textContaining('Sam Reed wurde nicht abgemeldet.'),
        findsOneWidget,
      );
      allGerman();
      await press(find.text('Abbrechen'));

      await press(find.text('Haushalt verlassen'));
      expect(find.text('„Flat“ verlassen?'), findsOneWidget);
      await press(find.text('Abbrechen'));
      await press(find.bySemanticsLabel('Sam Reed entfernen'));
      await press(button('Mitglied entfernen'));
      expect(find.text('Sam Reed wurde aus „Flat“ entfernt.'), findsOneWidget);

      await press(find.text('Widerrufen'));
      expect(find.textContaining('Die Einladung als Gast'), findsOneWidget);
      await press(button('Einladung widerrufen'));
      expect(find.text('Die Einladung wurde widerrufen.'), findsOneWidget);

      await press(button('Mitglied einladen'));
      await press(button('Einladung erstellen'));
      expect(find.byTooltip('Einladung teilen'), findsOneWidget);
      await press(find.text('Fertig'));
    });
  }

  testWidgets('a_recent_sign_in_opens_no_browser_and_passes_the_choice', (
    tester,
  ) async {
    server.recentSignIn = true;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await tap(tester, find.byType(Checkbox));
    await confirmAndFinish(tester);
    expect(browser.opened, isEmpty);
    expect(server.signOuts, [(id: sam, revokeApps: true)]);
  });

  testWidgets('sign_out_is_offered_only_where_the_server_allows_it', (
    tester,
  ) async {
    server.roster.add(
      rosterMember('stube:core:account:bot', 'bot', 'Printer', 'member')
        ..['kind'] = 'service',
    );
    await open(tester);
    expect(signOut('Sam Reed'), findsOneWidget);
    expect(signOut('Alex Lake'), findsNothing);
    expect(signOut('Kim Ash'), findsNothing);
    expect(signOut('Printer'), findsNothing);
    expect(find.bySemanticsLabel('Remove Printer'), findsOneWidget);
  });

  testWidgets('a_cancelled_sign_in_signs_nobody_out', (tester) async {
    browser.answer = FakeBrowser.close;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(server.signOuts, isEmpty);
    expect(
      find.text('You did not finish signing in. Sam Reed was not signed out.'),
      findsOneWidget,
    );
    expectOwnSessionOnly();
  });

  testWidgets('another_person_signing_in_signs_nobody_out', (tester) async {
    server.freshAccount = 'stube:core:account:kim';
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(server.signOuts, isEmpty);
    expect(find.textContaining('Someone else signed in'), findsOneWidget);
    expect(server.revokedTokens, ['fresh-refresh']);
    expectOwnSessionOnly();
  });

  testWidgets('a_server_that_keeps_asking_is_asked_once', (tester) async {
    server.neverFresh = true;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(browser.opened, hasLength(1));
    expect(server.signOutRequests, [false, true]);
    expect(find.textContaining('still asks for a newer'), findsOneWidget);
    expect(find.textContaining('was not signed out'), findsOneWidget);
    expect(server.revokedTokens, ['fresh-refresh']);
  });

  testWidgets('a_denied_sign_out_opens_no_browser', (tester) async {
    server.signOutStatus = 403;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(browser.opened, isEmpty);
    expect(find.textContaining('Access denied'), findsWidgets);
    expect(find.textContaining('was signed out'), findsNothing);
  });

  testWidgets('the_list_is_read_again_after_the_sign_in', (tester) async {
    await open(tester);
    for (final (change, says) in [
      (
        () => server.roster[1]['role'] = 'guest',
        find.textContaining("Sam Reed's role changed"),
      ),
      (
        () => server.roster.first['role'] = 'member',
        find.textContaining('Access denied'),
      ),
    ]) {
      browser.answer = (request) {
        change();
        return FakeBrowser.approve(request);
      };
      await tap(tester, signOut('Sam Reed'));
      await confirmAndFinish(tester);
      expect(says, findsOneWidget);
    }
    expect(browser.opened, hasLength(2));
    expect(server.signOuts, isEmpty);
  });

  testWidgets('a_household_switch_during_the_sign_in_stops_it', (tester) async {
    browser.stays = Completer<void>();
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirm(tester);
    await settleOrFail(
      tester,
      done: () => browser.opened.isNotEmpty,
      what: 'the browser',
    );
    expect(find.text('Waiting for your sign-in'), findsOneWidget);
    await real(tester, () => session.tokens.switchHousehold(cabinId));
    browser.stays!.complete();
    await settleOrFail(
      tester,
      done: () => find
          .textContaining('household or sign-in changed')
          .evaluate()
          .isNotEmpty,
      what: 'the reason',
    );
    expect(server.signOuts, isEmpty);
    expect(server.requests.where((r) => r.path.endsWith('jwks.json')), isEmpty);
    expect(session.tokens.household, cabinId);
  });

  testWidgets('leaving_the_page_during_the_sign_in_stops_it', (tester) async {
    browser.stays = Completer<void>();
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirm(tester);
    await settleOrFail(
      tester,
      done: () => browser.opened.isNotEmpty,
      what: 'the browser',
    );
    tester.state<NavigatorState>(find.byType(Navigator).first).pop();
    await tester.pump(const Duration(seconds: 1));
    browser.stays!.complete();
    await settle(tester);
    expect(server.signOuts, isEmpty);
    expectOwnSessionOnly();
  });

  testWidgets('a_lost_reply_claims_nothing_even_after_a_cancelled_retry', (
    tester,
  ) async {
    // The client sends an unanswered request twice.
    server.lostSignOuts = 2;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(find.textContaining('may still be signed in'), findsOneWidget);
    expect(find.textContaining('was signed out'), findsNothing);
    expect(find.textContaining('was not signed out'), findsNothing);

    browser.answer = FakeBrowser.close;
    await confirmAndFinish(tester, label: 'Retry sign-out');
    expect(find.textContaining('may still be signed in'), findsOneWidget);
    expect(find.textContaining('was not signed out'), findsNothing);

    browser.answer = FakeBrowser.approve;
    await confirmAndFinish(tester, label: 'Retry sign-out');
    expect(find.textContaining('was signed out of Flat'), findsOneWidget);
    expectOwnSessionOnly();
  });

  testWidgets('a_lost_reply_is_remembered_after_choosing_again', (
    tester,
  ) async {
    server.lostSignOuts = 2;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    await tap(tester, find.text('Cancel'));

    browser.answer = FakeBrowser.close;
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(find.textContaining('may still be signed in'), findsOneWidget);
    expect(find.textContaining('was not signed out'), findsNothing);

    // Only a confirmed sign-out settles it.
    browser.answer = FakeBrowser.approve;
    await confirmAndFinish(tester, label: 'Retry sign-out');
    browser.answer = FakeBrowser.close;
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(find.textContaining('was not signed out'), findsOneWidget);
  });

  testWidgets('a_retry_that_stops_early_does_not_hide_the_lost_reply', (
    tester,
  ) async {
    const earlier = 'An earlier request may have signed Sam Reed out.';
    server.lostSignOuts = 2;
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    server.roster[1]['role'] = 'guest';
    await confirmAndFinish(tester, label: 'Retry sign-out');
    expect(find.textContaining("Sam Reed's role changed"), findsOneWidget);
    expect(find.textContaining(earlier), findsOneWidget);
    expect(find.textContaining('nothing was sent'), findsNothing);

    // Refused by the server, then by the list.
    server.signOutStatus = 403;
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(
      find.text('Access denied. Check your household role. $earlier'),
      findsOneWidget,
    );
    server.signOutStatus = null;
    await tap(tester, signOut('Sam Reed'));
    server.roster.first['role'] = 'member';
    await confirmAndFinish(tester);
    expect(
      find.text('Access denied. Check your household role. $earlier'),
      findsOneWidget,
    );
  });

  testWidgets('a_declined_sign_in_is_worded_neutrally', (tester) async {
    browser.answer = (request) => Uri.parse(callback).replace(
      queryParameters: {
        'error': 'access_denied',
        'state': request.queryParameters['state']!,
        'iss': home,
      },
    );
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    await confirmAndFinish(tester);
    expect(
      find.text(
        'This sign-in was not approved. Use your own account for Flat. '
        'Sam Reed was not signed out.',
      ),
      findsOneWidget,
    );
    expect(server.signOuts, isEmpty);
  });

  testWidgets('offline_signs_nobody_out_and_opens_no_browser', (tester) async {
    await open(tester);
    await tap(tester, signOut('Sam Reed'));
    server.rosterStatus = 503;
    await confirmAndFinish(tester);
    expect(browser.opened, isEmpty);
    expect(server.signOutRequests, isEmpty);
    expect(find.textContaining('Sam Reed was not signed out'), findsOneWidget);
  });

  testWidgets('an_app_restarted_during_the_sign_in_does_nothing', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    // What an app closed between the sign-in and its end leaves behind.
    phone.secrets.values['stube.step-up.$home'] = 'fresh-refresh';
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
      ),
    );
    await settleOrFail(
      tester,
      done: () => server.revokedTokens.isNotEmpty,
      what: 'the revocation',
    );
    await settle(tester);
    expect(server.revokedTokens, ['fresh-refresh']);
    expect(phone.secrets.values.keys, everyElement(isNot(contains('step-up'))));
    expect(browser.opened, isEmpty);
    expect(server.signOutRequests, isEmpty);
  });

  testWidgets('a_signed_out_start_ends_leftovers_of_every_saved_server', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    const old = 'https://old.example.org';
    await real(tester, () => sessions.signOut(session));
    await real(
      tester,
      () => FileServerStorage(File('${phone.root.path}/servers.json'))
          .save([serverAt(home, revokes: true), serverAt(old, revokes: true)]),
    );
    server.revokedTokens.clear();
    phone.secrets.values
      ..['stube.step-up.$home'] = 'left-home'
      ..['stube.step-up.$old'] = 'left-old';
    final gate = server.holdRevocation = Completer<void>();
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: browser,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.text('Sign in').evaluate().isNotEmpty,
      what: 'the sign-in page while the server stalls',
    );
    expect(server.revokedTokens, isEmpty);
    gate.complete();
    await settleOrFail(
      tester,
      done: () => phone.secrets.values.isEmpty,
      what: 'the revocations',
    );
    expect(server.revokedTokens, unorderedEquals(['left-home', 'left-old']));
    expect(browser.opened, isEmpty);
  });

  testWidgets('sign_out_works_with_large_text_and_a_screen_reader', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await open(tester, textScale: 2);
    await tap(tester, signOut('Sam Reed'));
    expect(tester.takeException(), isNull);
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });
}

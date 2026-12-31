// The Hub half of the proof of the `interface-language` change, on a real server.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart'
    show StubeLanguage, StubeLanguageScope, StubeSheet;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/live_session.dart';

/// Runs only against a disposable server. From `clients/apps/general`:
///
/// ```
/// STUBE_LIVE_HOST=localhost python3 ../../../scripts/live-server.py path/to/stube -- \
///   flutter test test/interface_language_live_test.dart
/// ```
void main() {
  final livePath = Platform.environment['STUBE_LIVE'];

  testWidgets('a German phone gets du, then Sie, then English, as chosen', (
    tester,
  ) async {
    // The Flutter test binding answers HTTP with 400 unless real sockets are restored.
    HttpOverrides.global = null;
    tester.platformDispatcher.localesTestValue = const [Locale('de', 'DE')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    final live =
        jsonDecode(File(livePath!).readAsStringSync()) as Map<String, dynamic>;
    final client = http.Client();
    addTearDown(client.close);
    final phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    await tester.runAsync(() async {
      final signed = await adoptLiveSession(
        origin: live['origin'] as String,
        person: live,
        client: client,
        phone: phone,
      );
      // The app starts from what a sign-in leaves on the phone.
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save([signed.server]);
    });

    await tester.pumpWidget(
      StubeApp(
        httpClient: client,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: FakeBrowser(),
        webviewCookies: FakeCookieStore(),
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    Future<void> shows(String text) => settleOrFail(
      tester,
      done: () => find.text(text).evaluate().isNotEmpty,
      what: '"$text"',
      timeout: const Duration(seconds: 45),
    );
    Future<void> applied(StubeLanguage choice) => settleOrFail(
      tester,
      done: () =>
          tester
              .widget<StubeLanguageScope>(find.byType(StubeLanguageScope))
              .language ==
          choice,
      what: 'the choice $choice to apply',
    );
    Future<void> signOutQuestion(
      String signOut,
      String meaning,
      String cancel,
    ) async {
      await tester.ensureVisible(find.text(signOut));
      await tester.tap(find.text(signOut));
      await settleOrFail(
        tester,
        done: () => find.textContaining(meaning).evaluate().isNotEmpty,
        what: 'the question to sign out',
      );
      await tester.tap(find.text(cancel));
      await tester.pumpAndSettle();
    }

    Future<void> choose(String row, String choice) async {
      await tester.ensureVisible(find.text(row));
      await tester.tap(find.text(row));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(StubeSheet),
          matching: find.text(choice),
        ),
      );
    }

    await shows('Start');
    await chooseSettings(tester);
    await shows('Sprache');
    await signOutQuestion('Abmelden', 'Deine Daten bleiben', 'Abbrechen');

    await choose('Sprache', 'Deutsch (Sie)');
    await applied(StubeLanguage.germanFormal);
    await tester.pumpAndSettle();
    await signOutQuestion('Abmelden', 'Ihre Daten bleiben', 'Abbrechen');

    await choose('Sprache', 'English');
    await applied(StubeLanguage.english);
    await tester.pumpAndSettle();
    expect(find.text('Language'), findsOneWidget);
    expect(find.text('Home'), findsWidgets);
    await signOutQuestion('Sign out', 'Your data stays', 'Cancel');
    expect(tester.takeException(), isNull);
  }, skip: livePath == null);
}

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// The screens before signing in, in German.
void main() {
  Widget app(StubeLanguage language, {http.Client? client}) => MaterialApp(
    theme: StubeTheme.light(),
    builder: (_, child) =>
        StubeLanguageScope(language: language, child: child!),
    home: StubeTranslated(
      child: ServerConnectScreen(
        registry: ServerRegistry.release(
          httpClient: client ?? MockClient((_) async => http.Response('', 404)),
          storage: InMemoryServerStorage(),
        ),
        welcome: (title: 'Stube Hub', line: 'Zu Hause.'),
        openLink: (_) async => true,
        signIn: (server, title, notice, useAnotherAddress) =>
            SignInStep(server: server, title: title, onSignIn: () {}),
      ),
    ),
  );

  testWidgets('finds_a_server_in_german', (tester) async {
    await tester.pumpWidget(app(StubeLanguage.german));
    await tester.tap(find.text('Mit deinem Stube verbinden'));
    await tester.pumpAndSettle();
    expect(find.text('Finde dein Stube'), findsOneWidget);
    // Material's own text follows.
    expect(find.byTooltip('Zurück'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Verbinden'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('hat kein Stube-Server geantwortet'),
      findsOneWidget,
    );
  });

  testWidgets('says_sie_to_who_chose_it', (tester) async {
    await tester.pumpWidget(app(StubeLanguage.germanFormal));
    await tester.tap(find.text('Mit Ihrem Stube verbinden'));
    await tester.pumpAndSettle();
    expect(find.text('Finden Sie Ihr Stube'), findsOneWidget);
  });

  testWidgets('explains_a_certificate_in_german', (tester) async {
    await tester.pumpWidget(
      app(
        StubeLanguage.german,
        client: MockClient((_) => throw const HandshakeException('secret')),
      ),
    );
    await tester.tap(find.text('Mit deinem Stube verbinden'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Verbinden'));
    await tester.pumpAndSettle();
    expect(find.textContaining('secret'), findsNothing);
    expect(find.text('Connect'), findsNothing);
  });

  test('keeps_the_code_of_a_browser_that_did_not_open', () {
    expect(
      const GermanTexts().signInNotStarted('It failed. [AS-3]'),
      endsWith('versuche es noch einmal. [AS-3]'),
    );
  });

  test('the_first_language_stube_has_decides', () {
    StubeLanguage of(List<String> tags) => StubeLanguage.ofDevice([
      for (final tag in tags) Locale(tag.split('-').first, tag.split('-').last),
    ]);
    expect(of(['de-AT', 'en-GB']), StubeLanguage.german);
    expect(of(['fr-FR', 'de-DE']), StubeLanguage.german);
    expect(of(['en-GB', 'de-DE']), StubeLanguage.english);
    expect(of(['fr-FR']), StubeLanguage.english);
    expect(of([]), StubeLanguage.english);
  });

  test('sie_never_says_du', () {
    final du = RegExp(
      r'(?<!\p{L})(du|dich|dir|dein\p{L}*|euer\p{L}*|eur\p{L}+|bist|hast|kannst|gib|füge|komm|melde|prüfe|kehre|versuche|verwende|finde|frage|warte|kopiere|öffne|sieh)(?!\p{L})',
      unicode: true,
      caseSensitive: false,
    );
    for (final path in [
      'lib/src/texts/de.dart',
      '../../apps/general/lib/texts/de.dart',
      '../../apps/photos/lib/texts/de.dart',
    ]) {
      final all = File(path).readAsStringSync();
      final own = all.split(RegExp('class FormalGerman'));
      final formal = own.length > 1
          ? own.last
          : File('lib/src/texts/de_formal.dart')
                .readAsStringSync()
                .split('class ')
                .last;
      expect(du.allMatches(formal).map((m) => m[0]), isEmpty, reason: path);
      // A text that says "du" has another one with "Sie".
      for (final text in own.first.split('@override').skip(1)) {
        final name = RegExp(r'(?:get|String|\)) (\w+)(?:\(| =>)')
            .firstMatch(text)!;
        final member = name[1]!;
        if (du.hasMatch(text.split(RegExp('=>|{')).skip(1).join())) {
          expect(formal, contains(' $member'), reason: '$path: $member');
        }
      }
    }
  });
}

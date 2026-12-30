import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/src/account/found_server_scope.dart';
import 'package:stube_ui/src/account/welcome_page.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/large_text.dart';

final _server = Server(
  origin: Uri.parse('https://home.example.org'),
  info: ServerInfo(name: 'Zu Hause', version: '0.1.0', modules: {}),
  metadata: OpenIdMetadata(
    issuer: Uri.parse('https://home.example.org'),
    authorizationEndpoint: Uri.parse('https://home.example.org/authorize'),
    tokenEndpoint: Uri.parse('https://home.example.org/token'),
    jwksUri: Uri.parse('https://home.example.org/jwks'),
  ),
);

/// Every shared page at 320 wide and 200% text. A page added to stube_ui gets a case here.
void main() {
  setUpAll(loadBundledFont);

  Future<void> show(WidgetTester tester, Widget page) async {
    useLargeTextPhone(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(body: page),
      ),
    );
    await tester.pumpAndSettle();
  }

  /// The label of [button] does not reach the pill's edge when it wraps.
  void expectRoomInside(WidgetTester tester, String label) {
    final pill = tester.getRect(
      find
          .ancestor(of: find.text(label), matching: find.byType(Material))
          .first,
    );
    final words = tester.getRect(find.text(label));
    expect(words.top - pill.top, greaterThanOrEqualTo(8), reason: label);
    expect(pill.bottom - words.bottom, greaterThanOrEqualTo(8), reason: label);
  }

  testWidgets('the welcome page', (tester) async {
    const line = "Your family's photos, kept on your own server at home.";
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await show(
      tester,
      WelcomePage(
        title: 'Stube Photos',
        line: line,
        headingFocus: focus,
        onConnect: () {},
        onInvitation: () {},
      ),
    );

    expectReadable(tester);
    // The buttons follow the words instead of covering them.
    expect(
      tester.getRect(find.text('Connect to your Stube')).top,
      greaterThan(tester.getRect(find.text(line)).bottom),
    );
    expectRoomInside(tester, 'Connect to your Stube');
    expectRoomInside(tester, 'I have an invitation link');

    await tester.ensureVisible(find.text('I have an invitation link'));
    await tester.pumpAndSettle();
    expect(
      tester.getRect(find.text('I have an invitation link')).bottom,
      lessThanOrEqualTo(640),
    );
  });

  testWidgets('the sign-in step in German, which runs longer', (tester) async {
    useLargeTextPhone(tester);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) => StubeLanguageScope(
          language: StubeLanguage.germanFormal,
          child: child!,
        ),
        home: StubeTranslated(
          child: Scaffold(
            body: SignInStep(
              server: _server,
              title: 'Melden Sie sich erneut an',
              onSignIn: () {},
              declineLabel: 'Der neuen Adresse nicht folgen',
              onDecline: () {},
              onUseAnotherAddress: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expectReadable(tester);
    for (final label in [
      'Der neuen Adresse nicht folgen',
      'Andere Adresse verwenden',
    ]) {
      await tester.ensureVisible(find.text(label));
      await tester.pumpAndSettle();
      expect(find.text(label).hitTestable(), findsOneWidget);
      expectRoomInside(tester, label);
    }
  });

  testWidgets('a server that was just found', (tester) async {
    await show(
      tester,
      FoundServerScope(
        child: SignInStep(
          server: _server,
          title: 'Sign in to ${shownAddress(_server.origin)}',
          onSignIn: () {},
          declineLabel: "Don't follow ${shownAddress(_server.origin)}",
          onUseAnotherAddress: () {},
        ),
      ),
    );

    // Readable: the address breaks after a dot, never inside a part of it.
    expectReadable(tester);
    expect(find.textContaining('https://'), findsNothing);
    // A screen reader hears it without the break points.
    expect(find.bySemanticsLabel(RegExp('home\\.example\\.org')), findsWidgets);
  });

  testWidgets('a question before an action', (tester) async {
    await show(
      tester,
      StubeConfirmDialog(
        title: 'Sign out of Stube?',
        body: const Text(
          'Photos that wait to be backed up stay on this phone. What is '
          'already on your Stube stays there.',
        ),
        confirmLabel: 'Sign out',
        onConfirm: () {},
        onCancel: () {},
      ),
    );

    expectReadable(tester);
    // One scroll holds the words and the buttons, so neither squeezes the other.
    final scroll = find.byType(Scrollable);
    expect(scroll, findsOneWidget);
    for (final label in ['Cancel', 'Sign out']) {
      expect(
        find.descendant(of: scroll, matching: find.text(label)),
        findsOneWidget,
      );
    }
  });
}

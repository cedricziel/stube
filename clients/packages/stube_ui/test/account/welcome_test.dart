import 'dart:convert';
import 'dart:ui' show Tristate;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// What a first launch shows before the address form.
void main() {
  const heading = 'Stube Photos';
  const line = "Your family's photos, kept on your own server at home.";

  Widget app({
    ThemeData? theme,
    bool welcome = true,
    VoidCallback? guest,
    http.Client? client,
    Widget Function(VoidCallback useAnotherAddress)? signIn,
  }) => MaterialApp(
    theme: theme ?? StubeTheme.light(),
    home: ServerConnectScreen(
      registry: ServerRegistry.release(
        httpClient: client ?? MockClient((_) async => http.Response('', 404)),
        storage: InMemoryServerStorage(),
      ),
      welcome: welcome ? const (title: heading, line: line) : null,
      onGuestUpload: guest,
      signIn: (server, title, notice, useAnotherAddress) =>
          signIn?.call(useAnotherAddress) ??
          SignInStep(server: server, title: title, onSignIn: () {}),
    ),
  );

  Finder connectToYours() =>
      find.widgetWithText(FilledButton, 'Connect to your Stube');

  bool focused(WidgetTester tester, String text) =>
      tester
          .getSemantics(find.text(text))
          .getSemanticsData()
          .flagsCollection
          .isFocused ==
      Tristate.isTrue;

  testWidgets('a_first_launch_says_what_the_app_is_before_any_field', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(app());
    await tester.pumpAndSettle();

    expect(find.text(line), findsOneWidget);
    expect(
      tester
          .getSemantics(find.text(heading))
          .getSemanticsData()
          .flagsCollection
          .isHeader,
      isTrue,
    );
    expect(focused(tester, heading), isTrue);
    expect(connectToYours(), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Send a file as a guest'), findsNothing);
    semantics.dispose();
  });

  testWidgets('connect_leads_to_the_address_and_back_returns_to_welcome', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(app());
    await tester.tap(connectToYours());
    await tester.pumpAndSettle();

    expect(find.byType(TextField), findsOneWidget);
    expect(focused(tester, 'Find your Stube'), isTrue);

    await tester.tap(find.byType(BackButtonIcon));
    await tester.pumpAndSettle();

    expect(connectToYours(), findsOneWidget);
    expect(focused(tester, heading), isTrue);

    await tester.tap(connectToYours());
    await tester.pumpAndSettle();
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    expect(connectToYours(), findsOneWidget, reason: 'the system Back too');
    semantics.dispose();
  });

  testWidgets('without_a_welcome_the_address_form_comes_at_once', (
    tester,
  ) async {
    await tester.pumpWidget(app(welcome: false));

    expect(find.byType(TextField), findsOneWidget);
    expect(connectToYours(), findsNothing);
    expect(find.byType(BackButtonIcon), findsNothing);
  });

  testWidgets('a_guest_can_send_a_file_from_welcome', (tester) async {
    var asked = 0;
    await tester.pumpWidget(app(guest: () => asked++));

    await tester.tap(find.text('Send a file as a guest'));

    expect(asked, 1);
  });

  testWidgets('welcome_fits_320dp_at_2x_text_in_both_themes', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(theme: theme, guest: () {}));
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull, reason: 'no overflow');
      expect(
        tester.getSize(connectToYours()).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );
      await tester.ensureVisible(find.text(line));
      expect(tester.getRect(find.text(line)).right, lessThanOrEqualTo(320));
    }
  });

  testWidgets('the_doorway_is_lit_in_both_themes', (tester) async {
    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(theme: theme));
      await tester.pumpAndSettle();

      final inside =
          tester
                  .widget<Container>(
                    find.byKey(const ValueKey('doorway-light')),
                  )
                  .decoration!
              as BoxDecoration;
      expect(inside.color!.computeLuminance(), greaterThan(0.6));
      expect(inside.color, isNot(theme.colorScheme.secondary), reason: 'sun');
    }
  });

  testWidgets('a_saved_server_leaves_no_way_back_to_welcome', (tester) async {
    const home = 'https://home.example.org';
    http.Response json(Object body) => http.Response(
      jsonEncode(body),
      200,
      headers: {'content-type': 'application/json'},
    );
    await tester.pumpWidget(
      app(
        client: MockClient(
          (request) async => request.url.path == '/.well-known/stube'
              ? json({
                  'name': 'stube',
                  'version': '0.1.0',
                  'modules': const <Object?>[],
                  'links': {
                    'openid-configuration':
                        '$home/.well-known/openid-configuration',
                  },
                })
              : json({
                  'issuer': home,
                  'authorization_endpoint': '$home/oauth/authorize',
                  'token_endpoint': '$home/oauth/token',
                  'jwks_uri': '$home/.well-known/jwks.json',
                }),
        ),
        signIn: (useAnotherAddress) => TextButton(
          onPressed: useAnotherAddress,
          child: const Text('Use a different address'),
        ),
      ),
    );
    await tester.tap(connectToYours());
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), home);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use a different address'));
    await tester.pumpAndSettle();

    expect(find.byType(TextField), findsOneWidget);
    expect(find.byType(BackButtonIcon), findsNothing);
  });
}

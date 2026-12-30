import 'dart:convert';
import 'dart:ui' show Tristate;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// A server that was just checked is shown as found, above its sign-in.
void main() {
  const home = 'https://home.example.org';
  const long =
      'https://public-server-with-a-very-long-host-name.household-photos.example.net';
  const explanation =
      'It opens in a browser window, where your passkeys and saved sign-ins work.';

  http.Response json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  http.Client serving(String origin) => MockClient(
    (request) async => switch (request.url.path) {
      '/.well-known/stube' => json({
        'name': 'stube',
        'version': '0.1.0',
        'modules': const <Object?>[],
        'links': {
          'openid-configuration': '$origin/.well-known/openid-configuration',
        },
      }),
      '/.well-known/openid-configuration' => json({
        'issuer': origin,
        'authorization_endpoint': '$origin/oauth/authorize',
        'token_endpoint': '$origin/oauth/token',
        'jwks_uri': '$origin/.well-known/jwks.json',
      }),
      _ => http.Response('', 404),
    },
  );

  Widget app(String origin, {ThemeData? theme}) => MaterialApp(
    theme: theme ?? StubeTheme.light(),
    home: ServerConnectScreen(
      registry: ServerRegistry.release(
        httpClient: serving(origin),
        storage: InMemoryServerStorage(),
      ),
      signIn: (server, title, notice, useAnotherAddress) => SignInStep(
        server: server,
        title: title,
        notice: notice,
        onSignIn: () {},
        onUseAnotherAddress: useAnotherAddress,
      ),
    ),
  );

  Future<void> connect(WidgetTester tester, String origin) async {
    await tester.enterText(find.byType(TextField), origin);
    await tester.pump();
    final button = find.widgetWithText(FilledButton, 'Connect');
    await tester.ensureVisible(button);
    await tester.pump();
    await tester.tap(button);
    await tester.pumpAndSettle();
  }

  testWidgets('the_form_says_which_address_to_type', (tester) async {
    await tester.pumpWidget(app(home));

    expect(
      find.text(
        'Type the address you use at home. Whoever set up Stube can tell you.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a_checked_server_is_one_found_row_over_the_browser_sign_in', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(app(home));

    await connect(tester, home);

    final heading = tester.getSemantics(find.text('Find your Stube'));
    expect(heading.getSemanticsData().flagsCollection.isHeader, isTrue);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(find.text('Found'), findsOneWidget);
    expect(
      tester
          .widgetList<StubeIcon>(find.byType(StubeIcon))
          .map((icon) => icon.name),
      containsAll(<String>['household', 'check']),
    );
    expect(
      find.widgetWithText(FilledButton, 'Sign in with browser'),
      findsOneWidget,
    );
    expect(find.text(explanation), findsOneWidget);
    expect(find.text('Use a different address'), findsOneWidget);
    expect(find.textContaining('Connected to'), findsNothing);
    expect(find.text('stube'), findsNothing, reason: 'not a household name');
    semantics.dispose();
  });

  testWidgets('focus_and_the_announcement_go_to_what_was_found', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(app(home));

    await connect(tester, home);

    final row = tester
        .getSemantics(find.text('home.example.org'))
        .getSemanticsData();
    expect(row.label, allOf(contains('home.example.org'), contains('Found')));
    expect(row.flagsCollection.isLiveRegion, isTrue);
    expect(row.flagsCollection.isFocused, Tristate.isTrue);
    semantics.dispose();
  });

  testWidgets('found_stands_out_and_the_explanation_stays_quiet', (
    tester,
  ) async {
    double contrast(Color a, Color b) {
      final [low, high] = [a.computeLuminance(), b.computeLuminance()]..sort();
      return (high + 0.05) / (low + 0.05);
    }

    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(home, theme: theme));
      await connect(tester, home);

      final colors = theme.colorScheme;
      final found = tester.widget<Text>(find.text('Found'));
      expect(found.style!.color, colors.primary);
      expect(
        tester
            .widgetList<StubeIcon>(find.byType(StubeIcon))
            .singleWhere((icon) => icon.name == 'check')
            .color,
        colors.primary,
      );
      final help = tester.widget<Text>(find.text(explanation)).style!;
      expect(help.fontSize, theme.textTheme.bodySmall!.fontSize);
      expect(help.fontWeight, theme.textTheme.bodySmall!.fontWeight);
      expect(help.color, colors.onSurfaceVariant);

      final card = tester.widget<Material>(
        find.descendant(of: find.byType(Card), matching: find.byType(Material)),
      );
      expect(contrast(colors.primary, card.color!), greaterThanOrEqualTo(4.5));
      expect(
        contrast(colors.onSurfaceVariant, theme.scaffoldBackgroundColor),
        greaterThanOrEqualTo(4.5),
      );
    }
  });

  testWidgets('found_fits_320dp_at_2x_text_in_both_themes', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(long, theme: theme));
      await connect(tester, long);

      expect(tester.takeException(), isNull, reason: 'no overflow');
      final row = tester.getRect(
        find.byWidgetPredicate(
          (widget) =>
              widget is Text &&
              (widget.semanticsLabel ?? widget.data) ==
                  shownAddress(Uri.parse(long)),
        ),
      );
      expect(row.left, greaterThanOrEqualTo(0));
      expect(row.right, lessThanOrEqualTo(320));
      expect(
        tester
            .getSize(find.widgetWithText(FilledButton, 'Sign in with browser'))
            .height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );
    }
  });
}

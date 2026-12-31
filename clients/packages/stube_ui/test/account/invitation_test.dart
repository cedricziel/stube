import 'dart:convert';
import 'dart:ui' show Tristate;

import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Joining from a pasted invitation link: the link goes to the browser and nowhere else.
void main() {
  const home = 'https://home.example.org';
  const token = 'secret-invitation-token';
  const link = '$home/invite/$token';
  const offer = 'I have an invitation link';
  const next = "When you've joined, come back here and sign in.";

  late List<Uri> requests;
  late List<Uri> opened;
  late InMemoryServerStorage storage;

  setUp(() {
    requests = [];
    opened = [];
    storage = InMemoryServerStorage();
  });

  http.Response json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  /// Every origin answers; [publicUrl] is the address they all say they are at.
  http.Client serving({bool down = false, String? publicUrl}) =>
      MockClient((request) async {
        requests.add(request.url);
        final at = publicUrl ?? request.url.origin;
        if (down) throw http.ClientException('no route', request.url);
        return switch (request.url.path) {
          '/.well-known/stube' => json({
            'name': 'stube',
            'public_url': ?publicUrl,
            'version': '0.1.0',
            'modules': const <Object?>[],
            'links': {
              'openid-configuration': '$at/.well-known/openid-configuration',
            },
          }),
          '/.well-known/openid-configuration' => json({
            'issuer': at,
            'authorization_endpoint': '$at/oauth/authorize',
            'token_endpoint': '$at/oauth/token',
            'jwks_uri': '$at/.well-known/jwks.json',
          }),
          _ => http.Response('', 404),
        };
      });

  Widget app({
    ThemeData? theme,
    bool down = false,
    String? publicUrl,
    bool opener = true,
    Future<bool> Function()? answer,
    ValueChanged<String>? onAddressChanged,
  }) => MaterialApp(
    theme: theme ?? StubeTheme.light(),
    home: ServerConnectScreen(
      registry: ServerRegistry.release(
        httpClient: serving(down: down, publicUrl: publicUrl),
        storage: storage,
      ),
      welcome: const (title: 'Stube Photos', line: 'A line.'),
      openLink: opener
          ? (url) {
              opened.add(url);
              return answer?.call() ?? Future.value(true);
            }
          : null,
      onAddressChanged: onAddressChanged,
      signIn: (server, title, notice, useAnotherAddress) => SignInStep(
        server: server,
        title: title,
        notice: notice,
        onSignIn: () {},
        onUseAnotherAddress: useAnotherAddress,
      ),
    ),
  );

  Finder button(String text) => find.widgetWithText(FilledButton, text);

  String typed(WidgetTester tester) =>
      tester.widget<TextField>(find.byType(TextField)).controller!.text;

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  Future<void> paste(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump();
    await tap(tester, button('Open invitation'));
  }

  testWidgets('a_welcome_without_a_browser_offers_no_invitation', (
    tester,
  ) async {
    await tester.pumpWidget(app(opener: false));

    expect(find.text(offer), findsNothing);
  });

  testWidgets('the_invitation_offer_is_as_wide_as_connect', (tester) async {
    await tester.pumpWidget(app());

    expect(
      tester.getSize(find.widgetWithText(OutlinedButton, offer)).width,
      tester.getSize(button('Connect to your Stube')).width,
    );
  });

  testWidgets('open_invitation_follows_the_field', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(app());
    await tap(tester, find.text(offer));

    final field = tester.getRect(find.byType(TextField));
    final open = tester.getRect(button('Open invitation'));
    expect(open.top - field.bottom, lessThanOrEqualTo(32));
  });

  testWidgets('a_pasted_link_opens_in_the_browser_and_leads_to_sign_in', (
    tester,
  ) async {
    final drafts = <String>[];
    await tester.pumpWidget(app(onAddressChanged: drafts.add));
    await tap(tester, find.text(offer));
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.autocorrect, isFalse);
    expect(field.enableSuggestions, isFalse);
    expect(field.enableIMEPersonalizedLearning, isFalse);

    await paste(tester, '  $link ');

    expect(opened, [Uri.parse(link)]);
    expect(requests.map((url) => '$url'), everyElement(isNot(contains(token))));
    expect(
      (await storage.load()).map((s) => '${s.origin}'),
      everyElement(isNot(contains(token))),
    );
    expect(drafts.join(), isNot(contains(token)));
    expect(find.text(next), findsOneWidget);
    expect(button('Sign in with browser'), findsOneWidget);
    expect(find.textContaining(token), findsNothing);

    await tap(tester, find.text('Use a different address'));

    expect(find.text('Server address'), findsOneWidget);
    expect(typed(tester), isEmpty);
  });

  const moved = 'https://new.example.org';

  testWidgets('a_confirmed_move_opens_the_invitation_only_where_it_saved', (
    tester,
  ) async {
    await tester.pumpWidget(app(publicUrl: moved));
    await tap(tester, find.text(offer));
    await paste(tester, link);
    expect(opened, isEmpty, reason: 'nothing before the answer');

    await tap(tester, button('Use ${shownAddress(Uri.parse(moved))}'));

    expect(opened, [Uri.parse('$moved/invite/$token')]);
    expect((await storage.load()).map((s) => '${s.origin}'), [moved]);
    expect(requests.map((url) => '$url'), everyElement(isNot(contains(token))));
  });

  testWidgets('a_declined_move_opens_nothing', (tester) async {
    await tester.pumpWidget(app(publicUrl: moved));
    await tap(tester, find.text(offer));
    await paste(tester, link);

    await tap(tester, find.byType(TextButton).last);

    expect(opened, isEmpty);
    expect(await storage.load(), isEmpty);
  });

  testWidgets('a_default_port_or_capitals_open_the_same_link', (tester) async {
    await tester.pumpWidget(app());
    await tap(tester, find.text(offer));

    await paste(tester, 'https://HOME.example.org:443/invite/$token');

    expect(opened, [Uri.parse(link)]);
  });

  testWidgets('anything_but_an_https_invitation_is_refused_unasked', (
    tester,
  ) async {
    await tester.pumpWidget(app());
    await tap(tester, find.text(offer));

    for (final wrong in [
      'http://home.example.org/invite/$token',
      'home.example.org/invite/$token',
      '$home/invite/',
      '$home/invite/$token/more',
      '$home/invite/$token/',
      '$home/invite/%FF',
      '$home/invite/a%2Fb',
      '$home/app/$token',
      '$home/invite/$token?x=1',
      'https://someone@home.example.org/invite/$token',
      'Join us: $link',
    ]) {
      await paste(tester, wrong);

      expect(
        find.text("That isn't an invitation link. Paste the whole link."),
        findsOneWidget,
        reason: wrong,
      );
    }
    expect(requests, isEmpty);
    expect(opened, isEmpty);
  });

  testWidgets('a_server_that_does_not_answer_never_names_the_link', (
    tester,
  ) async {
    await tester.pumpWidget(app(down: true));
    await tap(tester, find.text(offer));

    await paste(tester, link);

    expect(find.textContaining('could not reach'), findsOneWidget);
    expect(opened, isEmpty);
    expect(
      find.byWidgetPredicate(
        (w) => w is Text && (w.data ?? '').contains(token),
      ),
      findsNothing,
    );
  });

  testWidgets('a_browser_that_does_not_open_keeps_the_person_on_the_page', (
    tester,
  ) async {
    for (final answer in <Future<bool> Function()>[
      () async => false,
      () async => throw PlatformException(code: 'x', message: link),
    ]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(answer: answer));
      await tap(tester, find.text(offer));

      await paste(tester, link);

      expect(
        find.text("Couldn't open your browser. Try again."),
        findsOneWidget,
      );
      expect(button('Open invitation'), findsOneWidget);
      expect(typed(tester), link);
    }
  });

  testWidgets('leaving_forgets_the_link', (tester) async {
    await tester.pumpWidget(app());
    await tap(tester, find.text(offer));
    await tester.enterText(find.byType(TextField), link);

    await tester.tap(find.byType(BackButtonIcon));
    await tester.pumpAndSettle();
    await tap(tester, find.text(offer));

    expect(typed(tester), isEmpty);
  });

  testWidgets('the_invitation_page_fits_320dp_at_2x_text_in_both_themes', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(app(theme: theme));
      await tap(tester, find.text(offer));

      expect(tester.takeException(), isNull, reason: 'no overflow');
      expect(
        tester
            .getSemantics(find.text('Use your invitation'))
            .getSemanticsData()
            .flagsCollection
            .isFocused,
        Tristate.isTrue,
      );
      expect(
        tester.getSize(button('Open invitation')).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );
    }
    semantics.dispose();
  });
}

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';

void main() {
  late Directory locks;
  setUp(() => locks = Directory.systemTemp.createTempSync('albums-header'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> openAlbums(
    WidgetTester tester, {
    required Size size,
    double textScale = 1,
    Widget pill = const Text('The pill'),
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final client = MockClient(
      (_) async => http.Response(
        jsonEncode({'items': <Object>[], 'next_cursor': null}),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );
    addTearDown(client.close);
    final session = await albumSession(
      tester,
      accountId: 'stube:identity:account:alex',
      locks: locks,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          libraryContentBuilder: (_) => const Text('The Library'),
          backupPill: (_) => pill,
        ),
      ),
    );
    await settle(tester);
    await tester.tap(find.text('Albums'));
    await settle(tester);
  }

  Finder inBar(Finder finder) =>
      find.descendant(of: find.byType(AppBar), matching: finder);

  testWidgets('a_phone_has_the_pill_and_a_round_new_album_button_on_top', (
    tester,
  ) async {
    await openAlbums(tester, size: const Size(390, 844));

    expect(inBar(find.text('The pill')), findsOneWidget);
    final add = inBar(find.byTooltip('New album'));
    expect(add, findsOneWidget);
    expect(find.text('New album'), findsNothing);
    // The plus is drawn in the colour made to sit on the button.
    expect(
      tester.widget<Icon>(find.byIcon(Icons.add)).color,
      StubeTheme.light().colorScheme.onPrimary,
    );
    expect(
      tester.getSize(find.ancestor(of: add, matching: find.byType(IconButton))),
      const Size(48, 48),
    );

    await tester.tap(add);
    await settle(tester);
    expect(find.byType(TextField), findsWidgets);
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(inBar(find.byTooltip('New album')), findsOneWidget);
  });

  testWidgets('a_wide_window_names_the_new_album_button', (tester) async {
    await openAlbums(tester, size: const Size(834, 1194));

    expect(
      inBar(find.widgetWithText(FilledButton, 'New album')),
      findsOneWidget,
    );
    expect(find.text('New album'), findsOneWidget);
  });

  testWidgets('new_album_is_only_offered_for_my_albums', (tester) async {
    await openAlbums(tester, size: const Size(390, 844));

    await tester.tap(find.text('Shared with me'));
    await settle(tester);
    expect(find.byTooltip('New album'), findsNothing);
  });

  testWidgets('the_title_line_fits_a_small_phone_with_large_text', (
    tester,
  ) async {
    // The pill is its icon alone where its words do not fit.
    await openAlbums(
      tester,
      size: const Size(320, 568),
      textScale: 2,
      pill: const SizedBox(width: 48, height: 48),
    );

    expect(inBar(find.byTooltip('New album')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}

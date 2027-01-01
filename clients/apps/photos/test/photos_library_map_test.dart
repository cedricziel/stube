import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/photos_map_page.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_photos/test/support/map_server.dart';
import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';

void main() {
  late Directory locks;
  late MapServer map;
  late bool active;

  setUpAll(loadBundledFont);

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-map');
    map = MapServer();
    active = true;
  });

  tearDown(() => locks.delete(recursive: true));

  Future<void> start(WidgetTester tester) async {
    final session = await albumSession(
      tester,
      accountId: subject,
      locks: locks,
    );
    final client = MockClient(
      (request) async =>
          map.answer(request) ??
          http.Response(
            jsonEncode({'items': <Object>[], 'next_cursor': null}),
            200,
            headers: {'content-type': 'application/json'},
          ),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: client,
          isSessionActive: (AccountSession _) => active,
          onAuthenticationFailure: (_) async {},
          onReauthenticate: (_) {},
          libraryContentBuilder: (_) => const Text('The library'),
        ),
      ),
    );
    await settle(tester);
    await tester.tap(find.bySemanticsLabel(RegExp('^Albums\nTab ')));
    await settle(tester);
  }

  final row = find.widgetWithText(ListTile, 'Map');

  testWidgets('opens the map and the photos of a place', (tester) async {
    await start(tester);
    await tester.tap(row);
    final denver = find.bySemanticsLabel('Denver, 1 photo');
    await settleOrFail(
      tester,
      done: () => denver.evaluate().isNotEmpty,
      what: 'the photos on the map',
    );
    expect(find.byType(PhotosMapPage), findsOneWidget);

    await tester.tap(denver);
    await settle(tester);
    expect(find.widgetWithText(StubePageBar, 'Denver'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNWidgets(2));

    await tester.tap(find.byTooltip('Back to the map'));
    await settle(tester);
    await tester.tap(find.byTooltip('Back to Albums'));
    await settle(tester);
    expect(row, findsOneWidget);
  });

  testWidgets('is not offered by a server without it', (tester) async {
    map.status = 404;
    await start(tester);
    expect(find.text('New album'), findsOneWidget);
    expect(row, findsNothing);
  });
}

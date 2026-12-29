import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';

const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _album = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _photos = 60;

http.Response _page(List<Object> items) => http.Response(
  jsonEncode({'items': items, 'next_cursor': null}),
  200,
  headers: {'content-type': 'application/json'},
);

/// A server with one album of [_photos] photos that have no thumbnails yet.
http.Client _server({String description = ''}) => MockClient((request) async {
  final path = request.url.path;
  if (path == '/api/photos/v1/albums') {
    return _page([
      {
        'count': _photos,
        'description': description,
        'id': _album,
        'role': 'owner',
        'shared': false,
        'title': 'Hillside',
        'updated_at': '2026-01-01T00:00:00Z',
      },
    ]);
  }
  if (path == '/api/photos/v1/albums/left-behind') {
    return _page([
      {
        'id': 'stube:photos:album:55555555-5555-7555-8555-555555555555',
        'title': 'Summer',
        'left_by': 'stube:core:account:00000000-0000-7000-8000-00000000005a',
        'everyone_in_household': false,
        'people': 2,
      },
    ]);
  }
  if (path.endsWith('/albums/$_album')) {
    return http.Response(
      jsonEncode({
        'description': '',
        'id': 'stube:photos:album:$_album',
        'role': 'owner',
        'title': 'Hillside',
        'updated_at': '2026-01-01T00:00:00Z',
        'revision': 1,
        'sort': 'taken_desc',
        'created_at': '2026-01-01T00:00:00Z',
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
  }
  if (path.endsWith('/assets')) {
    return _page([
      for (var i = 0; i < _photos; i++)
        {
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'id':
              'stube:photos:asset:00000000-0000-7000-8000-${'$i'.padLeft(12, '0')}',
          'kind': 'photo',
          'taken_local': '2026-01-01T00:00:00',
          'thumb_v': 'v1',
          'thumbhash': 'AQID',
        },
    ]);
  }
  if (path.contains('/thumbnail/')) {
    return http.Response(
      '{"type":"urn:stube:problem:derivative-unavailable",'
      '"title":"No thumbnail yet","status":404}',
      404,
      headers: {'content-type': 'application/problem+json'},
    );
  }
  return http.Response('', 404);
});

void main() {
  late Directory locks;
  late http.Client client;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-page');
    client = _server();
  });

  tearDown(() async {
    client.close();
    await locks.delete(recursive: true);
  });

  Future<void> openAlbums(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final session = await albumSession(tester, accountId: _alex, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          onReauthenticate: (_) {},
          onSignOut: (_) async {},
          libraryContentBuilder: (_) => const Text('The Library'),
        ),
      ),
    );
    await settle(tester);
    await tester.tap(find.text('Albums').last);
    await settle(tester);
  }

  /// The top of the open album: a phone's cover, else the page bar.
  Finder albumTop(Size size) => size.width < 600
      ? find.byKey(const ValueKey('album-cover-header'))
      : find.byType(StubePageBar);

  Future<void> openAlbum(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
  }) async {
    await openAlbums(tester, size: size, textScale: textScale);
    await tester.ensureVisible(find.text('Hillside'));
    await tester.pump();
    await tester.tap(find.text('Hillside'));
    await settle(tester);
    expect(find.byType(StubeMediaGrid), findsOneWidget);
  }

  testWidgets('open_album_has_one_bar_with_its_name_and_count', (tester) async {
    await openAlbum(tester);
    final top = albumTop(const Size(390, 844));
    expect(find.byType(AppBar), findsNothing);
    expect(
      find.descendant(of: top, matching: find.text('Hillside')),
      findsOneWidget,
    );
    expect(find.textContaining('$_photos items'), findsOneWidget);
    expect(find.byTooltip('Account'), findsNothing);

    await tester.tap(find.byTooltip('Back to Albums'));
    await settle(tester);
    expect(albumTop(const Size(390, 844)), findsNothing);
    expect(find.byType(AppBar), findsOneWidget);
    expect(find.byTooltip('Account'), findsOneWidget);
  });

  for (final (name, size, textScale) in const [
    ('', Size(390, 844), 1.0),
    ('_on_a_small_phone_with_large_text', Size(320, 568), 2.0),
    ('_in_landscape', Size(844, 390), 1.0),
  ]) {
    testWidgets('album_pages_share_one_bar$name', (tester) async {
      await openAlbums(tester, size: size, textScale: textScale);
      final left = StubeTheme.light().extension<StubeTokens>()!.space5;
      final pane = tester.getRect(find.byType(IndexedStack)).left;
      expect(
        find.descendant(of: find.byType(AppBar), matching: find.text('Albums')),
        findsOneWidget,
      );
      expect(
        tester.getRect(find.byType(PhotosAlbumCover).first).left,
        pane + left,
      );

      for (final (open, title) in [
        // A phone has the round plus; a wider window names it.
        (
          size.width < 600
              ? find.byTooltip('New album')
              : find.text('New album'),
          'New album',
        ),
        (find.text('Hillside'), 'Hillside'),
        (find.text('Albums left behind (1)'), 'Albums left behind'),
      ]) {
        await tester.ensureVisible(open);
        await tester.pump();
        await tester.tap(open);
        await settle(tester);
        final top = title == 'Hillside'
            ? albumTop(size)
            : find.byType(StubePageBar);
        expect(
          find.byType(AppBar),
          title == 'Hillside' && size.width < 600
              ? findsNothing
              : findsOneWidget,
        );
        expect(
          find.descendant(of: top, matching: find.text(title)),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
        await tester.tap(find.byTooltip('Back to Albums'));
        await settle(tester);
        expect(top, findsNothing);
        expect(find.text('Hillside'), findsOneWidget);
      }
    });
  }

  testWidgets('library_tab_keeps_its_bar_while_an_album_is_open', (
    tester,
  ) async {
    await openAlbum(tester);
    await tester.tap(find.text('Library'));
    await settle(tester);
    expect(find.text('The Library'), findsOneWidget);
    expect(find.byTooltip('Account'), findsOneWidget);

    await tester.tap(find.text('Albums').last);
    await settle(tester);
    expect(find.textContaining('$_photos items'), findsOneWidget);
    expect(find.byTooltip('Account'), findsNothing);
  });

  testWidgets('a_long_description_shows_two_lines_and_offers_more', (
    tester,
  ) async {
    client = _server(description: 'A long walk by the lake. ' * 12);
    await openAlbum(tester);
    final words = find.textContaining('A long walk');
    final two = tester.getSize(words).height;

    await tester.tap(find.text('More'));
    await tester.pump();
    expect(tester.getSize(words).height, greaterThan(two));
    await tester.tap(find.text('Less'));
    await tester.pump();
    expect(tester.getSize(words).height, two);
  });

  testWidgets('a_short_description_has_no_more', (tester) async {
    client = _server(description: 'A long walk');
    await openAlbum(tester);

    expect(find.text('A long walk'), findsOneWidget);
    expect(find.text('More'), findsNothing);
  });

  testWidgets('album_photos_run_edge_to_edge_and_the_header_keeps_its_margin', (
    tester,
  ) async {
    client = _server(description: 'A long walk');
    await openAlbum(tester);
    final tokens = StubeTheme.light().extension<StubeTokens>()!;
    final grid = tester.getRect(find.byType(StubeMediaGrid));
    // The cover reaches the top of the window.
    expect(grid.top, 0);
    expect(grid.bottom, tester.getRect(find.byType(NavigationBar)).top);
    final tiles = [
      for (final tile in find.byType(StubeMediaTile).evaluate())
        tester.getRect(find.byWidget(tile.widget)),
    ];
    expect(tiles.map((tile) => tile.left).reduce((a, b) => a < b ? a : b), 0);
    expect(
      tiles.map((tile) => tile.right).reduce((a, b) => a > b ? a : b),
      moreOrLessEquals(390, epsilon: 0.1),
    );
    expect(tester.getRect(find.text('A long walk')).left, tokens.space5);
  });

  for (final (name, size, textScale) in const [
    ('small_phone', Size(320, 568), 1.0),
    ('small_phone_with_large_text', Size(320, 568), 2.0),
    ('landscape', Size(844, 390), 1.0),
  ]) {
    testWidgets('open_album_fits_$name', (tester) async {
      await openAlbum(tester, size: size, textScale: textScale);
      expect(tester.takeException(), isNull);
      expect(find.byTooltip('Back to Albums').hitTestable(), findsOneWidget);
      expect(find.byType(StubeMediaTile).hitTestable(), findsWidgets);
    });
  }
}

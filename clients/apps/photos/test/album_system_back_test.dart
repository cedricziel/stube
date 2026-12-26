import 'dart:async';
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
import 'support/edit_album.dart';

const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _album = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _summary = {
  'description': '',
  'id': _album,
  'role': 'owner',
  'title': 'Hillside',
  'updated_at': '2026-01-01T00:00:00Z',
};
final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

http.Response _page(List<Object> items) =>
    _json({'items': items, 'next_cursor': null});

void main() {
  late Directory locks;
  late http.Client client;
  Completer<http.Response>? removal;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-back');
    removal = null;
    client = MockClient((request) async {
      final path = request.url.path;
      if (request.method != 'GET') {
        return (removal = Completer<http.Response>()).future;
      }
      if (path == '/api/photos/v1/albums') {
        return _page([
          {..._summary, 'count': 1, 'shared': false},
        ]);
      }
      if (path == '/api/photos/v1/albums/left-behind') {
        return _page([
          {
            'id': 'stube:photos:album:55555555-5555-7555-8555-555555555555',
            'title': 'Summer',
            'left_by':
                'stube:core:account:00000000-0000-7000-8000-00000000005a',
            'everyone_in_household': false,
            'people': 2,
          },
        ]);
      }
      if (path.endsWith('/assets')) {
        return _page([
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': 'stube:photos:asset:00000000-0000-7000-8000-000000000001',
            'kind': 'photo',
            'taken_local': '2026-01-01T00:00:00',
            'thumb_v': 'v1',
            'thumbhash': 'AQID',
          },
        ]);
      }
      if (path.contains('/thumbnail/')) return http.Response.bytes(_png, 200);
      if (path.endsWith('/albums/$_album')) {
        return _json({
          ..._summary,
          'id': 'stube:photos:album:$_album',
          'revision': 1,
          'sort': 'taken_desc',
          'created_at': '2026-01-01T00:00:00Z',
        });
      }
      return http.Response('', 404);
    });
  });

  tearDown(() async {
    client.close();
    await locks.delete(recursive: true);
  });

  Future<void> start(WidgetTester tester) async {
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
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await tester.pump();
    await settle(tester);
    // The viewer slides in and out over the album.
    await tester.pump(const Duration(seconds: 1));
  }

  /// Whether a system Back would leave the app now, which is what Android's predictive back shows.
  bool leaves(WidgetTester tester) {
    final route = ModalRoute.of(tester.element(find.byType(Scaffold).first))!;
    return route.isFirst &&
        route.popDisposition != RoutePopDisposition.doNotPop;
  }

  Future<void> back(WidgetTester tester) async {
    expect(leaves(tester), isFalse, reason: 'Back stays in the app');
    await tester.binding.handlePopRoute();
    await tester.pump();
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
  }

  Finder onScreen(String text) => find.text(text).hitTestable();

  Future<void> openPhoto(WidgetTester tester) async {
    await start(tester);
    await tap(tester, find.text('Albums'));
    await tap(tester, find.text('Hillside'));
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );
    await tap(tester, find.byType(StubeMediaTile));
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  }

  testWidgets('back_leaves_a_photo_then_the_album_then_the_tab', (
    tester,
  ) async {
    await openPhoto(tester);

    await back(tester);
    expect(find.byType(StubeMediaTile).hitTestable(), findsOneWidget);
    await back(tester);
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(onScreen('Hillside'), findsOneWidget);
    await back(tester);
    expect(onScreen('The Library'), findsOneWidget);
    expect(leaves(tester), isTrue);
  });

  testWidgets('back_in_the_library_leaves_an_open_album_alone', (tester) async {
    await start(tester);
    await tap(tester, find.text('Albums'));
    await tap(tester, find.text('Hillside'));
    await tap(tester, find.text('Library'));
    expect(leaves(tester), isTrue);

    await tap(tester, find.text('Albums'));
    expect(find.byType(StubeMediaTile).hitTestable(), findsOneWidget);
    expect(leaves(tester), isFalse);
  });

  testWidgets('back_waits_for_a_running_removal', (tester) async {
    await openPhoto(tester);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    await tester.tap(find.text('Remove'));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Removing from album'), findsOneWidget);

    expect(leaves(tester), isFalse);
    await tester.binding.handlePopRoute();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Removing from album'), findsOneWidget);

    removal!.complete(
      _json({
        'removed': ['stube:photos:asset:00000000-0000-7000-8000-000000000001'],
        'skipped': <Object>[],
      }),
    );
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Removing from album'), findsNothing);
    await back(tester);
    expect(find.byType(StubeMediaGrid), findsNothing);
    expect(onScreen('Hillside'), findsOneWidget);
  });

  testWidgets('back_leaves_the_editor_like_its_cancel', (tester) async {
    await start(tester);
    await tap(tester, find.text('Albums'));

    await tap(tester, find.text('New album'));
    await back(tester);
    expect(onScreen('Hillside'), findsOneWidget);

    await openAlbumEditor(tester, 'Hillside', () => tester.pumpAndSettle());
    await tap(tester, find.text('Delete album'));
    await back(tester);
    expect(find.text('Delete album'), findsOneWidget, reason: 'only asked');
    await back(tester);
    expect(find.text('Delete album'), findsNothing);
    expect(onScreen('Hillside'), findsOneWidget);

    await tap(tester, find.text('Hillside'));
    await tap(tester, find.byTooltip('Edit album Hillside'));
    await back(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
    await back(tester);
    expect(find.byTooltip('Back to Albums'), findsNothing);
  });

  testWidgets('back_leaves_the_albums_left_behind', (tester) async {
    await start(tester);
    await tap(tester, find.text('Albums'));
    await tap(tester, find.text('Albums left behind (1)'));
    expect(find.text('Summer'), findsOneWidget);

    await back(tester);
    expect(find.text('Summer'), findsNothing);
    expect(onScreen('Hillside'), findsOneWidget);
  });

  testWidgets('back_leaves_sharing_for_the_album', (tester) async {
    final session = await albumSession(tester, accountId: _alex, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumsSection(
            fillsPage: true,
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
          ),
        ),
      ),
    );
    await settle(tester);
    await tap(tester, find.text('Hillside'));
    await tap(tester, find.byTooltip('Share album Hillside'));
    expect(find.byTooltip('Back to album'), findsOneWidget);

    await back(tester);
    expect(find.byTooltip('Back to album'), findsNothing);
    expect(find.byTooltip('Share album Hillside'), findsOneWidget);
    await back(tester);
    expect(onScreen('Hillside'), findsOneWidget);
    expect(leaves(tester), isTrue, reason: 'no tab behind the list here');
  });
}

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

const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _album = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

String _id(int n) =>
    'stube:photos:asset:00000000-0000-7000-8000-${'$n'.padLeft(12, '0')}';

Map<String, Object> _photo(int n) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(n),
  'kind': 'photo',
  'taken_local': '2026-07-0${n}T09:30:00',
  'thumb_v': 'v1',
};

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status == 200
        ? 'application/json'
        : 'application/problem+json',
  },
);

http.Response _problem(int status, String type) => _json({
  'type': 'urn:stube:problem:$type',
  'title': type,
  'status': status,
}, status);

/// One album whose photos come in [pages].
class _Server {
  List<List<int>> pages = [
    [1, 2],
  ];
  String role = 'owner';
  bool pageFails = false;
  Completer<void>? pageGate;
  final denied = <int>{};

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    if (path == '/api/photos/v1/albums') {
      final shared = request.url.queryParameters['filter'] == 'shared';
      return _json({
        'items': [
          if (shared == (role != 'owner'))
            {
              'count': pages.expand((page) => page).length,
              'description': '',
              'id': _album,
              'owner': _alex,
              'role': role,
              'shared': shared,
              'title': 'Hillside',
              'updated_at': '2026-01-01T00:00:00Z',
            },
        ],
        'next_cursor': null,
      });
    }
    if (path.endsWith('/albums/$_album/assets')) {
      final cursor = request.url.queryParameters['cursor'];
      if (cursor != null) {
        await pageGate?.future;
        if (pageFails) return _problem(500, 'internal');
      }
      final index = int.parse(cursor ?? '0');
      return _json({
        'items': [for (final n in pages[index]) _photo(n)],
        'next_cursor': index + 1 < pages.length ? '${index + 1}' : null,
      });
    }
    if (path.endsWith('/thumbnail/preview') &&
        denied.any((n) => path.contains(_id(n).split(':').last))) {
      return _problem(404, 'not-found');
    }
    if (path.contains('/thumbnail/')) return http.Response.bytes(_png, 200);
    return http.Response('', 404);
  });
}

void main() {
  late Directory locks;
  late _Server server;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-viewer');
    server = _Server();
  });

  tearDown(() async {
    server.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(tester);
    // The viewer slides in and out over the album.
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> openPhoto(WidgetTester tester) async {
    final session = await albumSession(tester, accountId: _alex, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: server.client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          onReauthenticate: (_) {},
          onSignOut: (_) async {},
          libraryContentBuilder: (_) => const Text('The Library'),
        ),
      ),
    );
    await settle(tester);
    await tap(tester, find.text('Albums'));
    await tap(tester, find.text('Hillside'));
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );
    await tap(tester, find.byType(StubeMediaTile).first);
  }

  testWidgets('album_photo_opens_in_the_library_viewer', (tester) async {
    await openPhoto(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(find.text('Jul 1, 2026'), findsOneWidget);
    expect(find.text('Still preview'), findsNothing);
    expect(find.text('Photo 1 of 2'), findsOneWidget);
    expect(find.text('Library').hitTestable(), findsNothing);

    await tap(tester, find.byTooltip('Next photo'));
    expect(find.text('Photo 2 of 2'), findsOneWidget);
    expect(find.byTooltip('Next photo'), findsNothing);

    await tap(tester, find.byTooltip('More actions'));
    expect(find.text('Add to album'), findsOneWidget);
    await tap(tester, find.text('Remove from album'));
    expect(
      find.textContaining('The photo stays in your library.'),
      findsOneWidget,
    );
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(
      find.textContaining('The photo stays in your library.'),
      findsNothing,
    );
    expect(find.text('Photo 2 of 2'), findsOneWidget);

    await tap(tester, find.byTooltip('Back to album contents'));
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
  });

  testWidgets('a_shared_photo_offers_only_what_its_viewer_may_do', (
    tester,
  ) async {
    server.role = 'viewer';
    await openPhoto(tester);
    expect(find.text('Photo 1 of 2'), findsOneWidget);
    for (final action in [
      'Photo info',
      'Add to album',
      'Send copy',
      'More actions',
    ]) {
      expect(find.byTooltip(action), findsNothing, reason: action);
    }
  });

  testWidgets('the_viewer_loads_on_and_shows_a_total_once_known', (
    tester,
  ) async {
    server
      ..pages = [
        [1],
        [2],
      ]
      ..pageGate = Completer<void>();
    await openPhoto(tester);
    expect(find.text('Photo 1'), findsOneWidget);

    server.pageGate!.complete();
    await settle(tester);
    expect(find.text('Photo 1 of 2'), findsOneWidget);
  });

  testWidgets('next_tries_again_when_more_photos_did_not_load', (tester) async {
    server
      ..pages = [
        [1],
        [2],
      ]
      ..pageFails = true;
    await openPhoto(tester);
    await tap(tester, find.byTooltip('Next photo'));
    expect(find.text('Couldn’t load more photos'), findsOneWidget);

    server.pageFails = false;
    await tap(tester, find.byTooltip('Next photo'));
    expect(find.text('Photo 2 of 2'), findsOneWidget);
    expect(find.text('Couldn’t load more photos'), findsNothing);
  });

  testWidgets('a_photo_that_is_gone_closes_the_viewer', (tester) async {
    server.denied.add(1);
    await openPhoto(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(
      find.text('This photo is no longer available in this album.'),
      findsOneWidget,
    );
    expect(find.byType(StubeMediaTile), findsOneWidget);
  });
}

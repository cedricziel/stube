import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';

const _me = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _readAt = '2026-03-04T05:06:07.000Z';
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEX/AAAZ4gk3AAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==';

String _id(int n) =>
    'stube:photos:album:00000000-0000-7000-8000-00000000000$n';

/// The server with albums of Bea's own, as [albums] describes them.
class _Home {
  _Home(this.albums);

  /// Extra list fields by album title, in list order.
  final Map<String, Map<String, Object?>> albums;

  final requests = <String>[];
  final seen = <String, String>{};

  /// Sent with an album's detail; null for a server that does not know it.
  String? readAt = _readAt;
  bool assetsFail = false;
  bool seenFails = false;
  bool empty = false;

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    requests.add('${request.method} $path');
    if (path == '/api/photos/v1/albums') {
      return _page([
        if (request.url.queryParameters['filter'] == 'owned')
          for (final (i, title) in albums.keys.indexed) _summary(i, title),
      ]);
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(base64Decode(_png), 200);
    }
    if (path.endsWith('/seen')) {
      if (seenFails) return _problem(503);
      seen[path] =
          (jsonDecode(request.body) as Map<String, dynamic>)['through']
              as String;
      return http.Response('', 204);
    }
    if (path.endsWith('/assets')) {
      if (assetsFail) return _problem(503);
      return _page([
        if (!empty)
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': 'stube:photos:asset:00000000-0000-7000-8000-000000000001',
            'kind': 'photo',
            'taken_local': '2026-01-01T00:00:00',
            'thumb_v': 'v1',
          },
      ]);
    }
    for (final (i, title) in albums.keys.indexed) {
      if (path.endsWith(_id(i).split(':').last)) {
        return _json({
          ..._summary(i, title),
          'revision': 1,
          'sort': 'taken_desc',
          'created_at': '2026-01-01T00:00:00Z',
          'read_at': ?readAt,
        });
      }
    }
    return _page(const []);
  });

  Map<String, Object?> _summary(int i, String title) => {
    'count': 1,
    'description': '',
    'id': _id(i),
    'owner': title.startsWith('Theirs') ? _alex : _me,
    'role': title.startsWith('Theirs') ? 'viewer' : 'owner',
    'shared': true,
    'title': title,
    'updated_at': '2026-01-01T00:00:00Z',
    ...albums[title]!,
  };

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _page(List<Object> items) =>
      _json({'items': items, 'next_cursor': null});

  static http.Response _problem(int status) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:unavailable',
      'title': 'Not now',
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('new-marks');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> show(
    WidgetTester tester,
    _Home home, {
    List<String>? add,
  }) async {
    final session = await albumSession(tester, accountId: _me, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: OwnerAlbumsSection(
              addAssetIds: add,
              session: session,
              httpClient: NoHouseholdOwner(home.client),
              isSessionActive: (_) => true,
              onAuthenticationFailure: (_) async {},
              retryDeadline: (_) => null,
              onRetryAfter: (_, _) {},
            ),
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.pump();
    await tester.tap(target);
    await settle(tester);
  }

  Future<void> openAndReturn(WidgetTester tester, String title) async {
    await tap(tester, find.text(title));
    await tap(tester, find.byTooltip('Back to Albums'));
  }

  testWidgets('a_tile_says_how_many_are_new', (tester) async {
    final semantics = tester.ensureSemantics();
    final home = _Home({
      'Lake': {'new_count': 3},
      'Theirs hills': {'never_opened': true, 'new_count': 0},
      'Sea': {'new_count': 100},
      'Quiet': {'new_count': 0},
      'Old server': {},
    });
    await show(tester, home);

    expect(find.text('3 new'), findsOneWidget);
    expect(find.text('New'), findsOneWidget);
    expect(find.text('99+ new'), findsOneWidget);
    expect(find.textContaining(RegExp(r'\bnew\b|^New$')), findsNWidgets(3));
    expect(find.bySemanticsLabel(RegExp(r'Lake\n3 new\n')), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('seeing_the_photos_marks_the_album_seen_and_drops_the_mark', (
    tester,
  ) async {
    final home = _Home({
      'Lake': {'new_count': 3},
      'Sea': {'new_count': 1},
    });
    await show(tester, home);

    await openAndReturn(tester, 'Lake');

    expect(home.seen.values, [_readAt]);
    expect(find.text('3 new'), findsNothing);
    expect(find.text('1 new'), findsOneWidget);
    // Read before the photos, so what arrives meanwhile stays new.
    final album = '/api/photos/v1/albums/${_id(0).split(':').last}';
    expect(
      home.requests.indexOf('GET $album'),
      lessThan(home.requests.indexOf('GET $album/assets')),
    );
  });

  testWidgets('an_emptied_album_is_seen_too', (tester) async {
    final home = _Home({
      'Lake': {'new_count': 1},
    })..empty = true;
    await show(tester, home);

    await openAndReturn(tester, 'Lake');

    expect(home.seen, hasLength(1));
    expect(find.text('1 new'), findsNothing);
  });

  testWidgets('photos_that_did_not_load_stay_new', (tester) async {
    final home = _Home({
      'Lake': {'new_count': 3},
    })..assetsFail = true;
    await show(tester, home);

    await openAndReturn(tester, 'Lake');

    expect(home.seen, isEmpty);
    expect(find.text('3 new'), findsOneWidget);
  });

  testWidgets('the_mark_stays_when_the_server_did_not_take_it', (tester) async {
    final home = _Home({
      'Lake': {'new_count': 3},
    })..seenFails = true;
    await show(tester, home);

    await openAndReturn(tester, 'Lake');

    expect(find.text('3 new'), findsOneWidget);
  });

  testWidgets('a_server_without_marks_is_not_told', (tester) async {
    final home = _Home({'Lake': {}})..readAt = null;
    await show(tester, home);

    await openAndReturn(tester, 'Lake');

    expect(home.requests.where((r) => r.endsWith('/seen')), isEmpty);
  });

  testWidgets('choosing_an_album_to_add_to_shows_no_marks', (tester) async {
    final home = _Home({
      'Lake': {'new_count': 3},
    });
    await show(
      tester,
      home,
      add: ['stube:photos:asset:00000000-0000-7000-8000-000000000002'],
    );

    expect(find.text('Lake'), findsOneWidget);
    expect(find.text('3 new'), findsNothing);
  });

  testWidgets('the_large_card_says_it_too', (tester) async {
    tester.view
      ..physicalSize = const Size(1200, 1200)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final home = _Home({
      'Lake': {
        'new_count': 3,
        'cover': 'stube:photos:asset:00000000-0000-7000-8000-000000000001',
      },
    });
    await show(tester, home);

    expect(find.byType(PhotosAlbumFeatureCard), findsOneWidget);
    expect(
      find.descendant(
        of: find.byType(PhotosAlbumFeatureCard),
        matching: find.text('3 new'),
      ),
      findsOneWidget,
    );
  });
}

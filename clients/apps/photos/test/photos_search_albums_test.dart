import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

String _albumUuid(int n) =>
    '018f0f3e-8b2a-7c11-9a4d-aaaa${n.toRadixString(16).padLeft(8, '0')}';

const _anna = 'stube:core:account:018f0f3e-8b2a-7c11-9a4d-00000000a001';
const _cover = '018f0f3e-8b2a-7c11-9a4d-0000000000c1';

Map<String, Object?> _hit(int n, String title) => {
  'deep_link': '/photos/album/${_albumUuid(n)}',
  'icon': 'photos',
  'id': 'stube:photos:album:${_albumUuid(n)}',
  'score': 1.0,
  'snippet': '',
  'title': title,
  'type': 'photos/album',
  'updated_at': '2026-01-01T00:00:00Z',
};

Map<String, Object?> _summary(
  int n,
  String title, {
  int count = 12,
  String? cover,
  String role = 'owner',
}) => {
  'count': count,
  'cover': ?cover,
  'description': '',
  'id': _albumUuid(n),
  'owner': role == 'owner' ? 'stube:core:account:me' : _anna,
  'role': role,
  'shared': role != 'owner',
  'title': title,
  'updated_at': '2026-01-01T00:00:00Z',
};

/// A synthetic household: the albums its member owns and is shared, and what the album search
/// returns for them.
class _World {
  _World(this.rig);

  final SearchRig rig;
  var owned = <Map<String, Object?>>[];
  var shared = <Map<String, Object?>>[];
  var hits = <Map<String, Object?>>[];
  var albumSearch = Completer<http.Response>.sync;
  Future<http.Response> Function(http.Request request)? albumAnswer;
  var photos = 3;
  final albumSearches = <String>[];

  http.Response _json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );

  void install() {
    rig.answer = (request) async {
      final path = request.url.path;
      if (path == '/api/v1/search') {
        if (request.url.queryParameters['type'] == 'photos/album') {
          albumSearches.add(request.url.queryParameters['query']!);
          if (albumAnswer case final answer?) return answer(request);
          return _json({
            'facets': <Object?>[],
            'facets_exact': true,
            'items': hits,
          });
        }
        return searchPage(0, photos);
      }
      if (path == '/api/photos/v1/albums') {
        final list = request.url.queryParameters['filter'] == 'shared'
            ? shared
            : owned;
        return _json({'items': list});
      }
      if (path == '/api/v1/household/members') {
        return _json({
          'items': [
            {
              'id': _anna,
              'username': 'anna',
              'display_name': 'Anna',
              'email': null,
              'role': 'member',
            },
          ],
        });
      }
      if (path == '/api/v1/household/modules') {
        return searchModules(photosEnabled: true);
      }
      if (path.endsWith('/assets')) return _json({'items': <Object?>[]});
      if (path.startsWith('/api/photos/v1/albums/')) {
        final id = path.split('/')[5];
        final all = [...owned, ...shared];
        final album = all.firstWhere((a) => a['id'] == id);
        return _json({
          ...album,
          'revision': 1,
          'sort': 'taken_desc',
          'created_at': '2026-01-01T00:00:00Z',
        });
      }
      return searchProblem(404, 'not-found');
    };
    rig.publish(
      searchConfirmed(
        rig.identity,
        sources: const ['photos/asset', 'photos/album'],
      ),
    );
  }
}

void main() {
  late SearchRig rig;
  late _World world;

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
  }) async {
    rig = await SearchRig.open(tester);
    world = _World(rig)..install();
    addTearDown(() => rig.locks.deleteSync(recursive: true));
    await rig.pump(albums: true, size: size);
  }

  Finder rows() => find.byType(PhotosAlbumRow);

  testWidgets('albums_come_above_the_photos_with_count_and_no_button', (
    tester,
  ) async {
    await open(tester);
    world
      ..owned = [_summary(1, 'Urlaub in Ligurien')]
      ..hits = [_hit(1, 'Urlaub in Ligurien')];

    await rig.submit('urlaub');

    expect(find.text('Albums'), findsOneWidget);
    expect(rows(), findsOneWidget);
    expect(find.text('Urlaub in Ligurien'), findsOneWidget);
    expect(find.text('12 items'), findsOneWidget);
    expect(find.textContaining('Show all albums'), findsNothing);
    expect(
      tester.getTopLeft(rows()).dy,
      lessThan(tester.getTopLeft(find.byType(StubeMediaTile).first).dy),
    );
    expect(world.albumSearches, ['urlaub']);
  });

  testWidgets('three_rows_then_show_all', (tester) async {
    await open(tester);
    world
      ..owned = [for (var n = 1; n <= 5; n++) _summary(n, 'Urlaub $n')]
      ..hits = [for (var n = 1; n <= 5; n++) _hit(n, 'Urlaub $n')];

    await rig.submit('urlaub');

    expect(rows(), findsNWidgets(3));
    expect(find.text('Show all albums (5)'), findsOneWidget);
    await tester.tap(find.text('Show all albums (5)'));
    await tester.pump();
    expect(rows(), findsNWidgets(5));
  });

  testWidgets('a_shared_album_names_who_shared_it', (tester) async {
    await open(tester);
    world
      ..owned = [_summary(1, 'Urlaub in Ligurien')]
      ..shared = [_summary(2, 'Urlaub am Meer', count: 1, role: 'viewer')]
      ..hits = [_hit(1, 'Urlaub in Ligurien'), _hit(2, 'Urlaub am Meer')];

    await rig.submit('urlaub');

    expect(find.text('1 item · Shared by Anna'), findsOneWidget);
    expect(find.text('12 items'), findsOneWidget);
  });

  testWidgets('no_group_without_albums', (tester) async {
    await open(tester);

    await rig.submit('urlaub');

    expect(find.text('Albums'), findsNothing);
    expect(rows(), findsNothing);
    expect(find.byType(StubeMediaTile), findsWidgets);
  });

  testWidgets('a_hit_in_neither_list_is_not_shown', (tester) async {
    await open(tester);
    world
      ..owned = [_summary(1, 'Urlaub in Ligurien')]
      ..hits = [_hit(1, 'Urlaub in Ligurien'), _hit(9, 'Secret')];

    await rig.submit('urlaub');

    expect(rows(), findsOneWidget);
    expect(find.text('Secret'), findsNothing);
  });

  testWidgets('albums_show_above_an_empty_photo_result', (tester) async {
    await open(tester);
    world
      ..photos = 0
      ..owned = [_summary(1, 'Urlaub in Ligurien')]
      ..hits = [_hit(1, 'Urlaub in Ligurien')];

    await rig.submit('urlaub');

    expect(rows(), findsOneWidget);
    expect(find.text(photosSearchEmptyTitle), findsOneWidget);
  });

  testWidgets('a_failed_albums_part_keeps_the_photos', (tester) async {
    await open(tester);
    world.albumAnswer = (_) async => searchProblem(503, 'unavailable');

    await rig.submit('urlaub');

    expect(find.text('Albums'), findsNothing);
    expect(find.byType(StubeMediaTile), findsWidgets);
    expect(find.text('Search is unavailable'), findsNothing);
  });

  testWidgets('failing_album_lists_keep_the_photos_and_show_no_albums', (
    tester,
  ) async {
    await open(tester);
    world.hits = [_hit(1, 'Urlaub in Ligurien')];
    final inner = rig.answer;
    rig.answer = (request) async => request.url.path == '/api/photos/v1/albums'
        ? searchProblem(500, 'internal')
        : inner(request);

    await rig.submit('urlaub');

    expect(rows(), findsNothing);
    expect(find.byType(StubeMediaTile), findsWidgets);
  });

  testWidgets('a_server_without_the_album_source_asks_for_no_albums', (
    tester,
  ) async {
    await open(tester);
    rig.publish(searchConfirmed(rig.identity));
    world.hits = [_hit(1, 'Urlaub in Ligurien')];

    await rig.submit('urlaub');

    expect(world.albumSearches, isEmpty);
    expect(
      rig.seen.where((r) => r.url.path == '/api/photos/v1/albums'),
      isEmpty,
    );
    expect(find.text('Albums'), findsNothing);
  });

  testWidgets('a_screen_without_a_host_asks_for_no_albums', (tester) async {
    rig = await SearchRig.open(tester);
    world = _World(rig)..install();
    addTearDown(() => rig.locks.deleteSync(recursive: true));
    await rig.pump();
    world.hits = [_hit(1, 'Urlaub in Ligurien')];

    await rig.submit('urlaub');

    expect(world.albumSearches, isEmpty);
    expect(find.text('Albums'), findsNothing);
  });

  testWidgets(
    'the_cover_comes_through_the_thumbnail_path_and_a_refusal_is_the_icon',
    (tester) async {
      await open(tester);
      world
        ..owned = [
          _summary(1, 'Mit Bild', cover: 'stube:photos:asset:$_cover'),
          _summary(2, 'Ohne Bild'),
        ]
        ..hits = [_hit(1, 'Mit Bild'), _hit(2, 'Ohne Bild')];

      await rig.submit('bild');
      await rig.settle();

      expect(rig.thumbs.where((r) => r.url.path.contains(_cover)), isNotEmpty);
      final covers = find.byType(PhotosAlbumCover);
      expect(
        find.descendant(of: covers.first, matching: find.byType(Image)),
        findsOneWidget,
      );
      expect(
        find.descendant(of: covers.last, matching: find.byType(StubeIcon)),
        findsOneWidget,
      );
    },
  );

  testWidgets('a_cover_the_person_may_not_see_is_the_icon', (tester) async {
    await open(tester);
    world
      ..owned = [_summary(1, 'Mit Bild', cover: 'stube:photos:asset:$_cover')]
      ..hits = [_hit(1, 'Mit Bild')];
    rig.thumbnail = (request) async => request.url.path.contains(_cover)
        ? searchProblem(404, 'not-found')
        : http.Response.bytes(searchPng, 200);

    await rig.submit('bild');
    await rig.settle();

    final cover = find.byType(PhotosAlbumCover);
    expect(
      find.descendant(of: cover, matching: find.byType(Image)),
      findsNothing,
    );
    expect(
      find.descendant(of: cover, matching: find.byType(StubeIcon)),
      findsOneWidget,
    );
    expect(rows(), findsOneWidget);
  });

  testWidgets('an_older_albums_answer_never_replaces_a_newer_one', (
    tester,
  ) async {
    await open(tester);
    world.owned = [_summary(1, 'Urlaub alt'), _summary(2, 'Urlaub neu')];
    final older = Completer<http.Response>();
    world.albumAnswer = (request) {
      final query = request.url.queryParameters['query'];
      if (query == 'urlau') return older.future;
      return Future.value(
        http.Response(
          jsonEncode({
            'facets': <Object?>[],
            'facets_exact': true,
            'items': [_hit(2, 'Urlaub neu')],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      );
    };

    await tester.enterText(find.byType(TextField), 'urlau');
    await tester.pump(const Duration(milliseconds: 250));
    await tester.enterText(find.byType(TextField), 'urlaub');
    await tester.pump(const Duration(milliseconds: 250));
    await rig.settle();
    older.complete(
      http.Response(
        jsonEncode({
          'facets': <Object?>[],
          'facets_exact': true,
          'items': [_hit(1, 'Urlaub alt')],
        }),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );
    await rig.settle();

    expect(find.text('Urlaub neu'), findsOneWidget);
    expect(find.text('Urlaub alt'), findsNothing);
  });

  testWidgets('an_album_opens_and_back_keeps_the_results', (tester) async {
    await open(tester);
    world
      ..photos = 60
      ..owned = [_summary(1, 'Urlaub in Ligurien')]
      ..hits = [_hit(1, 'Urlaub in Ligurien')];
    await rig.submit('urlaub');
    final position = tester
        .state<ScrollableState>(
          find.descendant(
            of: find.byType(StubeMediaGrid),
            matching: find.byType(Scrollable),
          ),
        )
        .position;
    position.jumpTo(24);
    await tester.pump();
    final offset = position.pixels;

    await tester.tap(rows());
    await rig.settle();
    expect(find.byType(OwnerAlbumContentsView), findsOneWidget);

    await tester.tap(find.byTooltip('Back to search results'));
    await tester.pump(const Duration(seconds: 1));
    await rig.settle();

    expect(find.byType(OwnerAlbumContentsView), findsNothing);
    expect(find.widgetWithText(TextField, 'urlaub'), findsOneWidget);
    expect(rows(), findsOneWidget);
    expect(position.pixels, offset);
  });
}

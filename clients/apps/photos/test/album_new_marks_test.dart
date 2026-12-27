import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';

const _me = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _readAt = '2026-03-04T05:06:07.000Z';
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEX/AAAZ4gk3AAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==';

String _id(int n) => 'stube:photos:album:00000000-0000-7000-8000-00000000000$n';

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
  bool listFails = false;

  /// One album to a page, to prove that every page counts.
  bool paged = false;

  /// The photos by number, and which of them are new to Bea.
  List<int> photos = [1];
  Set<int> newPhotos = {};

  /// What the first page's totals say; null for a server without them.
  Map<String, Object?>? totals;
  bool refusesSince = false;

  /// Holds back every album detail.
  Completer<void>? holdDetail;

  /// When the first read of an album's photos arrived.
  DateTime? photosAsked;

  /// The `new_since` of every read of an album's photos.
  final since = <String?>[];

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    requests.add('${request.method} $path');
    if (path == '/api/photos/v1/albums') {
      if (listFails) return _problem(503);
      final shared = request.url.queryParameters['filter'] == 'shared';
      final mine = [
        for (final (i, title) in albums.keys.indexed)
          if (title.startsWith('Theirs') == shared) _summary(i, title),
      ];
      if (!paged) return _page(mine);
      final at = int.parse(request.url.queryParameters['cursor'] ?? '0');
      return _json({
        'items': mine.skip(at).take(1).toList(),
        'next_cursor': at + 1 < mine.length ? '${at + 1}' : null,
      });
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
    if (path.endsWith('/assets/remove')) {
      final body = jsonDecode(request.body) as Map<String, dynamic>;
      photos.removeAt(0);
      return _json({'removed': body['assets'], 'skipped': <Object>[]});
    }
    if (path.endsWith('/assets')) {
      photosAsked ??= DateTime.now();
      since.add(request.url.queryParameters['new_since']);
      if (assetsFail) return _problem(503);
      if (refusesSince && since.last != null) {
        return http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:validation',
            'title': 'Invalid',
            'status': 400,
            'errors': [
              {'pointer': '/new_since', 'detail': 'not a past time'},
            ],
          }),
          400,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      return _json({
        'items': [
          if (!empty)
            for (final n in photos)
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id':
                    'stube:photos:asset:00000000-0000-7000-8000-00000000000$n',
                'kind': 'photo',
                if (newPhotos.contains(n)) 'new': true,
                'taken_local': '2026-01-01T00:00:0$n',
                'thumb_v': 'v1',
              },
        ],
        'next_cursor': null,
        if (totals case final counted?)
          'totals': {'photos': photos.length, 'videos': 0, ...counted},
      });
    }
    for (final (i, title) in albums.keys.indexed) {
      if (path.endsWith(_id(i).split(':').last)) {
        await holdDetail?.future;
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

  Future<PhotosNewAlbums> counts(WidgetTester tester, _Home home) async {
    final counts = PhotosNewAlbums(
      session: await albumSession(tester, accountId: _me, locks: locks),
      httpClient: home.client,
      isCurrent: () => true,
    )..start();
    addTearDown(counts.dispose);
    await settle(tester);
    return counts;
  }

  Future<void> show(
    WidgetTester tester,
    _Home home, {
    List<String>? add,
    String? link,
    PhotosNewAlbums? newAlbums,
  }) async {
    final session = await albumSession(tester, accountId: _me, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: OwnerAlbumsSection(
              addAssetIds: add,
              openAlbumId: link,
              newAlbums: newAlbums,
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
      'Hills': {'never_opened': true, 'new_count': 0},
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

    // No later than the detail was read, less the time its read took, so
    // that nothing the page did not show counts as seen.
    final through = DateTime.parse(home.seen.values.single);
    expect(through.isAfter(DateTime.parse(_readAt)), isFalse);
    expect(
      DateTime.parse(_readAt).difference(through),
      lessThan(const Duration(seconds: 30)),
    );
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

  testWidgets('every_page_of_both_lists_is_counted', (tester) async {
    final home = _Home({
      'Lake': {'new_count': 3},
      'Quiet': {},
      'Sea': {'new_count': 1},
      'Theirs hills': {'never_opened': true},
    })..paged = true;

    final found = await counts(tester, home);

    expect(found.count(shared: false), 2);
    expect(found.count(shared: true), 1);
    expect(found.value, 3);
  });

  testWidgets('the_switches_count_albums_and_a_seen_one_leaves', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final home = _Home({
      'Lake': {'new_count': 3},
      'Sea': {'new_count': 1},
      'Theirs hills': {'never_opened': true},
    });
    final found = await counts(tester, home);
    await show(tester, home, newAlbums: found);

    expect(find.bySemanticsLabel(RegExp(r'My albums\n2 new')), findsOneWidget);
    expect(
      find.bySemanticsLabel(RegExp(r'Shared with me\n1 new')),
      findsOneWidget,
    );

    // The list the server sends next still says new: it has not heard yet.
    await openAndReturn(tester, 'Lake');

    expect(find.bySemanticsLabel(RegExp(r'My albums\n1 new')), findsOneWidget);
    expect(found.value, 2);
    semantics.dispose();
  });

  testWidgets('counts_stay_when_reading_them_fails_and_update_on_resume', (
    tester,
  ) async {
    final home = _Home({
      'Lake': {'new_count': 3},
    });
    final found = await counts(tester, home);

    home.listFails = true;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester);
    expect(found.value, 1);

    home.listFails = false;
    home.albums['Lake'] = {'new_count': 0};
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester);
    expect(found.value, 0);
  });

  testWidgets('the_albums_tab_says_how_many_are_new', (tester) async {
    final semantics = tester.ensureSemantics();
    final count = ValueNotifier(0);
    addTearDown(count.dispose);
    for (final width in [390.0, 900.0]) {
      tester.view
        ..physicalSize = Size(width, 800)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosLibraryNavigation(
            library: const SizedBox(),
            albums: const SizedBox(),
            accountName: 'Bea',
            onAccount: () {},
            newAlbums: count,
          ),
        ),
      );
      await settle(tester);
      expect(find.bySemanticsLabel(RegExp(r'\d new')), findsNothing);

      count.value = 2;
      await settle(tester);
      expect(find.text('2'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('2 new')), findsOneWidget);
      count.value = 0;
    }
    semantics.dispose();
  });

  String album(int i) => '/api/photos/v1/albums/${_id(i).split(':').last}';

  /// What a screen reader hears for the photo tiles that are new.
  Finder newTiles() => find.bySemanticsLabel(RegExp(r'^Photo \d.*, new$'));

  Map<String, Object?> counted(int count, {bool never = false}) => {
    'new': count,
    'never_opened': never,
    if (!never) 'new_since': 'the-last-look',
  };

  testWidgets('new_photos_are_marked_and_counted_inside_the_album', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final home =
        _Home({
            'Lake': {'new_count': 2},
          })
          ..photos = [1, 2, 3]
          ..newPhotos = {1, 2}
          ..totals = counted(2);
    await show(tester, home);

    await tap(tester, find.text('Lake'));

    expect(find.textContaining('2 new'), findsOneWidget);
    expect(newTiles(), findsNWidgets(2));
    expect(find.text('New'), findsNWidgets(2));
    semantics.dispose();
  });

  testWidgets('an_album_opened_for_the_first_time_marks_no_single_photo', (
    tester,
  ) async {
    final home = _Home({
      'Theirs hills': {'never_opened': true},
    })..totals = counted(0, never: true);
    await show(tester, home);
    await tap(tester, find.text('Shared with me'));

    await tap(tester, find.text('Theirs hills'));

    expect(find.textContaining(RegExp(r'(^|· )New$')), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp(r', new$')), findsNothing);
  });

  testWidgets('a_reread_counts_from_the_same_look', (tester) async {
    final semantics = tester.ensureSemantics();
    final home =
        _Home({
            'Lake': {'new_count': 1},
          })
          ..photos = [1, 2]
          ..newPhotos = {2}
          ..totals = counted(1);
    await show(tester, home);
    await tap(tester, find.text('Lake'));

    await tap(tester, find.bySemanticsLabel(RegExp('^Photo 1')).first);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    await tap(tester, find.widgetWithText(TextButton, 'Remove'));
    await settle(tester);

    expect(home.since, [null, 'the-last-look']);
    expect(newTiles(), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('a_refused_look_is_forgotten_without_an_error', (tester) async {
    final home =
        _Home({
            'Lake': {'new_count': 1},
          })
          ..photos = [1, 2]
          ..totals = counted(1);
    await show(tester, home);
    await tap(tester, find.text('Lake'));
    home.refusesSince = true;

    await tap(tester, find.bySemanticsLabel(RegExp('^Photo 1')).first);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    await tap(tester, find.widgetWithText(TextButton, 'Remove'));
    await settle(tester);

    expect(home.since, [null, 'the-last-look', null]);
    expect(find.text('Invalid'), findsNothing);
    expect(find.bySemanticsLabel(RegExp('^Photo 1')), findsOneWidget);
  });

  testWidgets('one_album_read_that_the_photos_do_not_wait_for', (tester) async {
    final held = Completer<void>();
    final home = _Home({
      'Lake': {'new_count': 1},
    })..holdDetail = held;
    await show(tester, home);

    await tap(tester, find.text('Lake'));

    expect(find.byType(StubeMediaGrid), findsOneWidget);
    expect(home.seen, isEmpty);
    held.complete();
    await settle(tester);
    expect(home.seen, hasLength(1));
    expect(home.requests.where((r) => r == 'GET ${album(0)}'), hasLength(1));
  });

  testWidgets('a_late_album_read_does_not_move_the_seen_time', (tester) async {
    final held = Completer<void>();
    final home = _Home({'Lake': {}})..holdDetail = held;
    await show(tester, home);
    await tap(tester, find.text('Lake'));

    // The server answers the album after the photos, so its time is later.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 200)),
    );
    home.readAt = DateTime.now().toUtc().toIso8601String();
    held.complete();
    await settle(tester);

    final through = DateTime.parse(home.seen.values.single);
    expect(through.isAfter(home.photosAsked!), isFalse);
  });

  testWidgets('a_linked_album_opened_again_is_read_again', (tester) async {
    final home = _Home({'Lake': {}});
    await show(tester, home, link: _id(0));
    await tap(tester, find.byTooltip('Back to Albums'));

    const later = '2026-03-05T05:06:07.000Z';
    home.readAt = later;
    await tap(tester, find.text('Lake'));

    expect(home.requests.where((r) => r == 'GET ${album(0)}'), hasLength(2));
    final through = DateTime.parse(home.seen.values.single);
    expect(
      DateTime.parse(later).difference(through).abs(),
      lessThan(const Duration(seconds: 30)),
    );
  });

  testWidgets('a_link_reads_the_album_once', (tester) async {
    final home = _Home({'Lake': {}});
    await show(tester, home, link: _id(0));

    expect(home.seen.values, [_readAt]);
    expect(home.requests.where((r) => r == 'GET ${album(0)}'), hasLength(1));
  });
}

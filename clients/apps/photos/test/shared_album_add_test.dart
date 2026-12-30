import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/send_copy_fixture.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _cam = 'stube:core:account:00000000-0000-7000-8000-00000000000c';
const _gone = 'stube:core:account:00000000-0000-7000-8000-00000000000d';
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEX/AAAZ4gk3AAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==';

String _id(int n) => 'stube:photos:asset:00000000-0000-7000-8000-00000000000$n';

/// The ids an add or a removal sends.
List<String> _assets(http.Request request) =>
    ((jsonDecode(request.body) as Map<String, dynamic>)['assets'] as List)
        .cast<String>();

/// A server that lets others add, as the app's connected repository would report it.
class _Adding implements AlbumContributions {
  AlbumAudience? names = (everyone: false, accounts: [_alex, _cam]);
  final adders = <String, String>{};

  @override
  Future<AlbumAudience?> audience(Future<PhotosAlbum> Function() read) async =>
      names;

  @override
  Map<String, String> addedBy(PhotosAlbumAssetPage page) => {
    for (final item in page.items) item.id: ?adders[item.id],
  };
}

/// The server as Bea sees it: Alex shared an album with her.
class _Home {
  final requests = <http.Request>[];

  /// Bea's role in Alex's album.
  String role = 'contributor';

  /// The photos in the album.
  final assets = [_id(1), _id(2)];

  /// The ids that are videos.
  final videos = <String>{};

  /// The reason an add skips a photo, by id.
  final skips = <String, String>{};

  /// Fails that many adds before answering one.
  int failingAdds = 0;

  bool membersFail = false;

  /// Whether the album has a page after the first one.
  bool morePages = false;

  /// The `audience` the album read names, which a server that lets others add sends.
  Map<String, Object>? audience;

  /// The account the server names as having added each photo, by id.
  final addedBy = <String, String>{};

  /// Who the album is shared with.
  List<String> subjects = [_bea];

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    final path = request.url.path;
    final filter = request.url.queryParameters['filter'];
    if (path == '/api/v1/household/members') {
      if (membersFail) return _problem('Not now', 503);
      return _page([
        for (final (id, name) in [
          (_alex, 'Alex'),
          (_bea, 'Bea'),
          (_cam, 'Cam'),
        ])
          {
            'id': id,
            'username': name.toLowerCase(),
            'display_name': name,
            'email': null,
            'role': 'member',
          },
      ]);
    }
    if (path == '/api/v1/shares') {
      return _page([
        for (final subject in subjects)
          {
            'id': 'stube:core:share:${subject.split(':').last}',
            'object': {
              'id': _album,
              'type': 'photos/album',
              'title': 'Hillside',
              'icon': 'album',
              'updated_at': '2026-01-01T00:00:00Z',
              'deep_link': '/photos/albums/x',
            },
            'subject': subject,
            'role': role,
            'created_at': '2026-01-01T00:00:00Z',
          },
      ]);
    }
    if (path == '/api/photos/v1/albums') {
      return _page([
        if (filter == 'shared') summary,
        if (filter == 'owned')
          {
            ...summary,
            'id': 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
            'title': 'Mine',
            'role': 'owner',
            'owner': _bea,
            'shared': false,
          },
      ]);
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      return _json({
        'buckets': [
          {'count': 2, 'etag': 'july', 'key': '2026-07'},
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      return _json({
        'items': [_item(_id(7)), _item(_id(8))],
      });
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(base64Decode(_png), 200);
    }
    if (path.endsWith('/original')) {
      return http.Response.bytes(
        base64Decode(_png),
        200,
        headers: {'content-disposition': 'attachment; filename="a.png"'},
      );
    }
    if (path.endsWith('/assets/remove')) {
      final ids = _assets(request);
      assets.removeWhere(ids.contains);
      return _json({'removed': ids, 'skipped': <Object>[]});
    }
    if (path.endsWith('/assets') && request.method == 'POST') {
      if (failingAdds > 0) {
        failingAdds--;
        return _problem('Album is full', 409, type: 'album-limit');
      }
      final ids = _assets(request);
      return _json({
        'added': [
          for (final id in ids)
            if (!skips.containsKey(id)) id,
        ],
        'skipped': [
          for (final id in ids)
            if (skips[id] case final reason?) {'id': id, 'reason': reason},
        ],
      });
    }
    if (path.endsWith('/assets')) {
      final first = !request.url.queryParameters.containsKey('cursor');
      return _json({
        'items': [
          if (first)
            for (final id in assets) _item(id),
        ],
        'next_cursor': first && morePages ? 'more' : null,
      });
    }
    return _json({
      ...summary,
      'revision': 1,
      'sort': 'taken_desc',
      'created_at': '2026-01-01T00:00:00Z',
      'audience': ?audience,
    });
  });

  Map<String, Object> get summary => {
    'count': 2,
    'description': '',
    'id': _album,
    'owner': _alex,
    'role': role,
    'shared': true,
    'title': 'Hillside',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  /// The ids of each add or removal that was sent.
  List<List<String>> sent(String suffix) => [
    for (final request in requests)
      if (request.method == 'POST' && request.url.path.endsWith(suffix))
        _assets(request),
  ];

  Map<String, Object> _item(String id) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': id,
    'kind': videos.contains(id) ? 'video' : 'photo',
    'taken_local': '2026-07-0${id[id.length - 1]}T12:00:00',
    'thumb_v': 'v1',
    'added_by': ?addedBy[id],
  };

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _page(List<Object> items) =>
      _json({'items': items, 'next_cursor': null});

  static http.Response _problem(
    String title,
    int status, {
    String type = 'unavailable',
  }) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:$type',
      'title': title,
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;
  late _Home home;
  late _Adding adding;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('shared-album-add');
    home = _Home();
    adding = _Adding();
  });

  tearDown(() async {
    home.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> show(
    WidgetTester tester, {
    List<String>? add,
    AlbumContributions? contributions,
    VoidCallback? onHostBack,
    PhotosSendCopyService? copies,
  }) async {
    final session = await albumSession(tester, accountId: _bea, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PopScope<void>(
            // The page around the picker takes Back to close it.
            canPop: onHostBack == null,
            onPopInvokedWithResult: (didPop, _) {
              if (!didPop) onHostBack!();
            },
            child: SingleChildScrollView(
              child: OwnerAlbumsSection(
                addAssetIds: add,
                copies: copies,
                contributions: contributions ?? adding,
                session: session,
                httpClient: home.client,
                isSessionActive: (_) => true,
                onAuthenticationFailure: (_) async {},
                retryDeadline: (_) => null,
                onRetryAfter: (_, _) {},
              ),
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
    await tester.pump();
    await settle(tester);
    // A pushed page slides in and out.
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
  }

  Future<void> openShared(
    WidgetTester tester, {
    AlbumContributions? contributions,
    PhotosSendCopyService? copies,
  }) async {
    await show(tester, contributions: contributions, copies: copies);
    await tap(tester, find.text('Shared with me'));
    await tap(tester, find.text('Hillside'));
  }

  Finder tile(String id) =>
      find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == id);

  Future<void> pick(WidgetTester tester) async {
    await tap(tester, find.byTooltip('Add photos'));
    await tap(tester, tile(_id(7)));
    await tap(tester, tile(_id(8)));
    await tap(tester, find.text('Next'));
  }

  const location =
      'People who see the album can download the originals, which include where '
      'each photo was taken.';

  testWidgets('contributor_adds_photos', (tester) async {
    await openShared(tester);
    await pick(tester);
    // The client sends a refused add once more by itself.
    home.failingAdds = 2;
    await tap(tester, find.text('Add 2 photos'));
    expect(find.text('Album is full'), findsOneWidget);

    home.skips[_id(8)] = 'forbidden';
    await tap(tester, find.text('Add 2 photos'));
    expect(home.sent('/assets'), [
      for (var attempt = 0; attempt < 3; attempt++) [_id(7), _id(8)],
    ]);
    expect(
      find.text('Added 1 of 2 photos to Hillside. 1 unavailable.'),
      findsOneWidget,
    );
    expect(find.byTooltip('Add photos'), findsOneWidget);
  });

  testWidgets('one_photo_answers_as_it_does_elsewhere', (tester) async {
    await openShared(tester);
    for (final (reason, words) in [
      ('already-present', 'Already in Hillside'),
      ('not-found', 'Could not add this photo.'),
    ]) {
      home.skips[_id(7)] = reason;
      await tap(tester, find.byTooltip('Add photos'));
      await tap(tester, tile(_id(7)));
      await tap(tester, find.text('Next'));
      await tap(tester, find.text('Add 1 photo'));
      expect(find.text(words), findsOneWidget);
    }
  });

  testWidgets('the_add_screen_names_who_sees_them', (tester) async {
    await openShared(tester);
    await pick(tester);
    expect(find.text('Add 2 photos to “Hillside”?'), findsOneWidget);
    expect(find.text('Alex and Cam can see this album.'), findsOneWidget);
    expect(
      find.text('Alex can share it with more people later.'),
      findsOneWidget,
    );
    expect(find.text(location), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(home.sent('/assets'), isEmpty);

    adding.names = (everyone: true, accounts: [_alex]);
    await pick(tester);
    expect(
      find.text('Everyone in the household can see this album.'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));

    adding.names = (everyone: false, accounts: [_alex, _cam, _gone]);
    await pick(tester);
    expect(
      find.text('Alex, Cam and Someone who left can see this album.'),
      findsOneWidget,
    );
    expect(home.sent('/assets'), isEmpty);
  });

  testWidgets('nothing_is_added_while_the_audience_cannot_be_named', (
    tester,
  ) async {
    await openShared(tester);
    home.membersFail = true;
    await pick(tester);
    expect(find.text('Could not read who can see this album.'), findsOneWidget);
    expect(find.text('Add 2 photos'), findsNothing);
    home.membersFail = false;
    await tap(tester, find.text('Try again'));
    expect(find.text('Alex and Cam can see this album.'), findsOneWidget);

    await tap(tester, find.text('Cancel'));
    await tap(tester, find.byTooltip('Add photos'));
    adding.names = null;
    await tap(tester, tile(_id(7)));
    await tap(tester, find.text('Next'));
    expect(find.text('You can’t add to this album.'), findsOneWidget);
    expect(find.text('Add 1 photo'), findsNothing);
  });

  testWidgets('the_add_screen_fits_a_small_phone_with_large_text', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await openShared(tester);
    await pick(tester);
    expect(tester.takeException(), isNull);
    final add = find.widgetWithText(FilledButton, 'Add 2 photos');
    await tester.ensureVisible(add);
    await tester.pump();
    expect(tester.getSize(add).height, greaterThanOrEqualTo(48));
    await tap(tester, add);
    expect(home.sent('/assets'), hasLength(1));
  });

  testWidgets('the_owner_is_told_who_sees_them_too', (tester) async {
    await show(tester);
    await tap(tester, find.text('Mine'));
    await pick(tester);
    expect(find.text('Alex and Cam can see this album.'), findsOneWidget);
    expect(find.text(location), findsOneWidget);
    expect(find.textContaining('with more people later'), findsNothing);
    expect(home.sent('/assets'), isEmpty);
    await tap(tester, find.text('Add 2 photos'));
    expect(home.sent('/assets'), hasLength(1));
  });

  testWidgets('a_viewer_is_offered_no_add', (tester) async {
    home.role = 'viewer';
    adding.names = null;
    await openShared(tester);
    expect(find.byTooltip('Add photos'), findsNothing);
  });

  testWidgets('picker_lists_albums_one_may_add_to', (tester) async {
    await show(tester, add: [_id(7)]);
    expect(find.text('Mine'), findsOneWidget);
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Shared by Alex'), findsOneWidget);

    await tap(tester, find.bySemanticsLabel('Add to Hillside'));
    expect(find.text('Alex and Cam can see this album.'), findsOneWidget);
    expect(find.text(location), findsOneWidget);
    expect(home.sent('/assets'), isEmpty);
    await tap(tester, find.text('Cancel'));
    expect(home.sent('/assets'), isEmpty);

    await tap(tester, find.bySemanticsLabel('Add to Hillside'));
    await tap(tester, find.text('Add 1 photo'));
    expect(home.sent('/assets'), [
      [_id(7)],
    ]);
    expect(find.text('Added to Hillside'), findsOneWidget);
  });

  testWidgets('back_from_the_question_returns_to_the_albums', (tester) async {
    var hostBacks = 0;
    await show(tester, add: [_id(7)], onHostBack: () => hostBacks++);
    await tap(tester, find.bySemanticsLabel('Add to Hillside'));
    expect(find.text('Add 1 photo'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Add 1 photo'), findsNothing);
    expect(find.bySemanticsLabel('Add to Hillside'), findsOneWidget);
    expect(hostBacks, 0);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(hostBacks, 1);
  });

  testWidgets('the_question_leaves_with_the_picker', (tester) async {
    await show(tester, add: [_id(7)]);
    await tap(tester, find.bySemanticsLabel('Add to Hillside'));
    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    await tester.pumpAndSettle();
    expect(find.textContaining('Hillside'), findsNothing);
  });

  testWidgets('the_owner_can_add_to_an_album_nobody_else_sees', (tester) async {
    adding.names = (everyone: false, accounts: const []);
    await show(tester);
    await tap(tester, find.text('Mine'));
    await pick(tester);
    expect(find.text('Nobody else can see this album now.'), findsOneWidget);
    expect(find.text(location), findsNothing);
    expect(find.textContaining('with more people later'), findsNothing);
    await tap(tester, find.text('Add 2 photos'));
    expect(home.sent('/assets'), hasLength(1));
  });

  testWidgets('picker_leaves_out_albums_one_may_only_view', (tester) async {
    home.role = 'viewer';
    await show(tester, add: [_id(7)]);
    expect(find.text('Mine'), findsOneWidget);
    expect(find.text('Hillside'), findsNothing);
  });

  testWidgets('reads_who_sees_and_who_added_from_the_server', (tester) async {
    home.audience = {
      'everyone': false,
      'accounts': [_alex, _cam],
    };
    home.addedBy[_id(1)] = _alex;
    await openShared(tester, contributions: const CoreAlbumContributions());
    expect(
      tester.widget<StubeMediaTile>(tile(_id(1))).item.caption,
      contains('Added by Alex'),
    );
    await pick(tester);
    expect(find.text('Alex and Cam can see this album.'), findsOneWidget);
  });

  testWidgets('unchanged_without_audience', (tester) async {
    // An older server knows no role that lets Bea add.
    home.role = 'viewer';
    await show(
      tester,
      add: [_id(7)],
      contributions: const CoreAlbumContributions(),
    );
    expect(find.text('Hillside'), findsNothing);

    await tester.pumpWidget(const SizedBox());
    await openShared(tester, contributions: const CoreAlbumContributions());
    expect(find.byTooltip('Add photos'), findsNothing);
  });

  Future<void> back(WidgetTester tester) =>
      tap(tester, find.byTooltip('Back to album contents'));

  testWidgets('names_who_added_a_photo', (tester) async {
    home.assets.add(_id(3));
    adding.adders.addAll({_id(1): _alex, _id(2): _bea, _id(3): _gone});
    await openShared(tester);
    expect(
      tester.widget<StubeMediaTile>(tile(_id(1))).item.caption,
      contains('Added by Alex'),
    );
    for (final (id, words) in [
      (_id(1), 'Added by Alex'),
      (_id(2), 'Added by you'),
      (_id(3), 'Added by Someone who left'),
    ]) {
      await tap(tester, tile(id));
      expect(find.text(words), findsOneWidget);
      await back(tester);
    }
  });

  testWidgets('nobody_is_said_to_have_left_without_a_member_list', (
    tester,
  ) async {
    home.membersFail = true;
    adding.adders[_id(1)] = _alex;
    await openShared(tester);
    await tap(tester, tile(_id(1)));
    expect(find.textContaining('Added by'), findsNothing);
  });

  testWidgets('who_added_it_stays_clear_of_saving', (tester) async {
    adding.adders[_id(1)] = _alex;
    await openShared(
      tester,
      copies: PhotosSendCopyService(
        sharer: FakeSharer(),
        saver: FakeSaver(),
        tempRoot: () async => locks,
        sweepsShareCache: false,
      ),
    );
    await tap(tester, tile(_id(1)));
    final line = find.text('Added by Alex');
    final panel = find.byKey(const ValueKey('photos-send-copy-panel'));

    await tap(tester, find.byTooltip('Save to phone'));
    expect(
      tester.getRect(line).bottom,
      lessThanOrEqualTo(tester.getRect(panel).top),
    );
    final agree = find.byKey(const ValueKey('photos-send-copy-confirm'));
    await tester.ensureVisible(agree);
    await tester.tap(agree);
    await settleOrFail(
      tester,
      done: () => find
          .text(const EnglishSendCopyWords().saved(SavedMotion.none))
          .evaluate()
          .isNotEmpty,
      what: 'the photo to be saved',
    );
    expect(
      tester.getRect(line).bottom,
      lessThanOrEqualTo(tester.getRect(panel).top),
    );
  });

  testWidgets('the_owners_own_photos_carry_no_line', (tester) async {
    home.role = 'owner';
    adding.adders.addAll({_id(1): _bea, _id(2): _alex});
    await show(tester);
    await tap(tester, find.text('Mine'));
    await tap(tester, tile(_id(1)));
    expect(find.textContaining('Added by'), findsNothing);
    await back(tester);
    await tap(tester, tile(_id(2)));
    expect(find.text('Added by Alex'), findsOneWidget);
  });

  testWidgets('videos_are_added_as_items', (tester) async {
    home.videos.add(_id(8));
    await openShared(tester);
    await pick(tester);
    expect(find.text('Add 2 items to “Hillside”?'), findsOneWidget);
    expect(find.textContaining('where each was taken'), findsOneWidget);
    await tap(tester, find.text('Add 2 items'));
    expect(home.sent('/assets'), [
      [_id(7), _id(8)],
    ]);
    expect(find.text('Added 2 items to Hillside'), findsOneWidget);

    await tap(tester, find.byTooltip('Add photos'));
    await tap(tester, tile(_id(8)));
    await tap(tester, find.text('Next'));
    expect(find.text('Add 1 video to “Hillside”?'), findsOneWidget);
    expect(find.text('Add 1 video'), findsOneWidget);
  });

  testWidgets('a_video_says_who_added_it_and_only_its_adder_removes_it', (
    tester,
  ) async {
    home.videos.addAll([_id(1), _id(2)]);
    adding.adders.addAll({_id(1): _alex, _id(2): _bea});
    await openShared(tester);
    await tap(tester, tile(_id(1)));
    expect(find.text('Added by Alex'), findsOneWidget);
    expect(find.byTooltip('More actions'), findsNothing);
    await tap(tester, find.byType(BackButton));

    await tap(tester, tile(_id(2)));
    expect(find.text('Added by you'), findsOneWidget);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    expect(
      find.text(
        'Remove this video from “Hillside”? The video stays in your library.',
      ),
      findsOneWidget,
    );
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.textContaining('Remove this video'), findsNothing);
    expect(home.sent('/assets/remove'), isEmpty);

    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    await tap(tester, find.text('Remove'));
    expect(home.sent('/assets/remove'), [
      [_id(2)],
    ]);
    expect(find.byType(PhotosVideoPage), findsNothing);
    expect(find.text('Removed from Hillside'), findsOneWidget);
  });

  testWidgets('removes_only_own_photos', (tester) async {
    // Bea may no longer add, and still takes her own photo back.
    home.role = 'viewer';
    adding
      ..names = null
      ..adders.addAll({_id(1): _alex, _id(2): _bea});
    await openShared(tester);
    await tap(tester, tile(_id(1)));
    expect(find.byTooltip('More actions'), findsNothing);
    expect(find.byTooltip('Photo info'), findsNothing);
    await back(tester);

    await tap(tester, tile(_id(2)));
    expect(find.byTooltip('Photo info'), findsOneWidget);
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Remove from album'));
    expect(
      find.text(
        'Remove this photo from “Hillside”? The photo stays in your library.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Remove'));
    expect(home.sent('/assets/remove'), [
      [_id(2)],
    ]);
    expect(tile(_id(2)), findsNothing);
    expect(find.text('Removed from Hillside'), findsOneWidget);
  });

  testWidgets('the_owner_removes_any_photo_and_only_looks_at_it', (
    tester,
  ) async {
    adding.adders[_id(1)] = _alex;
    await show(tester);
    await tap(tester, find.text('Mine'));
    await tap(tester, tile(_id(1)));
    expect(find.text('Added by Alex'), findsOneWidget);
    expect(find.byTooltip('Photo info'), findsNothing);
    await tap(tester, find.byTooltip('More actions'));
    expect(find.text('Add to album'), findsNothing);
    await tap(tester, find.text('Remove from album'));
    expect(
      find.text(
        'Remove this photo, added by Alex, from “Mine”? It stays in their '
        'library.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.text('Remove'));
    expect(home.sent('/assets/remove'), [
      [_id(1)],
    ]);
  });

  Future<void> leave(WidgetTester tester) async {
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Leave album'));
  }

  const gone = 'Leave “Hillside”? You will no longer see it.';

  for (final (name, own, more, words) in [
    (
      'one',
      1,
      false,
      '$gone Others will no longer see the photo you added, until the album is shared with you again.',
    ),
    (
      'several',
      2,
      false,
      '$gone Others will no longer see the 2 photos you added, until the album is shared with you again.',
    ),
    ('none', 0, false, gone),
    (
      'more_pages',
      1,
      true,
      '$gone Others will no longer see at least 1 photo you added, until the '
          'album is shared with you again.',
    ),
    (
      'none_loaded',
      0,
      true,
      '$gone Others will no longer see any photos you added, until the album is shared with you again.',
    ),
  ]) {
    testWidgets('leaving_says_what_others_lose_$name', (tester) async {
      home.morePages = more;
      adding.adders.addAll({
        _id(1): own > 0 ? _bea : _alex,
        _id(2): own > 1 ? _bea : _alex,
      });
      await openShared(tester);
      await leave(tester);
      expect(find.text(words), findsOneWidget);
    });
  }

  testWidgets('leaving_claims_nothing_where_nobody_is_recorded', (
    tester,
  ) async {
    home.morePages = true;
    await openShared(tester);
    await leave(tester);
    expect(find.text(gone), findsOneWidget);
  });

  testWidgets('leaving_an_album_for_everyone_counts_what_others_lose', (
    tester,
  ) async {
    home.subjects = [
      _bea,
      'stube:core:household:00000000-0000-7000-8000-0000000000ff',
    ];
    adding.adders[_id(1)] = _bea;
    await openShared(tester);
    await leave(tester);
    expect(
      find.text(
        '$gone Others will no longer see the photo you added, until the '
        'album is shared with you again.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('photos_and_leaving_are_unchanged_without_audience', (
    tester,
  ) async {
    await openShared(tester, contributions: const CoreAlbumContributions());
    await tap(tester, tile(_id(1)));
    expect(find.textContaining('Added by'), findsNothing);
    expect(find.byTooltip('More actions'), findsNothing);
    await back(tester);
    await leave(tester);
    expect(find.text(gone), findsOneWidget);
  });

  testWidgets('leaving_counts_a_video_as_an_item', (tester) async {
    home.videos.add(_id(2));
    adding.adders.addAll({_id(1): _bea, _id(2): _bea});
    await openShared(tester);
    await leave(tester);
    expect(
      find.text(
        '$gone Others will no longer see the 2 items you added, until the '
        'album is shared with you again.',
      ),
      findsOneWidget,
    );
  });
}

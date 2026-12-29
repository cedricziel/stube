import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

/// The real Library screen over a synthetic server. A refresh takes the grid
/// out of the tree behind the "Loading your library" page, so the place the
/// person was reading has to survive it.
void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-place');
  });

  tearDown(() => locks.delete(recursive: true));

  testWidgets(
    'photos_library_refresh_keeps_the_photo_in_view_when_a_share_adds_a_row',
    (tester) async {
      final server = _Server();
      final session = await librarySession(tester, locks);
      await _open(tester, server, session);
      final before = await _scrollIntoOlderDay(tester);

      server.addRowInNewerDay();
      await _refresh(tester, server, session);

      expect(_top(tester, before.id), closeTo(before.top, 1));
    },
  );

  testWidgets(
    'photos_library_refresh_keeps_the_photo_in_view_when_only_a_thin_strip_of_the_row_above_shows',
    (tester) async {
      final server = _Server();
      final session = await librarySession(tester, locks);
      await _open(tester, server, session);
      final before = await _scrollToThinStrip(tester);

      server.addRowInNewerDay();
      await _refresh(tester, server, session);

      expect(_top(tester, before.id), closeTo(before.top, 1));
    },
  );

  testWidgets(
    'photos_library_refresh_keeps_the_photo_in_view_when_only_a_thin_strip_of_a_row_in_the_same_day_shows',
    (tester) async {
      final server = _Server();
      final session = await librarySession(tester, locks);
      await _open(tester, server, session);
      final first = await _scrollIntoOlderDay(tester);
      final position = tester.state<ScrollableState>(_scrollable).position;
      position.jumpTo(position.pixels + first.top - 40);
      await tester.pump();
      await tester.pump();
      final before = _topOf(tester, first.id);

      server.addRowInNewerDay();
      await _refresh(tester, server, session);

      expect(_top(tester, first.id), closeTo(before, 1));
    },
  );

  testWidgets('photos_library_refresh_at_the_top_stays_at_the_top', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);

    server.addRowInNewerDay();
    await _refresh(tester, server, session);

    expect(tester.state<ScrollableState>(_scrollable).position.pixels, 0);
  });

  testWidgets('photos_library_refresh_during_a_refresh_keeps_the_first_place', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final before = await _scrollIntoOlderDay(tester);

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, refreshRequest: 91));
    await tester.pumpWidget(_library(server, session, refreshRequest: 92));
    await _settle(tester);

    expect(_top(tester, before.id), closeTo(before.top, 1));
  });

  testWidgets('photos_library_account_change_does_not_restore_the_place', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final before = await _scrollIntoOlderDay(tester);

    server.addRowInNewerDay();
    final other = await librarySession(tester, locks, account: 'other-account');
    await tester.pumpWidget(_library(server, other));
    await _settle(tester);

    expect(_topIfBuilt(tester, before.id), isNot(closeTo(before.top, 1)));
  });

  testWidgets('photos_library_refresh_that_fails_does_not_restore_later', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    await _scrollIntoOlderDay(tester);

    server.failIndex = true;
    server.addRowInNewerDay();
    await _refresh(tester, server, session);
    expect(find.byType(StubeMediaTile), findsNothing);

    server.failIndex = false;
    await _refresh(tester, server, session);

    expect(tester.state<ScrollableState>(_scrollable).position.pixels, 0);
  });

  testWidgets('photos_library_new_photos_show_without_moving_the_place', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final before = await _scrollIntoOlderDay(tester);
    final reads = server.indexReads;

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);

    expect(server.indexReads, reads + 1);
    expect(_top(tester, before.id), closeTo(before.top, 1));
  });

  testWidgets('photos_library_new_photos_change_nothing_until_answered', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final before = await _scrollIntoOlderDay(tester);
    await _settle(tester);
    final shown = _picture(tester);
    expect(shown.values, everyElement(isNotNull));
    final offset = _offset(tester);

    server.addRowInNewerDay();
    final answer = server.holdMonth();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    for (var frame = 0; frame < 20; frame++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
      expect(_offset(tester), offset);
      expect(_picture(tester), shown);
      expect(find.text('Loading your library'), findsNothing);
    }

    answer.complete();
    await _settle(tester);

    expect(_offset(tester), greaterThan(offset));
    expect(_top(tester, before.id), closeTo(before.top, 1));
    // A tile that stayed kept its picture, so nothing was fetched again.
    for (final MapEntry(key: id, value: image) in _picture(tester).entries) {
      if (shown.containsKey(id)) expect(image, same(shown[id]));
    }
  });

  testWidgets('photos_library_new_photos_show_at_the_top', (tester) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);

    expect(_offset(tester), 0);
    expect(_tile(_id(1008)), findsOneWidget);
  });

  testWidgets('photos_library_new_photos_that_fail_keep_what_is_shown', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    await _settle(tester);
    final shown = _picture(tester);

    server.failIndex = true;
    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);
    expect(_picture(tester), shown);

    server.failIndex = false;
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 2));
    await _settle(tester);
    expect(_tile(_id(1008)), findsOneWidget);
  });

  testWidgets('photos_library_new_photos_after_access_is_lost_clear_the_list', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);

    server.forbidIndex = true;
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);

    expect(find.byType(StubeMediaTile), findsNothing);
  });

  testWidgets('photos_library_new_photos_read_only_changed_months', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final months = server.monthReads;

    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);

    expect(server.monthReads, months);
  });

  testWidgets('photos_library_new_photos_wait_for_the_finger_to_lift', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    final finger = await tester.startGesture(
      tester.getCenter(find.byType(StubeMediaTile).first),
    );

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);
    expect(_tile(_id(1008)), findsNothing);

    await finger.cancel();
    await tester.pump(const Duration(milliseconds: 300));
    await _settle(tester);
    expect(_tile(_id(1008)), findsOneWidget);
  });

  testWidgets('photos_library_new_photos_wait_for_an_open_preview', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    await tester.tap(find.byType(StubeMediaTile).first);
    await _settle(tester);
    final reads = server.indexReads;

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);
    expect(server.indexReads, reads);

    tester.state<NavigatorState>(find.byType(Navigator).first).pop();
    await _settle(tester);
    expect(server.indexReads, reads + 1);
  });

  testWidgets('photos_library_new_photos_wait_for_the_selection_to_end', (
    tester,
  ) async {
    final server = _Server();
    final session = await librarySession(tester, locks);
    await _open(tester, server, session);
    await tester.tap(find.text('Select'));
    await _settle(tester);
    expect(find.byTooltip('Cancel'), findsOneWidget);
    final reads = server.indexReads;

    server.addRowInNewerDay();
    await tester.pumpWidget(_library(server, session, newPhotosRequest: 1));
    await _settle(tester);
    expect(server.indexReads, reads);
    expect(find.byTooltip('Cancel'), findsOneWidget);

    await tester.tap(find.byTooltip('Cancel'));
    await _settle(tester);
    expect(server.indexReads, reads + 1);
  });
}

final _scrollable = verticalScrollable.first;

class _Server {
  /// Newest day first, as the server sends them.
  var newer = 6;
  final older = 40;
  var failIndex = false;
  var forbidIndex = false;
  final requests = <String>[];

  int get indexReads => requests.where((path) => path == _index).length;

  void addRowInNewerDay() => newer += 3;

  Completer<void>? _held;

  /// Keeps every month read from now on unanswered until completed.
  Completer<void> holdMonth() => _held = Completer<void>();

  int get monthReads =>
      requests.where((path) => path.startsWith('$_index/')).length;

  Future<http.StreamedResponse> serve(http.BaseRequest request) async {
    final path = request.url.path;
    requests.add(path);
    if (path.contains('/thumbnail/')) return _png();
    if (path == _index) {
      if (failIndex) return _problem(500);
      if (forbidIndex) return _problem(403, 'forbidden');
      return _json({
        'buckets': [
          {'count': newer + older, 'etag': '$newer', 'key': '2026-07'},
        ],
      });
    }
    await _held?.future;
    final month = _json({
      'items': [
        for (var i = 0; i < newer; i++) _wire(1000 + i, '2026-07-20'),
        for (var i = 0; i < older; i++) _wire(i, '2026-07-03'),
      ],
    });
    month.headers['etag'] = '"$newer"';
    return month;
  }
}

Future<void> _open(
  WidgetTester tester,
  _Server server,
  AccountSession session,
) async {
  tester.view.physicalSize = const Size(390, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(_library(server, session));
  await _settle(tester);
  expect(find.byType(StubeMediaTile), findsWidgets);
}

double _offset(WidgetTester tester) =>
    tester.state<ScrollableState>(_scrollable).position.pixels;

/// Each built tile's picture.
Map<String, ImageProvider?> _picture(WidgetTester tester) => {
  for (final tile in tester.widgetList<StubeMediaTile>(
    find.byType(StubeMediaTile),
  ))
    tile.item.id: tile.item.thumb,
};

var _refreshes = 0;

Future<void> _refresh(
  WidgetTester tester,
  _Server server,
  AccountSession session,
) async {
  await tester.pumpWidget(
    _library(server, session, refreshRequest: ++_refreshes),
  );
  await _settle(tester);
}

/// Scrolls until the top of the screen is in the older day and returns the
/// first tile fully in view with where it sits on screen.
Future<({String id, double top})> _scrollIntoOlderDay(
  WidgetTester tester,
) async {
  tester.state<ScrollableState>(_scrollable).position.jumpTo(900);
  await tester.pump();
  await tester.pump();
  final tiles =
      tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .where((tile) => _topOf(tester, tile.item.id) >= 0)
          .toList()
        ..sort(
          (a, b) =>
              _topOf(tester, a.item.id).compareTo(_topOf(tester, b.item.id)),
        );
  final first = tiles.first.item.id;
  return (id: first, top: _topOf(tester, first));
}

/// Scrolls until only [strip] pixels of the newer day's last row still show at the top of the
/// screen, and returns the first tile below it that is fully in view, with where it sits.
Future<({String id, double top})> _scrollToThinStrip(
  WidgetTester tester, {
  double strip = 40,
}) async {
  final newer = {for (var i = 0; i < 6; i++) _id(1000 + i)};
  final lastRowBottom = tester
      .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
      .where((tile) => newer.contains(tile.item.id))
      .map((tile) => tester.getBottomLeft(_tile(tile.item.id)).dy)
      .reduce(math.max);
  final position = tester.state<ScrollableState>(_scrollable).position;
  position.jumpTo(position.pixels + lastRowBottom - strip);
  await tester.pump();
  await tester.pump();
  final below =
      tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .where((tile) => !newer.contains(tile.item.id))
          .where((tile) => _topOf(tester, tile.item.id) >= strip)
          .toList()
        ..sort(
          (a, b) =>
              _topOf(tester, a.item.id).compareTo(_topOf(tester, b.item.id)),
        );
  final first = below.first.item.id;
  return (id: first, top: _topOf(tester, first));
}

Finder _tile(String id) => find.byWidgetPredicate(
  (widget) => widget is StubeMediaTile && widget.item.id == id,
);

double _topOf(WidgetTester tester, String id) => tester
    .getTopLeft(
      find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == id,
      ),
    )
    .dy;

double _top(WidgetTester tester, String id) => _topOf(tester, id);

/// Where the tile sits, or null when the grid has not built it.
double? _topIfBuilt(WidgetTester tester, String id) =>
    find
        .byWidgetPredicate(
          (widget) => widget is StubeMediaTile && widget.item.id == id,
        )
        .evaluate()
        .isEmpty
    ? null
    : _topOf(tester, id);

Widget _library(
  _Server server,
  AccountSession session, {
  int refreshRequest = 0,
  int newPhotosRequest = 0,
}) {
  final client = MockClient.streaming((request, _) => server.serve(request));
  PhotosLibraryClient connect(AccountSession active) => PhotosLibraryClient(
    session: active,
    httpClient: client,
    isCurrent: () => true,
    refreshGeneration: () => 1,
  );
  return MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosLibraryScreen(
        session: session,
        refreshRequest: refreshRequest,
        newPhotosRequest: newPhotosRequest,
        createPreviewClient: ({required session, required isCurrent}) =>
            OwnerAlbumContentsClient(
              session: session,
              httpClient: client,
              isCurrent: isCurrent,
              onAuthenticationFailure: (_) async {},
            ),
        isSessionActive: (_) => true,
        createLoader: (active) {
          final library = connect(active);
          return PhotosLibraryMonthLoader(
            readBuckets: library.listTimelineBuckets,
            readMonth: (key) => library.getTimelineBucket(key: key),
            isSessionCurrent: () => true,
            refreshGeneration: () => 1,
          );
        },
        createThumbnailLoader: (active, _) {
          final library = connect(active);
          return PhotosLibraryThumbnailLoader(
            accountKey: active.record.accountId,
            fetch:
                ({
                  required assetId,
                  required thumbV,
                  required transfer,
                  required canSendRequest,
                }) => library.getAssetThumbnail(
                  assetId: assetId,
                  thumbV: thumbV,
                  transfer: transfer,
                  canSendRequest: canSendRequest,
                ),
          );
        },
      ),
    ),
  );
}

Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pump(const Duration(milliseconds: 50));
  }
}

const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
const _index = '/api/photos/v1/timeline/buckets';

http.StreamedResponse _bytes(List<int> body, int status, String type) =>
    http.StreamedResponse(
      Stream.value(body),
      status,
      headers: {'content-type': type},
    );

http.StreamedResponse _json(Object body) =>
    _bytes(utf8.encode(jsonEncode(body)), 200, 'application/json');

http.StreamedResponse _png() => _bytes(base64Decode(_pixel), 200, 'image/png');

http.StreamedResponse _problem(int status, [String type = 'internal']) =>
    _bytes(
      utf8.encode(
        jsonEncode({
          'type': 'urn:stube:problem:$type',
          'title': 'Synthetic failure',
          'status': status,
        }),
      ),
      status,
      'application/problem+json',
    );

Map<String, Object?> _wire(int index, String day) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(index),
  'kind': 'photo',
  'taken_local': '${day}T12:${(index % 60).toString().padLeft(2, '0')}:00',
  'thumb_v': 'v1',
};

String _id(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

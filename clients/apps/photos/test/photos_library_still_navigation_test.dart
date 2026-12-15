import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';

const _forbidden = 'urn:stube:problem:forbidden';
const _april = '2026-04';
const _march = '2026-03';

/// One synthetic item: [n] names it, [day] places it on the grid.
Map<String, Object?> _item(int n, {String kind = 'photo', int day = 5}) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': kind,
  'taken_local': '2026-04-${day.toString().padLeft(2, '0')}T12:00:00',
  'thumb_v': 'revision-$n',
};

/// Server order is p0, p1, p2, v3, p4; the grid shows day 5 (p0, p2, v3) before
/// day 4 (p1, p4), so the rendered stills are p0, p2, p1, p4.
final _interleaved = [
  _item(0),
  _item(1, day: 4),
  _item(2),
  _item(3, kind: 'video'),
  _item(4, day: 4),
];

String _id(int n) => _item(n)['id']! as String;

PhotosTimelineBucketItem _model(int n) =>
    PhotosTimelineBucketItem.fromJson(_item(n));

/// Answers every preview request with a never-ending one, and records it.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];

  @override
  bool get endSessionOnAuthenticationFailure => false;

  @override
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) {
    requests.add(assetId);
    return Completer<Stream<List<int>>>().future;
  }
}

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers a grid thumbnail with a PNG, or a typed 403 for a denied asset.
class _Http extends http.BaseClient {
  _Http(this.denied);

  final Set<String> denied;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final id = request.url.pathSegments[request.url.pathSegments.length - 3];
    if (!denied.contains(id)) {
      return http.StreamedResponse(Stream.value(_png), 200);
    }
    return http.StreamedResponse(
      Stream.value(
        utf8.encode(
          jsonEncode({'type': _forbidden, 'title': 'Synthetic', 'status': 403}),
        ),
      ),
      403,
      headers: const {'content-type': 'application/problem+json'},
    );
  }
}

class _Observer extends NavigatorObserver {
  var pops = 0;
  var removes = 0;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => pops++;

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) =>
      removes++;
}

/// One Library over [months] (bucket key to item JSON) with the viewer driver.
class _Rig {
  _Rig(this.tester, this.months);

  final WidgetTester tester;
  final Map<String, List<Map<String, Object?>>> months;
  final client = _Client();
  final driver = PhotosLibraryStillPreviewDriver();
  final observer = _Observer();
  final loaders = <PhotosLibraryMonthLoader>[];
  final thumbnails = <PhotosLibraryThumbnailLoader>[];
  final deniedThumbnails = <String>{};
  late AccountSession session;

  Future<void> open(String account, int n) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-navigation-test'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    session = await librarySession(tester, locks, account: account);
    await tester.pumpWidget(_app());
    final tile = _tile(n);
    await settle(tester, done: () => tile.evaluate().isNotEmpty);
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await settle(tester, done: () => client.requests.length == 1);
    expect(client.requests, [_id(n)]);
  }

  Finder _tile(int n) => find.byKey(ValueKey('photos-library-item-${_id(n)}'));

  PhotosThumbnailFetch _fetch() {
    final grid = OwnerAlbumContentsClient(
      session: session,
      httpClient: _Http(deniedThumbnails),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      endSessionOnAuthenticationFailure: false,
    );
    return ({
      required assetId,
      required thumbV,
      required transfer,
      required canSendRequest,
    }) => grid.getAssetThumbnail(
      assetId: assetId,
      variant: 'thumb',
      version: thumbV,
      transfer: transfer,
      canSendRequest: canSendRequest,
    );
  }

  Widget _app() => MaterialApp(
    theme: StubeTheme.light(),
    navigatorObservers: [observer],
    home: Scaffold(
      body: PhotosLibraryScreen(
        session: session,
        stillPreviewDriver: driver,
        isSessionActive: (_) => true,
        createLoader: (_) {
          final loader = PhotosLibraryMonthLoader(
            readBuckets: () async => PhotosTimelineBucketList.fromJson({
              'buckets': [
                for (final key in months.keys)
                  {'count': months[key]!.length, 'etag': 'e-$key', 'key': key},
              ],
            }),
            readMonth: (key) async =>
                PhotosTimelineBucketContents.fromJson({'items': months[key]}),
            isSessionCurrent: () => true,
            refreshGeneration: () => 1,
          );
          loaders.add(loader);
          return loader;
        },
        createThumbnailLoader: (session, _) {
          final loader = PhotosLibraryThumbnailLoader(
            accountKey: session.record.accountId,
            fetch: _fetch(),
          );
          thumbnails.add(loader);
          return loader;
        },
        createPreviewClient: ({required session, required isCurrent}) => client,
      ),
    ),
  );

  /// Moves through the driver and, when it moved, waits for the new request.
  Future<bool> move(PhotosLibraryStillDirection direction) async {
    final before = client.requests.length;
    final moved = driver.debugMoveStillPreview(direction);
    await tester.pump();
    if (moved) {
      await settle(tester, done: () => client.requests.length == before + 1);
    }
    expect(client.requests.length, moved ? before + 1 : before);
    return moved;
  }

  /// Walks until an edge and returns the asset ids requested on the way.
  Future<List<String>> walk(PhotosLibraryStillDirection direction) async {
    final seen = <String>[];
    while (await move(direction)) {
      seen.add(client.requests.last);
    }
    return seen;
  }

  /// Denies [n] through the production grid path: a typed 403 thumbnail.
  Future<void> denyOnGrid(int n) async {
    final month = loaders.last;
    final accepted = month.captureAcceptedMonth(_april)!;
    final item = _model(n);
    deniedThumbnails.add(_id(n).split(':').last);
    final loader = thumbnails.last;
    loader.reset(accountKey: session.record.accountId, fetch: _fetch());
    for (var g = 1; g <= 4 && month.containsAcceptedItem(accepted, item); g++) {
      loader.demand(item, scope: accepted, ownerGeneration: g);
      await settle(tester, done: () => loader.inFlight == 0);
    }
    expect(month.containsAcceptedItem(accepted, item), isFalse);
  }

  List<String> get orderIds => [
    for (final still in driver.debugStillOrder()!.stills) still.id,
  ];
}

void main() {
  testWidgets('photos_library_still_next_follows_rendered_grid_order', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {_april: _interleaved});
    await rig.open('next', 0);

    expect(await rig.walk(PhotosLibraryStillDirection.next), [
      _id(2),
      _id(1),
      _id(4),
    ], reason: 'day 5 stills, then day 4 stills, as the grid shows them');
    expect(rig.driver.debugStillOrder()!.hasNext, isFalse);
  });

  testWidgets('photos_library_still_non_adjacent_same_day_items_follow_grid', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: [_item(0), _item(1, day: 4), _item(2)],
    });
    await rig.open('same-day', 0);

    expect(rig.orderIds, [_id(0), _id(2), _id(1)]);
    expect(await rig.move(PhotosLibraryStillDirection.next), isTrue);
    expect(rig.client.requests.last, _id(2), reason: 'not the body neighbor');
    expect(await rig.move(PhotosLibraryStillDirection.previous), isTrue);
    expect(rig.client.requests.last, _id(0));
  });

  testWidgets('photos_library_still_previous_moves_to_prior_rendered_still', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {_april: _interleaved});
    await rig.open('previous', 4);

    expect(await rig.walk(PhotosLibraryStillDirection.previous), [
      _id(1),
      _id(2),
      _id(0),
    ]);
    expect(rig.driver.debugStillOrder()!.hasPrevious, isFalse);
  });

  testWidgets('photos_library_still_skips_videos_and_counts_stills_only', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {_april: _interleaved});
    await rig.open('videos', 0);

    final order = rig.driver.debugStillOrder()!;
    expect(order.count, 4, reason: 'five items, one a video');
    expect(rig.orderIds, isNot(contains(_id(3))));
    expect(order.index, 0);
    final walked = [
      ...await rig.walk(PhotosLibraryStillDirection.next),
      ...await rig.walk(PhotosLibraryStillDirection.previous),
    ];
    expect(walked, isNot(contains(_id(3))), reason: 'a video never opens');
    expect(rig.driver.debugStillOrder()!.count, 4);
  });

  testWidgets('photos_library_still_does_not_cross_months', (tester) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: [_item(0), _item(1)],
      _march: [
        for (final n in [10, 11])
          {..._item(n), 'taken_local': '2026-03-05T12:00:00'},
      ],
    });
    await rig.open('months', 0);
    final loader = rig.loaders.last;
    await tester.runAsync(() => loader.loadOlderThan(_april));
    final april = loader.captureAcceptedMonth(_april);
    final march = loader.captureAcceptedMonth(_march);
    expect(april, isNotNull, reason: 'April stays accepted');
    expect(march, isNotNull, reason: 'March was loaded');
    expect(loader.containsAcceptedItem(april!, _model(0)), isTrue);
    expect(loader.containsAcceptedItem(march!, _model(10)), isTrue);

    expect(rig.orderIds, [_id(0), _id(1)], reason: 'April stills only');
    expect(await rig.walk(PhotosLibraryStillDirection.next), [_id(1)]);
    expect(rig.driver.debugStillOrder()!.hasNext, isFalse);
    expect(await rig.walk(PhotosLibraryStillDirection.previous), [_id(0)]);
    expect(rig.client.requests, isNot(contains(_id(10))));
    expect(rig.client.requests, isNot(contains(_id(11))));
  });

  testWidgets(
    'photos_library_still_sibling_quarantine_keeps_viewer_and_updates_count_immediately',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester, {_april: _interleaved});
      await rig.open('quarantine', 2);
      expect(rig.orderIds, [_id(0), _id(2), _id(1), _id(4)]);
      expect(rig.driver.debugStillOrder()!.count, 4);

      await rig.denyOnGrid(1);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      var order = rig.driver.debugStillOrder()!;
      expect(order.count, 3, reason: 'the removed sibling left the count');
      expect([for (final s in order.stills) s.id], [_id(0), _id(2), _id(4)]);
      expect(order.index, 1);
      expect(order.hasPrevious && order.hasNext, isTrue);

      await rig.denyOnGrid(0);
      order = rig.driver.debugStillOrder()!;
      expect(order.count, 2);
      expect(order.hasPrevious, isFalse, reason: 'p0 is gone, p2 is first');
      expect(await rig.move(PhotosLibraryStillDirection.previous), isFalse);
      expect(await rig.move(PhotosLibraryStillDirection.next), isTrue);
      expect(rig.client.requests.last, _id(4), reason: 'skips removed p1');
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(rig.observer.pops + rig.observer.removes, 0);
    },
  );

  testWidgets('photos_library_still_order_is_null_after_the_route_closes', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {_april: _interleaved});
    await rig.open('closed', 0);
    expect(rig.driver.debugStillOrder(), isNotNull);

    await tester.tap(find.byTooltip('Back to Library'));
    expect(rig.driver.debugStillOrder(), isNull, reason: 'as Back is pressed');
    await tester.pumpAndSettle();
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(rig.driver.debugStillOrder(), isNull);
    expect(
      rig.driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
      isFalse,
    );
  });
}

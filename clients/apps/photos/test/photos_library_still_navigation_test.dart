import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' show max;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';

const _forbidden = 'urn:stube:problem:forbidden';
const _april = '2026-04';
const _march = '2026-03';
const _february = '2026-02';
const _january = '2026-01';
const _december = '2025-12';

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

List<Map<String, Object?>> _month(
  String month,
  Iterable<int> ns, {
  String kind = 'photo',
}) => [
  for (final n in ns)
    {..._item(n, kind: kind), 'taken_local': '$month-05T12:00:00'},
];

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
  final reads = <String>[];
  var indexReads = 0;
  final gates = <String, Completer<void>>{};
  final failing = <String, Object>{};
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
    await tester.pump();
    await tester.tap(tile);
    await settle(tester, done: () => client.requests.length == 1);
    expect(client.requests, [_id(n)]);
  }

  /// Opens April's first photo and jumps to its last, so that the list behind
  /// stays at the top and reads no month past March itself.
  Future<void> openAtAprilsEnd(String account) async {
    await open(account, 0);
    expect(await move(PhotosLibraryStillDirection.last), isTrue);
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
            readBuckets: () async {
              indexReads++;
              return PhotosTimelineBucketList.fromJson({
                'buckets': [
                  for (final key in months.keys)
                    {
                      // The server counts no month at nothing; one that reads
                      // as empty was counted before its photos left.
                      'count': max(1, months[key]!.length),
                      'etag': 'e-$key',
                      'key': key,
                    },
                ],
              });
            },
            readMonth: (key) async {
              reads.add(key);
              await gates[key]?.future;
              if (failing[key] case final error?) throw error;
              return PhotosTimelineBucketContents.fromJson({
                'items': months[key],
              });
            },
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

  Finder get previousControl =>
      find.byKey(const ValueKey('photos-library-still-previous'));
  Finder get nextControl =>
      find.byKey(const ValueKey('photos-library-still-next'));
  Finder get positionLabel =>
      find.byKey(const ValueKey('photos-library-still-position'));

  /// Activates [control] and waits for the request of the still it moved to.
  Future<void> press(Finder control) async {
    final before = client.requests.length;
    await tester.tap(control);
    await tester.pump();
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  /// Swipes the viewer by [offset] and waits for the request it caused.
  Future<void> swipe(Offset offset) async {
    final before = client.requests.length;
    await tester.fling(find.byType(PhotosLibraryStillPreview), offset, 1200);
    await tester.pump();
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  /// What was announced since the last call, in order.
  List<String> announced() => [
    for (final announcement in tester.takeAnnouncements()) announcement.message,
  ];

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

  testWidgets('next_on_the_last_photo_opens_the_older_month', (tester) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: _month(_april, [0, 1]),
      _march: _month(_march, [10, 11]),
    });
    await rig.open('older', 1);
    rig.announced();

    await rig.press(rig.nextControl);
    expect(rig.client.requests.last, _id(10));
    expect(find.text('Photo 1 of 2'), findsOneWidget);
    expect(rig.orderIds, [_id(10), _id(11)]);
    expect(rig.announced(), ['Photo 1 of 2, March 2026']);

    expect(await rig.walk(PhotosLibraryStillDirection.next), [_id(11)]);
    expect(
      rig.nextControl,
      findsNothing,
      reason: 'oldest photo of the Library',
    );
  });

  testWidgets('previous_on_the_first_photo_opens_the_newer_month', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: _month(_april, [0, 1]),
      _march: _month(_march, [10]),
    });
    await rig.open('newer', 10);
    expect(find.text('Photo 1 of 1'), findsOneWidget);

    await rig.swipe(const Offset(300, 0));
    expect(rig.client.requests.last, _id(1));
    expect(find.text('Photo 2 of 2'), findsOneWidget);
    expect(await rig.walk(PhotosLibraryStillDirection.previous), [_id(0)]);
    expect(rig.previousControl, findsNothing, reason: 'newest photo');
  });

  testWidgets('a_month_without_stills_is_read_and_passed_over', (tester) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: _month(_april, Iterable.generate(20)),
      _march: _month(_march, [100]),
      _february: [],
      _january: _month(_january, [200], kind: 'video'),
      _december: _month(_december, [300]),
    });
    await rig.openAtAprilsEnd('empty');
    await rig.press(rig.nextControl);
    expect(rig.reads, [_april, _march]);

    await rig.press(rig.nextControl);
    expect(rig.client.requests.last, _id(300));
    expect(rig.reads, [_april, _march, _february, _january, _december]);
  });

  testWidgets('a_late_month_after_the_person_moved_changes_nothing', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: _month(_april, Iterable.generate(20)),
      _march: _month(_march, [100, 101]),
      _february: _month(_february, [200]),
    });
    final gate = rig.gates[_february] = Completer<void>();
    await rig.openAtAprilsEnd('late');
    await rig.press(rig.nextControl);
    await rig.press(rig.nextControl);

    await tester.tap(rig.nextControl);
    await tester.pump();
    expect(find.text('Loading February 2026\u2026'), findsOneWidget);
    await tester.tap(rig.nextControl);
    await tester.pump();
    expect(rig.reads.where((key) => key == _february), hasLength(1));

    await rig.press(rig.previousControl);
    expect(find.textContaining('Loading February'), findsNothing);
    final requests = rig.client.requests.length;
    gate.complete();
    await settle(tester);
    expect(rig.client.requests, hasLength(requests));
    expect(rig.client.requests.last, _id(100));
  });

  for (final (name, problem, note) in [
    (
      'offline',
      http.ClientException('Synthetic') as Object,
      'Its photos need the server',
    ),
    (
      'rate_limited',
      const StubeProblem(
        type: 'urn:stube:problem:rate-limited',
        title: 'Synthetic',
        status: 429,
        retryAfter: Duration(seconds: 30),
      ),
      'Too many requests',
    ),
    (
      'not_found',
      const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Synthetic',
        status: 404,
      ),
      'Month no longer available',
    ),
  ]) {
    testWidgets('a_failed_neighbor_read_keeps_the_photo_$name', (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester, {
        _april: _month(_april, Iterable.generate(20)),
        _march: _month(_march, [100]),
        _february: _month(_february, [200]),
      });
      rig.failing[_february] = problem;
      await rig.openAtAprilsEnd('failed-$name');
      await rig.press(rig.nextControl);

      await tester.tap(rig.nextControl);
      await settle(tester);
      expect(
        find.text('Couldn\u2019t load February 2026. $note.'),
        findsOneWidget,
      );
      expect(rig.client.requests.last, _id(100));
      expect(find.text('Photo 1 of 1'), findsOneWidget);
      expect(rig.reads.where((key) => key == _february), hasLength(1));
      expect(rig.indexReads, 1);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);

      await tester.tap(rig.nextControl);
      await settle(tester);
      expect(
        rig.reads.where((key) => key == _february),
        hasLength(name == 'rate_limited' ? 1 : 2),
        reason: 'one read a press, and none during a wait',
      );
    });
  }

  testWidgets('back_returns_to_the_tile_in_the_other_month', (tester) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: _month(_april, Iterable.generate(20)),
      _march: _month(_march, [100]),
      _february: _month(_february, [200]),
    });
    await rig.openAtAprilsEnd('return');
    await rig.press(rig.nextControl);
    await rig.press(rig.nextControl);
    expect(rig.client.requests.last, _id(200));

    await tester.tap(find.byTooltip('Back to Library'));
    await tester.pumpAndSettle();
    final tile = rig._tile(200);
    expect(tile.hitTestable(), findsOneWidget);
    expect(
      Focus.of(
        tester.element(
          find.descendant(of: tile, matching: find.byType(InkWell)).first,
        ),
      ).hasFocus,
      isTrue,
    );
  });

  testWidgets(
    'photos_library_still_sibling_quarantine_keeps_viewer_and_updates_count_immediately',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester, {_april: _interleaved});
      await rig.open('quarantine', 2);
      expect(rig.orderIds, [_id(0), _id(2), _id(1), _id(4)]);
      expect(rig.driver.debugStillOrder()!.count, 4);
      expect(find.text('Photo 2 of 4'), findsOneWidget);
      rig.announced();

      await rig.denyOnGrid(1);
      await tester.pump();
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      var order = rig.driver.debugStillOrder()!;
      expect(order.count, 3, reason: 'the removed sibling left the count');
      expect([for (final s in order.stills) s.id], [_id(0), _id(2), _id(4)]);
      expect(order.index, 1);
      expect(order.hasPrevious && order.hasNext, isTrue);
      expect(find.text('Photo 2 of 3'), findsOneWidget, reason: 'no move made');
      expect(rig.previousControl, findsOneWidget);
      expect(rig.nextControl, findsOneWidget);
      final said = rig.announced();
      expect(said, ['Photo 2 of 3'], reason: 'once, and without the sibling');
      expect(said.join(), isNot(contains(_id(1).split(':').last)));

      await rig.denyOnGrid(0);
      await tester.pump();
      order = rig.driver.debugStillOrder()!;
      expect(order.count, 2);
      expect(order.hasPrevious, isFalse, reason: 'p0 is gone, p2 is first');
      expect(find.text('Photo 1 of 2'), findsOneWidget);
      expect(rig.previousControl, findsNothing, reason: 'the edge is hidden');
      expect(rig.nextControl, findsOneWidget);
      expect(rig.announced(), ['Photo 1 of 2']);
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

  testWidgets('photos_library_still_edge_hides_control_and_announces', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: [_item(0), _item(1), _item(2)],
    });
    await rig.open('edge', 0);
    expect(rig.previousControl, findsNothing, reason: 'first has no Previous');
    expect(rig.nextControl, findsOneWidget);
    rig.announced();

    await rig.press(rig.nextControl);
    expect(rig.previousControl, findsOneWidget);
    expect(rig.nextControl, findsOneWidget);
    expect(rig.announced(), ['Photo 2 of 3']);

    await rig.press(rig.nextControl);
    expect(rig.nextControl, findsNothing, reason: 'last has no Next');
    expect(rig.previousControl, findsOneWidget);
    expect(rig.announced(), ['Photo 3 of 3. Last photo in this month']);

    await rig.press(rig.previousControl);
    await rig.press(rig.previousControl);
    expect(rig.previousControl, findsNothing);
    expect(rig.nextControl, findsOneWidget);
    expect(rig.announced(), [
      'Photo 2 of 3',
      'Photo 1 of 3. First photo in this month',
    ]);
    expect(rig.client.requests, [_id(0), _id(1), _id(2), _id(1), _id(0)]);
  });

  testWidgets('photos_library_still_single_still_has_no_navigation', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: [_item(0), _item(1, kind: 'video'), _item(2, kind: 'video')],
    });
    await rig.open('single', 0);

    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(find.byTooltip('Back to Library'), findsOneWidget);
    expect(rig.previousControl, findsNothing);
    expect(rig.nextControl, findsNothing);
    expect(rig.positionLabel, findsNothing);
    expect(rig.announced(), isEmpty);
  });

  testWidgets('photos_library_still_announces_position', (tester) async {
    platform(TargetPlatform.android);
    final semantics = tester.ensureSemantics();
    final rig = _Rig(tester, {
      _april: [for (var n = 0; n < 4; n++) _item(n)],
    });
    await rig.open('position', 1);

    expect(rig.announced(), ['Photo 2 of 4'], reason: 'once, when it opens');
    expect(find.text('Photo 2 of 4'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Photo 2 of 4, April 2026'),
      findsOneWidget,
      reason: 'the position is exposed with the month heading',
    );
    expect(find.byTooltip('Previous photo'), findsOneWidget);
    expect(find.byTooltip('Next photo'), findsOneWidget);

    await rig.press(rig.nextControl);
    expect(find.text('Photo 3 of 4'), findsOneWidget);
    expect(rig.announced(), ['Photo 3 of 4']);
    semantics.dispose();
  });

  testWidgets('photos_library_still_swipe_navigates_at_1x', (tester) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester, {
      _april: [for (var n = 0; n < 3; n++) _item(n)],
    });
    await rig.open('swipe', 1);

    await rig.swipe(const Offset(-300, 0));
    expect(rig.client.requests.last, _id(2), reason: 'left swipe is next');
    expect(find.text('Photo 3 of 3'), findsOneWidget);

    await rig.swipe(const Offset(300, 0));
    expect(rig.client.requests.last, _id(1), reason: 'right swipe is previous');
    expect(find.text('Photo 2 of 3'), findsOneWidget);

    await tester.fling(
      find.byType(PhotosLibraryStillPreview),
      const Offset(0, -300),
      1200,
    );
    await tester.pump();
    expect(rig.client.requests, hasLength(3), reason: 'vertical is no move');
  });
}

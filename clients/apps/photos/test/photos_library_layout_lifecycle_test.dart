import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_grid.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/library_session.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-lifecycle');
  });

  tearDown(() => locks.delete(recursive: true));
  testWidgets('photos_library_grid_390dp_three_square_columns', (tester) async {
    final semantics = tester.ensureSemantics();
    await _pump(tester, const Size(390, 844), _assets(6));

    final tiles = find.byType(StubeMediaTile);
    final first = tester.getRect(tiles.at(0));
    final second = tester.getRect(tiles.at(1));
    final third = tester.getRect(tiles.at(2));
    final fourth = tester.getRect(tiles.at(3));
    expect(first.left, 20);
    expect(first.width, closeTo(114, 0.1));
    expect(first.width, closeTo(first.height, 0.01));
    expect(second.left - first.right, closeTo(4, 0.01));
    expect(third.left - second.right, closeTo(4, 0.01));
    expect(third.right, closeTo(390 - 20, 0.01));
    expect(fourth.left, first.left);
    expect(fourth.top - first.bottom, closeTo(4, 0.01));
    final data = tester.getSemantics(tiles.at(0)).getSemanticsData();
    expect(data.hasAction(SemanticsAction.tap), isFalse);
    semantics.dispose();
  });

  testWidgets(
    'photos_library_grid_320dp_two_columns_and_reachable_navigation',
    (tester) async {
      final items = [
        for (var i = 0; i < 4; i++) _asset(i, '2026-04-10T12:0$i:00'),
        for (var i = 4; i < 7; i++) _asset(i, '2026-04-09T12:0$i:00'),
      ];
      final semantics = tester.ensureSemantics();

      await _pump(tester, const Size(320, 800), items);
      final theme = Theme.of(
        tester.element(find.byType(PhotosLibraryMonthGrid)),
      ).textTheme;
      expect(_headingStyle(tester), theme.headlineSmall);

      final tiles = find.byType(StubeMediaTile);
      final rects = [for (var i = 0; i < 7; i++) tester.getRect(tiles.at(i))];
      expect(rects[0].left, 20);
      expect(rects[0].width, closeTo(138, 0.1));
      expect(rects[0].width, closeTo(rects[0].height, 0.01));
      expect(rects[1].left - rects[0].right, closeTo(4, 0.01));
      expect(rects[1].right, closeTo(320 - 20, 0.01));
      expect(rects[1].top, rects[0].top);
      expect(rects[2].left, rects[0].left);
      expect(rects[2].top - rects[0].bottom, closeTo(4, 0.01));

      final month = tester.getRect(find.text('April 2026'));
      final friday = find.text('Fri 10 Apr');
      final thursday = find.text('Thu 9 Apr');
      expect(find.text('Friday, 10 April 2026'), findsNothing);
      expect(find.text('Thursday, 9 April 2026'), findsNothing);
      expect(find.text('7 items'), findsOneWidget);
      expect(month.bottom, lessThanOrEqualTo(tester.getRect(friday).top));
      expect(tester.getRect(friday).bottom, lessThanOrEqualTo(rects[0].top));
      expect(rects[3].bottom, lessThanOrEqualTo(tester.getRect(thursday).top));
      expect(tester.getRect(thursday).bottom, lessThanOrEqualTo(rects[4].top));
      for (final (day, full) in [
        (friday, 'Friday, 10 April 2026'),
        (thursday, 'Thursday, 9 April 2026'),
      ]) {
        final data = tester.getSemantics(day).getSemanticsData();
        expect(data.flagsCollection.isHeader, isTrue);
        expect(data.label, full, reason: 'readers hear the full date once');
      }

      await _pump(tester, const Size(320, 400), items);
      expect(_headingStyle(tester), theme.titleMedium);
      expect(find.byType(StubeMediaTile), findsWidgets);

      final bar = find.byType(NavigationBar);
      await tester.tap(find.descendant(of: bar, matching: find.text('Albums')));
      await tester.pumpAndSettle();
      expect(find.text('Albums slot'), findsOneWidget);
      await tester.tap(
        find.descendant(of: bar, matching: find.text('Library')),
      );
      await tester.pumpAndSettle();
      expect(find.byType(PhotosLibraryMonthGrid), findsOneWidget);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
  );

  testWidgets('photos_library_short_height_keeps_last_row_above_bar', (
    tester,
  ) async {
    final items = _assets(90);
    await _pump(tester, const Size(320, 480), items);

    final scrollable = find.descendant(
      of: find.byType(PhotosLibraryMonthGrid),
      matching: find.byType(Scrollable),
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pump();

    final viewport = tester.getRect(scrollable.first);
    final barTop = tester.getTopLeft(find.byType(NavigationBar)).dy;
    expect(viewport.bottom, lessThanOrEqualTo(barTop));
    for (final index in [88, 89]) {
      final tile = find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == _id(index),
      );
      expect(tile, findsOneWidget);
      final rect = tester.getRect(tile);
      expect(rect.top, greaterThanOrEqualTo(viewport.top));
      expect(rect.bottom, lessThanOrEqualTo(viewport.bottom));
      expect(rect.bottom, lessThanOrEqualTo(barTop));
    }
  });

  testWidgets(
    'photos_library_month_count_is_the_rendered_tiles_not_the_index',
    (tester) async {
      final lib = _Library();
      var ids = [1, 2, 3];
      lib.serve = (request) async => request.url.path.contains('/thumbnail/')
          ? _png()
          : request.url.path == _index
          ? _months(['2026-07'])
          : _month(ids);
      await tester.pumpWidget(
        _library(lib, await librarySession(tester, locks)),
      );
      await _settle(tester);

      final count = find.byKey(const ValueKey('photos-library-month-count'));
      expect(
        tester.widget<Text>(count).data,
        '3 items',
        reason: 'the index says 1; three tiles are shown',
      );
      expect(find.text('July 2026'), findsOneWidget);

      ids = [1];
      await _pull(tester);
      expect(tester.widget<Text>(count).data, '1 item');
    },
  );

  testWidgets('photos_library_month_count_drops_a_tile_that_is_removed', (
    tester,
  ) async {
    final lib = _Library();
    lib.serve = (request) async {
      final path = request.url.path;
      if (path.contains(_uuid(2)) && path.contains('/thumbnail/')) {
        return _problem('not-found', 404);
      }
      return path.contains('/thumbnail/')
          ? _png()
          : path == _index
          ? _months(['2026-07'])
          : _month([1, 2, 3]);
    };
    await tester.pumpWidget(_library(lib, await librarySession(tester, locks)));
    await _settle(tester);

    expect(_tiles(tester), {_id(1), _id(3)});
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('photos-library-month-count')),
          )
          .data,
      '2 items',
      reason: 'a tile the viewer cannot see is not counted',
    );
  });

  for (final (name, theme) in <(String, ThemeData)>[
    ('day', StubeTheme.light()),
    ('evening', StubeTheme.dark()),
  ]) {
    testWidgets(
      'photos_library_320dp_at_2x_text_has_title_count_and_reachable_chrome_in_$name',
      (tester) async {
        final semantics = tester.ensureSemantics();
        final items = [
          for (var i = 0; i < 4; i++) _asset(i, '2026-04-10T12:0$i:00'),
          for (var i = 4; i < 7; i++) _asset(i, '2026-04-09T12:0$i:00'),
        ];
        tester.view.physicalSize = const Size(320, 640);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            theme: theme,
            locale: const Locale('en', 'GB'),
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            supportedLocales: const [Locale('en', 'GB')],
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context)
                  .copyWith(textScaler: const TextScaler.linear(2)),
              child: child!,
            ),
            home: PhotosLibraryNavigation(
              library: PhotosLibraryMonthGrid(
                bucketKey: '2026-04',
                items: items,
              ),
              albums: const Center(child: Text('Albums slot')),
              accountName: 'Alex',
              onAccount: () {},
            ),
          ),
        );
        await tester.pumpAndSettle();

        expect(tester.takeException(), isNull);
        expect(
          find.descendant(
            of: find.byType(AppBar),
            matching: find.text('Library'),
          ),
          findsOneWidget,
        );
        expect(find.text('7 items'), findsOneWidget);
        expect(find.text('Fri 10 Apr'), findsOneWidget);
        final account = find.byTooltip('Account');
        expect(tester.getSize(account).width, greaterThanOrEqualTo(48));
        expect(tester.getSize(account).height, greaterThanOrEqualTo(48));
        final bar = find.byType(NavigationBar);
        for (final label in ['Library', 'Albums']) {
          final tab = find.descendant(of: bar, matching: find.text(label));
          expect(tab, findsOneWidget);
          expect(tester.getRect(tab).bottom, lessThanOrEqualTo(640));
        }
        semantics.dispose();
      },
    );
  }

  testWidgets('photos_library_screen_shows_badges_from_the_server_fields', (
    tester,
  ) async {
    final lib = _Library();
    lib.serve = (request) async {
      if (request.url.path.contains('/thumbnail/')) return _png();
      if (request.url.path == _index) return _months(['2026-07']);
      return _json({
        'items': [
          {..._wire(1, '2026-07'), 'favourite': true},
          _wire(2, '2026-07'),
          {..._wire(3, '2026-07'), 'kind': 'video', 'duration_ms': 83400},
          {..._wire(4, '2026-07'), 'kind': 'video'},
        ],
      });
    };
    await tester.pumpWidget(_library(lib, await librarySession(tester, locks)));
    await _settle(tester);

    expect(find.byKey(StubeMediaTile.favouriteBadgeKey), findsOneWidget);
    expect(find.byKey(StubeMediaTile.durationBadgeKey), findsOneWidget);
    expect(find.text('1:23'), findsOneWidget);
    expect(_tiles(tester), {_id(1), _id(2), _id(3), _id(4)});
  });

  for (final (name, theme) in <(String, ThemeData)>[
    ('day', StubeTheme.light()),
    ('evening', StubeTheme.dark()),
  ]) {
    for (final (size, scale) in <(Size, double)>[
      (const Size(390, 844), 1),
      (const Size(320, 480), 1),
      (const Size(320, 640), 2),
    ]) {
      testWidgets(
        'photos_library_badges_keep_tile_geometry_at_${size.width.toInt()}x${size.height.toInt()}_${scale}x_in_$name',
        (tester) async {
          tester.view.physicalSize = size;
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.reset);
          Future<List<Rect>> rects(bool badges) async {
            await tester.pumpWidget(
              MaterialApp(
                theme: theme,
                locale: const Locale('en', 'GB'),
                localizationsDelegates: GlobalMaterialLocalizations.delegates,
                supportedLocales: const [Locale('en', 'GB')],
                builder: (context, child) => MediaQuery(
                  data: MediaQuery.of(context)
                      .copyWith(textScaler: TextScaler.linear(scale)),
                  child: child!,
                ),
                home: PhotosLibraryNavigation(
                  library: PhotosLibraryMonthGrid(
                    bucketKey: '2026-04',
                    items: [
                      for (var i = 0; i < 6; i++)
                        PhotosTimelineBucketItem(
                          archived: false,
                          durationMs: badges && i.isOdd ? 3723000 : null,
                          favourite: badges && i.isEven,
                          hasMotion: false,
                          id: _id(i),
                          kind: i.isOdd ? 'video' : 'photo',
                          takenLocal: '2026-04-10T12:0$i:00',
                          thumbV: 'v1',
                        ),
                    ],
                  ),
                  albums: const Center(child: Text('Albums slot')),
                  accountName: 'Alex',
                  onAccount: () {},
                ),
              ),
            );
            await tester.pumpAndSettle();
            expect(tester.takeException(), isNull);
            return [
              for (final tile in tester.widgetList(find.byType(StubeMediaTile)))
                tester.getRect(find.byWidget(tile)),
            ];
          }

          final plain = await rects(false);
          final badged = await rects(true);
          expect(plain, isNotEmpty);
          expect(badged, plain, reason: 'badges never move or resize a tile');
          for (final tile in badged) {
            expect(tile.width, closeTo(tile.height, 0.01));
          }
          for (final chip in tester.widgetList(
            find.byKey(StubeMediaTile.durationBadgeKey),
          )) {
            final rect = tester.getRect(find.byWidget(chip));
            expect(
              badged.any(
                (tile) =>
                    tile.contains(rect.topLeft) &&
                    tile.contains(rect.bottomRight - const Offset(1, 1)),
              ),
              isTrue,
              reason: 'the length sits fully inside its tile',
            );
          }
          expect(find.text('1:02:03'), findsWidgets);
        },
      );
    }
  }

  testWidgets(
    'photos_library_revalidates_on_foreground_return_library_return_and_pull_refresh',
    (tester) async {
      final lib = _Library();
      var read = 0;
      lib.serve = (request) async => request.url.path.contains('/thumbnail/')
          ? _png()
          : request.url.path == _index
          ? _months(['2026-07'])
          : _month([++read]);
      final session = await librarySession(tester, locks);
      await tester.pumpWidget(_library(lib, session));
      await _settle(tester);
      expect(_tiles(tester), {_id(1)});

      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await _settle(tester);
      expect(lib.reads(_index), 2);
      expect(_tiles(tester), {_id(2)});

      await tester.pumpWidget(_library(lib, session, refreshRequest: 1));
      await _settle(tester);
      expect(lib.reads(_index), 3);
      expect(_tiles(tester), {_id(3)});

      unawaited(
        tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh(),
      );
      await _settle(tester);
      expect(lib.reads(_index), 4);
      expect(_tiles(tester), {_id(4)});
      expect(lib.reads('$_index/2026-07'), 4);
    },
  );

  testWidgets('photos_library_replaces_and_prunes_bucket_index', (
    tester,
  ) async {
    final lib = _Library();
    var months = ['2026-07', '2026-06'];
    lib.serve = (request) async {
      final path = request.url.path;
      if (path.contains('/thumbnail/')) return _png();
      if (path == _index) return _months(months);
      return path.endsWith('2026-06') ? _month([6], '2026-06') : _month([7]);
    };
    await tester.pumpWidget(_library(lib, await librarySession(tester, locks)));
    await _settle(tester);
    final july = _thumb(tester, 7);
    expect(_decoded(july), isTrue);

    await tester.tap(find.byKey(const ValueKey('photos-library-older-action')));
    await _settle(tester);
    final june = _thumb(tester, 6);
    expect(_tiles(tester), contains(_id(6)));
    expect(_decoded(june), isTrue);

    months = ['2026-07'];
    await _pull(tester);
    expect(_tiles(tester), {_id(7)});
    expect(_decoded(june), isFalse);

    months = [];
    await _pull(tester);
    expect(find.text('No photos yet'), findsOneWidget);
    expect(_tiles(tester), isEmpty);
    expect(_decoded(july), isFalse);
  });

  testWidgets(
    'photos_library_evicts_removed_asset_thumbnail_and_decoded_image',
    (tester) async {
      final lib = _Library();
      var ids = [1, 2];
      lib.serve = (request) async => request.url.path.contains('/thumbnail/')
          ? _png()
          : request.url.path == _index
          ? _months(['2026-07'])
          : _month(ids);
      await tester.pumpWidget(
        _library(lib, await librarySession(tester, locks)),
      );
      await _settle(tester);
      final removed = _thumb(tester, 2);
      expect(_tiles(tester), {_id(1), _id(2)});
      expect([_decoded(_thumb(tester, 1)), _decoded(removed)], [true, true]);

      final removedPath = '/api/photos/v1/assets/${_uuid(2)}/thumbnail/thumb';
      expect(lib.reads(removedPath), 1);

      ids = [1];
      await _pull(tester);

      expect(_tiles(tester), {_id(1)});
      expect(_decoded(removed), isFalse);
      expect(lib.reads(removedPath), 1);
      expect(_decoded(_thumb(tester, 1)), isTrue);
    },
  );

  testWidgets('photos_library_ignores_earlier_refresh_generation', (
    tester,
  ) async {
    final lib = _Library();
    final oldIndex = Completer<http.StreamedResponse>();
    Completer<http.StreamedResponse>? heldMonth;
    var indexReads = 0;
    var served = 2;
    lib.serve = (request) {
      final path = request.url.path;
      if (path.contains('/thumbnail/')) return Future.value(_png());
      if (path == _index) {
        return indexReads++ == 0
            ? oldIndex.future
            : Future.value(_months(['2026-07']));
      }
      final held = heldMonth;
      heldMonth = null;
      return held?.future ?? Future.value(_month([served]));
    };
    final session = await librarySession(tester, locks);
    await tester.pumpWidget(_library(lib, session));
    lib.generation = 2;
    await tester.pumpWidget(_library(lib, session, refreshRequest: 1));
    await _settle(tester);
    expect(indexReads, 2);
    expect(_tiles(tester), {_id(2)});

    oldIndex.complete(_months(['2026-06']));
    await _settle(tester);
    expect(_tiles(tester), {_id(2)});
    expect(lib.reads('$_index/2026-06'), 0);

    final oldBody = heldMonth = Completer<http.StreamedResponse>();
    lib.generation = 3;
    await tester.pumpWidget(_library(lib, session, refreshRequest: 2));
    await _settle(tester);
    expect(heldMonth, isNull, reason: 'the stale body request is in flight');
    served = 4;
    lib.generation = 4;
    await tester.pumpWidget(_library(lib, session, refreshRequest: 3));
    await _settle(tester);
    expect(_tiles(tester), {_id(4)});

    oldBody.complete(_month([3]));
    await _settle(tester);
    expect(_tiles(tester), {_id(4)});
    expect(lib.requests.where((r) => r.contains(_uuid(3))), isEmpty);
  });

  testWidgets(
    'photos_library_late_thumbnail_body_after_access_loss_is_discarded',
    (tester) async {
      PaintingBinding.instance.imageCache.clear();
      final lib = _Library();
      var cancelled = false;
      final body = StreamController<List<int>>(
        onCancel: () => cancelled = true,
      );
      var denied = false;
      var thumbnailReads = 0;
      lib.serve = (request) async {
        final path = request.url.path;
        if (path.contains('/thumbnail/')) {
          return ++thumbnailReads == 1
              ? http.StreamedResponse(
                  body.stream,
                  200,
                  headers: {'content-type': 'image/png'},
                )
              : _png();
        }
        if (denied) return _problem('forbidden', 403);
        return path == _index ? _months(['2026-07']) : _month([1]);
      };
      final session = await librarySession(tester, locks);
      final thumbnail = '/api/photos/v1/assets/${_uuid(1)}/thumbnail/thumb';
      await tester.pumpWidget(_library(lib, session));
      await _settle(tester);
      expect(_tiles(tester), {_id(1)});
      expect(lib.reads(thumbnail), 1);
      expect(body.hasListener, isTrue);

      denied = true;
      await _pull(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(_tiles(tester), isEmpty);
      expect(body.hasListener, isFalse);
      expect(cancelled, isTrue);

      body.add(base64Decode(_pixel));
      unawaited(body.close());
      await _settle(tester);
      expect(_tiles(tester), isEmpty);
      expect(find.byType(Image, skipOffstage: false), findsNothing);
      expect(PaintingBinding.instance.imageCache.currentSize, 0);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(tester.takeException(), isNull);

      denied = false;
      lib.generation = 2;
      await tester.pumpWidget(_library(lib, session, refreshRequest: 1));
      await _settle(tester);
      expect(_tiles(tester), {_id(1)});
      expect(lib.reads(thumbnail), 2);
      expect(_decoded(_thumb(tester, 1)), isTrue);
    },
  );

  testWidgets('photos_library_access_loss_clears_visible_data', (tester) async {
    for (final denyIndex in [false, true]) {
      final lib = _Library();
      var denied = false;
      lib.serve = (request) async {
        final path = request.url.path;
        if (path.contains('/thumbnail/')) return _png();
        final isIndex = path == _index;
        if (denied && isIndex == denyIndex) return _problem('forbidden', 403);
        return isIndex ? _months(['2026-07']) : _month([1]);
      };
      await tester.pumpWidget(
        _library(lib, await librarySession(tester, locks)),
      );
      await _settle(tester);
      final image = _thumb(tester, 1);
      expect(_decoded(image), isTrue);

      denied = true;
      await _pull(tester);

      expect(find.text('No access to Photos'), findsOneWidget);
      expect(_tiles(tester), isEmpty);
      expect(_decoded(image), isFalse);
      expect(find.text('Retry'), findsNothing);
      final requests = lib.requests.length;
      await tester.pump(const Duration(minutes: 1));
      expect(lib.requests, hasLength(requests));
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets('photos_library_account_change_clears_before_reload', (
    tester,
  ) async {
    final lib = _Library();
    final secondIndex = Completer<http.StreamedResponse>();
    final lateBody = Completer<http.StreamedResponse>();
    var second = false;
    lib.serve = (request) {
      final path = request.url.path;
      if (path.contains('/thumbnail/')) return Future.value(_png());
      if (path == _index) {
        return second
            ? secondIndex.future
            : Future.value(_months(['2026-07', '2026-06']));
      }
      return !second && path.endsWith('2026-06')
          ? lateBody.future
          : Future.value(_month([second ? 5 : 1]));
    };
    final first = await librarySession(tester, locks);
    final other = await librarySession(tester, locks, account: 'other');
    var current = first;
    bool isActive(AccountSession session) => identical(session, current);
    await tester.pumpWidget(_library(lib, first, isSessionActive: isActive));
    await _settle(tester);
    final image = _thumb(tester, 1);
    expect(_decoded(image), isTrue);

    await tester.tap(find.byKey(const ValueKey('photos-library-older-action')));
    await _settle(tester);
    expect(lib.reads('$_index/2026-06'), 1);
    expect(lateBody.isCompleted, isFalse);
    expect(_tiles(tester), {_id(1)});
    expect(_decoded(image), isTrue);
    second = true;
    current = other;
    await tester.pumpWidget(_library(lib, other, isSessionActive: isActive));

    expect(_tiles(tester), isEmpty);
    expect(find.byType(Image, skipOffstage: false), findsNothing);
    expect(_decoded(image), isFalse);
    expect(find.text('Loading your library'), findsOneWidget);

    expect(isActive(first), isFalse);
    expect(isActive(other), isTrue);
    lateBody.complete(_month([9]));
    await _settle(tester);
    expect(_tiles(tester), isEmpty);
    expect(lib.requests.where((r) => r.contains(_uuid(9))), isEmpty);

    secondIndex.complete(_months(['2026-07']));
    await _settle(tester);
    expect(_tiles(tester), {_id(5)});
  });
}

String _uuid(int index) => _id(index).split(':').last;

Future<void> _pull(WidgetTester tester) async {
  unawaited(
    tester.widget<RefreshIndicator>(find.byType(RefreshIndicator)).onRefresh(),
  );
  await _settle(tester);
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

http.StreamedResponse _problem(String name, int status) => _bytes(
  utf8.encode(
    jsonEncode({
      'type': 'urn:stube:problem:$name',
      'title': 'Synthetic $name',
      'status': status,
    }),
  ),
  status,
  'application/problem+json',
);

Map<String, Object?> _wire(int index, String key) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(index),
  'kind': 'photo',
  'taken_local': '$key-05T12:00:00',
  'thumb_v': 'v1',
};

http.StreamedResponse _months(List<String> keys) => _json({
  'buckets': [
    for (final key in keys) {'count': 1, 'etag': key, 'key': key},
  ],
});

http.StreamedResponse _month(List<int> ids, [String key = '2026-07']) => _json({
  'items': [for (final id in ids) _wire(id, key)],
});

/// The synthetic Photos server and the loaders the screen builds over it.
class _Library {
  final requests = <String>[];
  var generation = 1;
  late Future<http.StreamedResponse> Function(http.BaseRequest request) serve =
      (request) async => request.url.path.contains('/thumbnail/')
      ? _png()
      : request.url.path == _index
      ? _months(['2026-07'])
      : _month([1]);

  int reads(String path) => requests.where((r) => r == path).length;
}

Widget _library(
  _Library lib,
  AccountSession session, {
  int refreshRequest = 0,
  bool Function(AccountSession)? isSessionActive,
}) {
  final client = MockClient.streaming((request, _) {
    lib.requests.add(request.url.path);
    return lib.serve(request);
  });
  PhotosLibraryClient connect(AccountSession active) => PhotosLibraryClient(
    session: active,
    httpClient: client,
    isCurrent: () => isSessionActive?.call(active) ?? true,
    refreshGeneration: () => lib.generation,
  );
  return MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhotosLibraryScreen(
        session: session,
        refreshRequest: refreshRequest,
        isSessionActive: isSessionActive ?? (_) => true,
        createLoader: (active) {
          final library = connect(active);
          return PhotosLibraryMonthLoader(
            readBuckets: library.listTimelineBuckets,
            readMonth: (key) => library.getTimelineBucket(key: key),
            isSessionCurrent: () => isSessionActive?.call(active) ?? true,
            refreshGeneration: () => lib.generation,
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

Set<String> _tiles(WidgetTester tester) => {
  for (final tile in tester.widgetList<StubeMediaTile>(
    find.byType(StubeMediaTile, skipOffstage: false),
  ))
    tile.item.id,
};

ImageProvider? _thumb(WidgetTester tester, int index) => tester
    .widgetList<StubeMediaTile>(
      find.byType(StubeMediaTile, skipOffstage: false),
    )
    .firstWhere((tile) => tile.item.id == _id(index))
    .item
    .thumb;

bool _decoded(ImageProvider? image) =>
    image is MemoryImage &&
    PaintingBinding.instance.imageCache.statusForKey(image).tracked;

Future<void> _pump(
  WidgetTester tester,
  Size size,
  List<PhotosTimelineBucketItem> items,
) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      locale: const Locale('en', 'GB'),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('en', 'GB')],
      home: PhotosLibraryNavigation(
        library: PhotosLibraryMonthGrid(bucketKey: '2026-04', items: items),
        albums: const Center(child: Text('Albums slot')),
        accountName: 'Alex',
        onAccount: () {},
      ),
    ),
  );
  await tester.pumpAndSettle();
}

TextStyle? _headingStyle(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const ValueKey('photos-library-month-heading')))
    .style;

List<PhotosTimelineBucketItem> _assets(int count) => List.generate(
  count,
  (index) => _asset(
    index,
    '2026-04-10T12:${(index % 60).toString().padLeft(2, '0')}:00',
  ),
);

PhotosTimelineBucketItem _asset(int index, String takenLocal) =>
    PhotosTimelineBucketItem(
      archived: false,
      favourite: false,
      hasMotion: false,
      id: _id(index),
      kind: 'photo',
      takenLocal: takenLocal,
      thumbV: 'v1',
      thumbhash: null,
    );

String _id(int index) =>
    'stube:photos:asset:00000000-0000-7000-8000-${(index + 1).toRadixString(16).padLeft(12, '0')}';

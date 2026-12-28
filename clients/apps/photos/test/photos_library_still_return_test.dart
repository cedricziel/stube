import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' show min;

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

const _april = '2026-04';
const _forbidden = 'urn:stube:problem:forbidden';

String _local(int n) => _id(n).split(':').last;

String _id(int n) =>
    'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
    '${n.toString().padLeft(12, '0')}';

Map<String, Object?> _item(int n, {String day = '2026-04-05'}) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(n),
  'kind': 'photo',
  'taken_local': '${day}T12:00:00',
  'thumb_v': 'revision-$n',
};

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers every viewer preview request with a one-pixel photo, and records it.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];

  /// Answers the next request instead, when set.
  Completer<Stream<List<int>>>? answer;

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
    final held = answer;
    answer = null;
    return held?.future ?? Future.value(Stream.value(_png));
  }
}

/// A Library of [count] stills in one month with the viewer driver attached.
class _Rig {
  _Rig(this.tester);

  final WidgetTester tester;
  final count = 60;
  final client = _Client();
  final driver = PhotosLibraryStillPreviewDriver();
  final fetched = <String>[];
  final denied = <String>{};
  final loaders = <PhotosLibraryMonthLoader>[];
  final thumbnails = <PhotosLibraryThumbnailLoader>[];
  var bucketReads = 0;
  int? secondDayFrom;
  DateTime? retryDeliveredAt;
  ({int inFlight, List<String> fetched})? at401;
  var refreshRequest = 0;
  var clock = DateTime.utc(2026, 4, 5, 12);
  final retryLater = <String>{};
  final events = <String>[];
  final unauthorized = <String>{};
  var monthReads = 0;
  var holdThumbnails = false;
  final held = <Completer<void>>[];
  var peakHeld = 0;
  late AccountSession session;

  Finder tile(int n) => find.byKey(
    ValueKey('photos-library-item-${_id(n)}'),
    skipOffstage: false,
  );
  Finder get scrollable => find
      .descendant(
        of: find.byType(CustomScrollView, skipOffstage: false),
        matching: verticalScrollable,
        skipOffstage: false,
      )
      .first;
  Finder get image => find.descendant(
    of: find.byType(PhotosLibraryStillPreview),
    matching: find.byType(Image),
  );
  double get pixels =>
      tester.state<ScrollableState>(scrollable).position.pixels;
  Rect get viewport =>
      tester.getRect(find.byType(CustomScrollView, skipOffstage: false));

  static Future<_Rig> open(
    WidgetTester tester, {
    int at = 4,
    bool revoked = false,
    int? secondDayFrom,
  }) async {
    platform(TargetPlatform.android);
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    final rig = _Rig(tester)..secondDayFrom = secondDayFrom;
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-return-test'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    // A 401 is typed as unauthenticated only once the token endpoint confirms
    // the revocation, as in the grid-401 tests of the signed-in preview file.
    final tokenClient = revoked
        ? http_testing.MockClient((_) async {
            rig.events.add('refresh:invalid_grant');
            return http.Response(
              jsonEncode({'error': 'invalid_grant'}),
              400,
              headers: const {'content-type': 'application/json'},
            );
          })
        : null;
    if (tokenClient != null) addTearDown(tokenClient.close);
    rig.session = await librarySession(
      tester,
      locks,
      account: 'return',
      tokenClient: tokenClient,
    );
    await tester.pumpWidget(rig._app());
    await settle(tester, done: () => rig.tile(at).evaluate().isNotEmpty);
    return rig;
  }

  http.Response _problem(String type, int status, {int? retryAfter}) =>
      http.Response(
        jsonEncode({'type': type, 'title': 'Synthetic', 'status': status}),
        status,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': ?retryAfter?.toString(),
        },
      );

  /// The grid's thumbnail client over a synthetic server: a typed 403 for a
  /// denied asset, a held answer while [holdThumbnails], a photo otherwise.
  late final _grid = OwnerAlbumContentsClient(
    session: session,
    httpClient: http_testing.MockClient((request) async {
      final id = request.url.pathSegments.reversed.elementAt(2);
      fetched.add(id);
      events.add('start:$id');
      if (retryLater.contains(id)) {
        events.add('done:$id:503');
        retryDeliveredAt = clock;
        return _problem('urn:stube:problem:unavailable', 503, retryAfter: 30);
      }
      if (unauthorized.contains(id)) {
        events.add('done:$id:401');
        at401 = (inFlight: thumbnails.single.inFlight, fetched: [...fetched]);
        return _problem('urn:stube:problem:unauthenticated', 401);
      }
      if (denied.contains(id)) {
        return http.Response(
          jsonEncode({'type': _forbidden, 'title': 'Synthetic', 'status': 403}),
          403,
          headers: const {'content-type': 'application/problem+json'},
        );
      }
      if (holdThumbnails) {
        final pending = Completer<void>();
        held.add(pending);
        final open = held.where((c) => !c.isCompleted).length;
        if (open > peakHeld) peakHeld = open;
        await pending.future;
      }
      events.add('done:$id:200');
      return http.Response.bytes(_png, 200);
    }),
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
  );

  PhotosThumbnailFetch get _fetch =>
      ({
        required assetId,
        required thumbV,
        required transfer,
        required canSendRequest,
      }) {
        // The loader's own decision to start one, before the transport sees it.
        events.add('ask:${assetId.split(':').last}');
        return _grid.getAssetThumbnail(
          assetId: assetId,
          variant: 'thumb',
          version: thumbV,
          transfer: transfer,
          canSendRequest: canSendRequest,
        );
      };

  final _screenKey = GlobalKey();

  /// How the screen sits in the tree: as it is, one level deeper (a reparent
  /// that keeps its state), or gone.
  final placement = ValueNotifier<String>('home');

  Widget _app() => MaterialApp(
    theme: StubeTheme.light(),
    home: ValueListenableBuilder<String>(
      valueListenable: placement,
      builder: (_, at, _) => Scaffold(
        body: switch (at) {
          'deeper' => Padding(padding: EdgeInsets.zero, child: _screen()),
          'tabs' => _tabs(),
          'hub' => _hub(),
          'gone' => const SizedBox.shrink(),
          _ => _screen(),
        },
      ),
    ),
  );

  /// Whether the Library is the destination shown, when it sits in 'tabs'.
  final shown = ValueNotifier<bool>(true);
  final otherFocus = FocusNode(debugLabel: 'other destination');

  /// Hub's own scaffold, which has no [PhotosLibraryVisibility].
  Widget _hub() => ValueListenableBuilder<bool>(
    valueListenable: shown,
    builder: (_, visible, _) => StubeScaffold(
      current: visible ? 0 : 1,
      onSelected: (_) {},
      destinations: [
        StubeDestination(
          label: 'Photos',
          icon: 'photos',
          keepAlive: true,
          page: _screen(),
        ),
        StubeDestination(
          label: 'Other',
          icon: 'folder',
          page: Focus(
            focusNode: otherFocus,
            child: const Text('Other destination'),
          ),
        ),
      ],
    ),
  );

  Widget _tabs() => ValueListenableBuilder<bool>(
    valueListenable: shown,
    builder: (_, visible, _) => IndexedStack(
      sizing: StackFit.expand,
      index: visible ? 0 : 1,
      children: [
        PhotosLibraryVisibility(
          visible: visible,
          visibility: shown,
          child: _screen(),
        ),
        Focus(focusNode: otherFocus, child: const Text('Other destination')),
      ],
    ),
  );

  Widget _screen() => PhotosLibraryScreen(
    key: _screenKey,
    session: session,
    stillPreviewDriver: driver,
    refreshRequest: refreshRequest,
    now: () => clock,
    isSessionActive: (_) => true,
    createLoader: (_) {
      final loader = PhotosLibraryMonthLoader(
        readBuckets: () async {
          bucketReads++;
          return PhotosTimelineBucketList.fromJson({
            'buckets': [
              {'count': count, 'etag': 'e', 'key': _april},
            ],
          });
        },
        readMonth: (_) async {
          monthReads++;
          return PhotosTimelineBucketContents.fromJson({
            'items': [
              for (var n = 0; n < count; n++)
                _item(
                  n,
                  day: n >= (secondDayFrom ?? count)
                      ? '2026-04-03'
                      : '2026-04-05',
                ),
            ],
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
        fetch: _fetch,
        now: () => clock,
      );
      thumbnails.add(loader);
      return loader;
    },
    createPreviewClient: ({required session, required isCurrent}) => client,
  );

  /// Scrolls tile [n] fully into view, so a later open leaves the offset alone.
  Future<void> reveal(int n) async {
    await tester.ensureVisible(tile(n));
    await settle(tester, done: () => true);
  }

  /// Opens tile [n] by tap, the way a pointer does, so no tile has focus. A tile
  /// already in view is left where it is.
  Future<void> openStill(int n) async {
    final rect = tester.getRect(tile(n));
    final inView =
        viewport.contains(rect.topLeft) &&
        viewport.contains(rect.bottomRight - const Offset(1, 0));
    if (!inView) await reveal(n);
    await tester.tap(tile(n));
    final before = client.requests.length;
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  /// Moves [steps] stills through the viewer's own path.
  Future<void> move(PhotosLibraryStillDirection direction, int steps) async {
    for (var i = 0; i < steps; i++) {
      expect(driver.debugMoveStillPreview(direction), isTrue);
      await tester.pump();
    }
    await settle(tester, done: () => true);
  }

  /// Taps Back and pushes a dialog before the frame that runs the deferred
  /// return, so a newer route covers the Library when that pass looks.
  Future<FocusNode> backUnderDialog() async {
    final dialogFocus = FocusNode(debugLabel: 'dialog');
    addTearDown(dialogFocus.dispose);
    final library = tester.element(
      find.byType(PhotosLibraryScreen, skipOffstage: false),
    );
    await tester.tap(find.byTooltip('Back to Library'));
    unawaited(
      showDialog<void>(
        context: library,
        builder: (_) => AlertDialog(
          content: Focus(
            focusNode: dialogFocus,
            autofocus: true,
            child: const Text('Synthetic dialog'),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    return dialogFocus;
  }

  /// Taps Back and, in the frame that runs the deferred return, asks for a
  /// refresh, so the accepted month is no longer the one the viewer opened.
  Future<void> backThenRefresh() async {
    await tester.tap(find.byTooltip('Back to Library'));
    refreshRequest++;
    await tester.pumpWidget(_app());
    await tester.pump(const Duration(milliseconds: 400));
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    await settle(tester, done: () => true);
  }

  /// The first built tile that is cut off at the bottom edge by at least 20dp
  /// with at least 20dp showing, or -1.
  int get clippedTile {
    for (var n = 0; n < count; n++) {
      if (tile(n).evaluate().isEmpty) continue;
      final rect = tester.getRect(tile(n));
      if (rect.top < viewport.bottom - 20 &&
          rect.bottom > viewport.bottom + 20) {
        return n;
      }
    }
    return -1;
  }

  Future<void> scrollToAClippedTile() async {
    for (var i = 0; i < 4 && clippedTile < 0; i++) {
      await tester.drag(scrollable, const Offset(0, -37));
      await settle(tester, done: () => true);
    }
  }

  /// Opens [n] by tapping its visible part, without moving the grid.
  Future<void> tapOpen(int n) async {
    final rect = tester.getRect(tile(n));
    final before = client.requests.length;
    await tester.tapAt(
      Offset(
        rect.center.dx,
        (rect.top + min(rect.bottom, viewport.bottom)) / 2,
      ),
    );
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  /// Demands [n]'s thumbnail through the screen's own loader, under the
  /// accepted month and generation its tiles use.
  Future<void> demandOnGrid(int n) async {
    final grid = tester.widget<PhotosLibraryTimelineThumbnails>(
      find.byType(PhotosLibraryTimelineThumbnails, skipOffstage: false),
    );
    final item = PhotosTimelineBucketItem.fromJson(_item(n));
    final loader = thumbnails.last;
    loader.demand(
      item,
      scope: grid.scopeOf!(item),
      ownerGeneration: grid.ownerGeneration,
    );
    await settle(tester, done: () => loader.inFlight == 0);
    expect(fetched, contains(_local(n)));
  }

  /// Puts keyboard focus on tile [n] and returns whether it took it.
  Future<bool> focusTile(int n) async {
    final inner = find
        .descendant(
          of: tile(n),
          matching: find.byType(StubeMediaTile, skipOffstage: false),
          skipOffstage: false,
        )
        .first;
    Focus.of(tester.element(inner)).requestFocus();
    await tester.pump();
    return focusedIn(tile(n));
  }

  /// Focuses a viewer control by key, then presses [key].
  Future<void> pressOn(String control, LogicalKeyboardKey key) async {
    final inner = find
        .descendant(
          of: find.byKey(ValueKey(control)),
          matching: find.byWidgetPredicate(
            (w) => w is Icon || w is StubeIcon || w is Text,
          ),
        )
        .first;
    Focus.of(tester.element(inner)).requestFocus();
    await tester.pump();
    final before = client.requests.length;
    await tester.sendKeyEvent(key);
    await tester.pump();
    await settle(tester, done: () => client.requests.length == before + 1);
  }

  String? get primaryLabel => FocusManager.instance.primaryFocus?.debugLabel;

  Future<void> back() async {
    await tester.tap(find.byTooltip('Back to Library'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
  }

  /// Whether primary focus sits on [finder]'s element or inside it.
  bool focusedIn(Finder finder) {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return false;
    final target = finder.evaluate().single;
    var found = identical(context, target);
    context.visitAncestorElements((element) {
      found = found || identical(element, target);
      return !found;
    });
    return found;
  }

  /// Asks the Library for a refresh, which retires an open viewer on its own
  /// and leaves every tile that the new month still holds in the grid.
  Future<void> refresh() async {
    refreshRequest++;
    await tester.pumpWidget(_app());
    await settle(tester, done: () => true);
  }

  /// Denies [n] through the production grid path: a typed 403 thumbnail.
  Future<void> denyOnGrid(int n) async {
    final month = loaders.last;
    final accepted = month.captureAcceptedMonth(_april)!;
    final item = PhotosTimelineBucketItem.fromJson(_item(n));
    denied.add(_local(n));
    final loader = thumbnails.last;
    loader.reset(accountKey: session.record.accountId, fetch: _fetch);
    for (var g = 1; g <= 4 && month.containsAcceptedItem(accepted, item); g++) {
      loader.demand(item, scope: accepted, ownerGeneration: g);
      await settle(tester, done: () => loader.inFlight == 0);
    }
    expect(month.containsAcceptedItem(accepted, item), isFalse);
  }
}

void main() {
  testWidgets('back_after_resize_reveals_source', (tester) async {
    final rig = await _Rig.open(tester);
    await rig.openStill(12);
    final reads = (rig.bucketReads, rig.monthReads);
    tester.view.physicalSize = const Size(390, 480);
    await tester.pump();
    await rig.back();
    final source = rig.tile(12);
    expect(tester.getRect(source).bottom, closeTo(rig.viewport.bottom, 1));
    expect(rig.focusedIn(source), isTrue);
    expect((rig.bucketReads, rig.monthReads), reads);
  });

  group('beside the grid', () {
    const wide = Size(1200, 800);
    final viewer = find.byType(PhotosLibraryStillPreview);
    final close = find.byTooltip('Close photo');

    Future<void> resize(_Rig rig, Size size) async {
      rig.tester.view.physicalSize = size;
      for (var i = 0; i < 4; i++) {
        await rig.tester.pump();
      }
    }

    Future<_Rig> openWide(WidgetTester tester, int n) async {
      final rig = await _Rig.open(tester);
      await resize(rig, wide);
      await rig.openStill(n);
      return rig;
    }

    testWidgets('a_wide_library_shows_the_photo_beside_the_grid', (
      tester,
    ) async {
      final rig = await openWide(tester, 4);
      expect(
        tester.getRect(viewer).left,
        closeTo(tester.getRect(rig.scrollable).right, 1),
      );
      expect(tester.getRect(viewer).right, wide.width);

      await rig.openStill(1);
      expect(viewer, findsOneWidget);
      expect(rig.client.requests, [_id(4), _id(1)]);

      await tester.tap(close);
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(tester.getRect(rig.scrollable).width, wide.width);
      expect(rig.focusedIn(rig.tile(1)), isTrue);
    });

    testWidgets('photos_resize_keeps_selection_asset_and_zoom', (tester) async {
      final rig = await openWide(tester, 4);
      await tester.tap(find.text('Select'));
      await tester.pump();
      await tester.tap(rig.tile(1));
      await tester.pump();
      expect(find.text('1 selected'), findsOneWidget);
      await tester.runAsync(
        () => precacheImage(
          tester.widget<Image>(rig.image.first).image,
          tester.element(rig.image.first),
        ),
      );
      await tester.pump();
      final center = tester.getCenter(rig.image.first);
      await tester.tapAt(center);
      await tester.pump(const Duration(milliseconds: 60));
      await tester.tapAt(center);
      await tester.pump(const Duration(milliseconds: 400));
      final reset = find.byKey(const ValueKey('photos-library-still-reset'));
      expect(reset, findsOneWidget);
      final state = tester.state(viewer);

      await resize(rig, const Size(390, 844));
      expect(tester.state(viewer), same(state));
      expect(tester.getRect(viewer).width, 390);
      expect(find.byTooltip('Back to Library'), findsOneWidget);
      expect(reset, findsOneWidget);

      await resize(rig, wide);
      expect(tester.state(viewer), same(state));
      expect(tester.getRect(viewer).left, greaterThan(0));
      expect(reset, findsOneWidget);
      expect(find.text('1 selected'), findsOneWidget);
      expect(rig.client.requests, [_id(4)], reason: 'nothing is read again');

      await resize(rig, const Size(390, 844));
      await rig.back();
      expect(viewer, findsNothing);
      expect(find.text('1 selected'), findsOneWidget);
    });

    testWidgets('the_photo_gets_a_page_when_both_do_not_fit', (tester) async {
      final rig = await _Rig.open(tester);
      await resize(rig, const Size(899, 800));
      await rig.openStill(4);
      expect(tester.getRect(viewer).width, 899);
      await resize(rig, const Size(900, 800));
      expect(tester.getRect(viewer).width, closeTo(600, 1));
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await resize(rig, const Size(901, 800));
      expect(tester.getRect(viewer).width, 901);
    });

    testWidgets('escape_from_the_grid_closes_the_photo_before_the_selection', (
      tester,
    ) async {
      final rig = await openWide(tester, 4);
      await tester.tap(find.text('Select'));
      await tester.pump();
      expect(await rig.focusTile(1), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(viewer, findsNothing);
      expect(find.text('0 selected'), findsOneWidget);
    });

    testWidgets('escape_closes_photo_info_before_the_photo', (tester) async {
      await openWide(tester, 4);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await tester.pump();
      await tester.tap(find.byTooltip('Photo info'));
      await tester.pump();
      expect(find.text('Photo info'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect(find.text('Photo info'), findsNothing);
      expect(viewer, findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(viewer, findsNothing);
    });

    testWidgets('the_grid_follows_the_photo_beside_it', (tester) async {
      final rig = await openWide(tester, 4);
      bool inView(int n) {
        if (rig.tile(n).evaluate().isEmpty) return false;
        final rect = tester.getRect(rig.tile(n));
        return rect.top >= rig.viewport.top - 1 &&
            rect.bottom <= rig.viewport.bottom + 1;
      }

      final focus = FocusManager.instance.primaryFocus;
      await rig.move(PhotosLibraryStillDirection.last, 1);
      expect(inView(59), isTrue);
      await rig.move(PhotosLibraryStillDirection.first, 1);
      expect(inView(0), isTrue);
      expect(FocusManager.instance.primaryFocus, focus);
    });

    testWidgets('the_opened_photo_stays_in_view_in_the_narrower_grid', (
      tester,
    ) async {
      final rig = await _Rig.open(tester);
      await resize(rig, wide);
      await rig.openStill(24);
      final rect = tester.getRect(rig.tile(24));
      expect(rect.top, greaterThanOrEqualTo(rig.viewport.top - 1));
      expect(rect.bottom, lessThanOrEqualTo(rig.viewport.bottom + 1));
    });

    testWidgets('larger_text_alone_moves_the_photo_to_a_page', (tester) async {
      await openWide(tester, 4);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      await tester.pump();
      await tester.pump();
      expect(tester.getRect(viewer).width, wide.width);
      tester.platformDispatcher.textScaleFactorTestValue = 1;
      await tester.pump();
      await tester.pump();
      expect(tester.getRect(viewer).width, lessThan(wide.width));
    });

    testWidgets('a_photo_that_ends_while_it_moves_still_closes', (
      tester,
    ) async {
      final rig = await openWide(tester, 4);
      for (final size in [const Size(390, 844), wide]) {
        if (viewer.evaluate().isEmpty) await rig.openStill(4);
        // The viewer is not rebuilt yet when its denial asks to close it.
        final close = tester.widget<PhotosLibraryStillPreview>(viewer).onClose!;
        tester.view.physicalSize = size;
        close();
        await settle(tester, done: () => viewer.evaluate().isEmpty);
        expect(viewer, findsNothing);
        expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      }
    });

    for (final (from, to) in const [
      (wide, Size(390, 844)),
      (Size(390, 844), wide),
    ]) {
      testWidgets('a_photo_denied_while_it_moves_leaves_the_grid: $to', (
        tester,
      ) async {
        final rig = await _Rig.open(tester);
        final answer = rig.client.answer = Completer();
        await resize(rig, wide);
        await rig.openStill(4);
        await tester.tap(find.text('Select'));
        await tester.pump();
        await tester.tap(rig.tile(4));
        await tester.pump();
        expect(find.text('1 selected'), findsOneWidget);
        await resize(rig, from);
        expect(viewer, findsOneWidget);

        tester.view.physicalSize = to;
        answer.completeError(
          const StubeProblem(type: _forbidden, title: 'Synthetic', status: 403),
        );
        await settle(tester, done: () => viewer.evaluate().isEmpty);
        await resize(rig, to);
        expect(viewer, findsNothing);
        expect(rig.tile(4), findsNothing);
        expect(rig.tile(5), findsOneWidget);
        expect(find.text('1 selected'), findsNothing);
      });
    }

    Future<_Rig> openHidden(WidgetTester tester, String host) async {
      final rig = await _Rig.open(tester);
      addTearDown(rig.otherFocus.dispose);
      rig.placement.value = host;
      await resize(rig, wide);
      await settle(tester, done: () => rig.tile(4).evaluate().isNotEmpty);
      await rig.openStill(4);
      rig.shown.value = false;
      await tester.pump();
      rig.otherFocus.requestFocus();
      await tester.pump();
      return rig;
    }

    for (final host in ['tabs', 'hub']) {
      testWidgets(
        'a_hidden_photo_becomes_a_page_only_with_its_library: $host',
        (tester) async {
          final rig = await openHidden(tester, host);
          await resize(rig, const Size(390, 844));
          expect(find.text('Other destination'), findsOneWidget);
          expect(viewer, findsNothing);
          rig.shown.value = true;
          await resize(rig, const Size(390, 844));
          expect(tester.getRect(viewer).width, 390);
          expect(find.byTooltip('Back to Library'), findsOneWidget);
        },
      );

      testWidgets('a_hidden_photo_leaves_system_back_alone: $host', (
        tester,
      ) async {
        final rig = await openHidden(tester, host);
        final route = ModalRoute.of(
          tester.element(find.text('Other destination')),
        )!;
        expect(route.popDisposition, isNot(RoutePopDisposition.doNotPop));
        rig.shown.value = true;
        await tester.pump();
        expect(route.popDisposition, RoutePopDisposition.doNotPop);
      });
    }

    testWidgets('a_hidden_photo_that_ends_leaves_focus_alone', (tester) async {
      final rig = await openHidden(tester, 'hub');
      rig.loaders.last.removeAcceptedItem(
        rig.loaders.last.captureAcceptedMonth(_april)!,
        PhotosTimelineBucketItem.fromJson(_item(4)),
      );
      await settle(tester, done: () => true);
      expect(
        find.byType(PhotosLibraryStillPreview, skipOffstage: false),
        findsNothing,
      );
      expect(rig.otherFocus.hasPrimaryFocus, isTrue);
    });

    testWidgets('escape_closes_the_photo_beside_the_grid', (tester) async {
      await openWide(tester, 4);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(viewer, findsNothing);
    });

    testWidgets('photos_resize_drops_asset_after_access_loss', (tester) async {
      final rig = await openWide(tester, 4);
      await rig.denyOnGrid(4);
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(viewer, findsNothing);
      await resize(rig, const Size(390, 844));
      expect(viewer, findsNothing);
      await resize(rig, wide);
      expect(viewer, findsNothing);
      expect(rig.tile(4), findsNothing);
      expect(tester.getRect(rig.scrollable).width, wide.width);
    });

    testWidgets('system_back_closes_the_photo_before_the_selection', (
      tester,
    ) async {
      final rig = await openWide(tester, 4);
      await tester.tap(find.text('Select'));
      await tester.pump();
      await tester.tap(rig.tile(1));
      await tester.pump();

      await tester.binding.handlePopRoute();
      await settle(tester, done: () => viewer.evaluate().isEmpty);
      expect(viewer, findsNothing);
      expect(find.text('1 selected'), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(find.text('1 selected'), findsNothing);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    });
  });

  testWidgets('system_back_closes_photo_info_after_moving_to_the_next_photo', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    await rig.openStill(4);
    // The Library is covered only once the page has come in.
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    await rig.move(PhotosLibraryStillDirection.next, 1);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await tester.pump();
    await tester.tap(find.byTooltip('Photo info'));
    await tester.pump();
    expect(find.text('Photo info'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(find.text('Photo info'), findsNothing);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  });

  testWidgets('back_after_resize_keeps_visible_source', (tester) async {
    final rig = await _Rig.open(tester);
    await tester.drag(rig.scrollable, const Offset(0, -250));
    await settle(tester, done: () => true);
    await rig.openStill(12);
    expect(rig.pixels, greaterThan(0));
    tester.view.physicalSize = const Size(430, 800);
    await tester.pump();
    // The list keeps its top photo through the resize; Back adds nothing.
    final offset = rig.pixels;
    await rig.back();
    expect(rig.pixels, offset);
    expect(rig.focusedIn(rig.tile(12)), isTrue);
  });

  testWidgets('back_after_resize_skips_denied_source', (tester) async {
    final rig = await _Rig.open(tester);
    await rig.openStill(12);
    tester.view.physicalSize = const Size(1024, 600);
    await tester.pump();
    await rig.denyOnGrid(12);
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(_tileKeyOf(FocusManager.instance.primaryFocus), isNull);
    expect(rig.pixels, 0);
  });

  testWidgets(
    'photos_library_still_back_without_navigation_restores_exact_offset_and_source_focus',
    (tester) async {
      final rig = await _Rig.open(tester);
      await tester.drag(rig.scrollable, const Offset(0, -377.5));
      await rig.reveal(21);
      final offset = rig.pixels;
      expect(offset, greaterThan(0));
      final source = rig.tile(21);
      final at = tester.getTopLeft(source);
      final bucketReads = rig.bucketReads;
      final monthReads = rig.monthReads;
      await rig.openStill(21);
      expect(rig.focusedIn(source), isFalse, reason: 'a tap focuses no tile');
      await rig.back();
      expect(rig.pixels, offset, reason: 'the exact live offset');
      expect(tester.getTopLeft(source), at);
      expect(rig.focusedIn(source), isTrue, reason: 'the source tile');
      expect([rig.bucketReads, rig.monthReads], [bucketReads, monthReads]);
    },
  );

  testWidgets(
    'photos_library_still_back_after_zoom_without_navigation_restores_exact_offset',
    (tester) async {
      final rig = await _Rig.open(tester);
      await tester.drag(rig.scrollable, const Offset(0, -377.5));
      await rig.reveal(21);
      final offset = rig.pixels;
      await rig.openStill(21);
      await tester.pump();
      await tester.runAsync(
        () => precacheImage(
          tester.widget<Image>(rig.image).image,
          tester.element(rig.image),
        ),
      );
      await tester.pump();
      final center = tester.getCenter(rig.image);
      await tester.tapAt(center);
      await tester.pump(const Duration(milliseconds: 60));
      await tester.tapAt(center);
      await tester.pump(const Duration(milliseconds: 400));
      expect(
        find.byKey(const ValueKey('photos-library-still-reset')),
        findsOneWidget,
        reason: 'the viewer is zoomed',
      );
      await rig.back();
      expect(rig.pixels, offset);
      expect(rig.focusedIn(rig.tile(21)), isTrue);
    },
  );

  testWidgets(
    'photos_library_still_back_after_navigation_keeps_offset_when_tile_visible',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.reveal(4);
      await tester.drag(rig.scrollable, const Offset(0, 90));
      await settle(tester, done: () => true);
      final offset = rig.pixels;
      final row = tester.getRect(rig.tile(5));
      expect(row.top, greaterThan(rig.viewport.top + 40), reason: 'mid-view');
      expect(
        rig.viewport.contains(row.bottomRight - const Offset(1, 0)),
        isTrue,
      );
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 1);
      await rig.back();
      expect(rig.pixels, offset, reason: 'the offset is kept');
      expect(rig.focusedIn(rig.tile(5)), isTrue);
      expect(rig.focusedIn(rig.tile(4)), isFalse);
    },
  );

  testWidgets('photos_library_still_back_reveals_nearest_edge_within_1dp', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    await rig.openStill(4);
    await rig.move(PhotosLibraryStillDirection.next, 40);
    expect(rig.tile(44), findsNothing, reason: 'the last-viewed tile is far');
    await rig.back();
    final below = tester.getRect(rig.tile(44));
    expect(
      below.bottom,
      closeTo(rig.viewport.bottom, 1),
      reason: 'nearest edge',
    );
    expect(below.top, greaterThanOrEqualTo(rig.viewport.top));
    expect(rig.focusedIn(rig.tile(44)), isTrue);

    await rig.openStill(44);
    await rig.move(PhotosLibraryStillDirection.previous, 40);
    await rig.back();
    final above = tester.getRect(rig.tile(4));
    expect(above.top, closeTo(rig.viewport.top, 1), reason: 'nearest edge');
    expect(above.bottom, lessThanOrEqualTo(rig.viewport.bottom));
    expect(rig.focusedIn(rig.tile(4)), isTrue);
  });

  testWidgets(
    'photos_library_still_back_reveal_stops_after_two_layout_passes_and_falls_back',
    (tester) async {
      await tester.pumpWidget(const SizedBox());
      final back = PhotosLibraryTileReturn();
      final item = PhotosTimelineBucketItem.fromJson(_item(7));
      final key = PhotosLibraryTileReturn.keyOf(item);
      final node = FocusNode();
      addTearDown(node.dispose);
      back.nodes[key] = node;
      var looks = 0;
      var jumps = 0;
      back.scrollTo = (_, {required jump}) {
        looks++;
        if (jump) jumps++;
        return false;
      };
      bool? shown;
      unawaited(back.show(item, valid: () => true).then((v) => shown = v));
      for (var i = 0; i < 4; i++) {
        await tester.pump();
      }
      expect(shown, isFalse, reason: 'never visible: the caller falls back');
      expect([jumps, looks], [2, 3], reason: 'two passes, then one look');
      expect(node.hasPrimaryFocus, isFalse);

      var cancelledLooks = 0;
      back.scrollTo = (_, {required jump}) {
        cancelledLooks++;
        return true;
      };
      var live = true;
      shown = null;
      unawaited(back.show(item, valid: () => live).then((v) => shown = v));
      live = false;
      await tester.pump();
      await tester.pump();
      expect(shown, isNotNull, reason: 'the second call has finished');
      expect(shown, isFalse, reason: 'an invalidated target is cancelled');
      expect(cancelledLooks, 0, reason: 'no scroll for a cancelled return');
      expect(node.hasPrimaryFocus, isFalse);
    },
  );

  testWidgets(
    'photos_library_still_back_after_navigation_focuses_last_viewed_tile',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 2);
      await rig.move(PhotosLibraryStillDirection.previous, 1);
      await rig.back();
      expect(rig.focusedIn(rig.tile(5)), isTrue, reason: 'the shown still');
      for (final other in [4, 6]) {
        expect(rig.focusedIn(rig.tile(other)), isFalse);
      }
    },
  );

  testWidgets('photos_library_still_back_makes_no_bucket_request', (
    tester,
  ) async {
    final rig = await _Rig.open(tester);
    final reads = [rig.bucketReads, rig.monthReads];
    await rig.openStill(4);
    await rig.back();
    await rig.openStill(4);
    await rig.move(PhotosLibraryStillDirection.next, 40);
    await rig.back();
    expect([rig.bucketReads, rig.monthReads], reads);
    expect(rig.loaders, hasLength(1), reason: 'month data is retained');
  });

  for (final unauthenticated in [false, true]) {
    testWidgets('photos_library_still_back_reveal_requests_every_newly_visible_eligible_uncached_thumbnail_and_reloads_nothing'
        '${unauthenticated ? '_and_stops_at_a_401' : ''}', (tester) async {
      final rig = await _Rig.open(tester, revoked: unauthenticated);
      await settle(tester, done: () => rig.thumbnails.single.inFlight == 0);
      final before = [...rig.fetched];
      expect(before, isNotEmpty);
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 40);
      rig.holdThumbnails = true;
      (unauthenticated ? rig.unauthorized : rig.retryLater).add(_local(38));
      await rig.back();
      await tester.pump(const Duration(milliseconds: 100));
      final eligible = [
        for (var n = 0; n < rig.count; n++)
          if (rig.tile(n).evaluate().isNotEmpty &&
              rig.viewport.overlaps(tester.getRect(rig.tile(n))) &&
              !before.contains(_local(n)))
            _local(n),
      ];
      expect(rig.peakHeld, lessThanOrEqualTo(6), reason: 'six in flight');
      final signIn = find.text('Sign in again to view your library.');
      final target = _local(38);
      bool happened(String event) => rig.events.contains(event);
      // Releasing the held answers one at a time lets the queue reach the
      // tile that is answered with a 401.
      for (var i = 0; i < 200; i++) {
        final pending = rig.held.where((c) => !c.isCompleted);
        if (unauthenticated && happened('done:$target:401')) break;
        if (pending.isEmpty && !unauthenticated) break;
        if (pending.isNotEmpty) pending.first.complete();
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }
      if (unauthenticated) {
        final trace = rig.events.join(' ');
        expect(happened('start:$target'), isTrue, reason: 'started: $trace');
        expect(happened('done:$target:401'), isTrue, reason: 'delivered');
        await settle(tester, done: () => happened('refresh:invalid_grant'));
        expect(happened('refresh:invalid_grant'), isTrue, reason: 'revoked');
        expect(
          rig.events.indexOf('refresh:invalid_grant'),
          greaterThan(rig.events.indexOf('done:$target:401')),
          reason: 'the refresh follows the 401',
        );
        await settle(tester, done: () => signIn.evaluate().isNotEmpty);
        expect(
          signIn,
          findsOneWidget,
          reason:
              'the 401 asks to sign in; events: ${rig.events.join(' ')}; '
              'inFlight=${rig.thumbnails.single.inFlight} '
              'texts=${tester.widgetList<Text>(find.byType(Text)).map((t) => t.data).whereType<String>().where((t) => t.contains('ign') || t.contains('Retry')).toList()}',
        );
        // The cap was full and eligible work was still queued behind it when
        // the 401 arrived, so "no start after it" has something to prove.
        final at = rig.at401!;
        expect(at.inFlight, 6, reason: 'at the cap when the 401 arrives');
        final queued = eligible.where((id) => !at.fetched.contains(id));
        expect(queued, isNotEmpty, reason: 'eligible tiles still queued');
        while (rig.held.any((c) => !c.isCompleted)) {
          rig.held.firstWhere((c) => !c.isCompleted).complete();
          await tester.pump(const Duration(milliseconds: 50));
        }
        await settle(tester, done: () => rig.thumbnails.single.inFlight == 0);
        await tester.pump(const Duration(seconds: 5));
        // Everything after the 401, from the notice to the last release.
        final suffix = rig.events.sublist(
          rig.events.indexOf('done:$target:401') + 1,
        );
        expect(suffix, contains('refresh:invalid_grant'));
        expect(
          suffix.where((e) => e.startsWith('start:') || e.startsWith('ask:')),
          isEmpty,
          reason: 'no thumbnail starts after the 401: ${suffix.join(' ')}',
        );
        expect(signIn, findsOneWidget, reason: 'still asking to sign in');
        expect(rig.peakHeld, lessThanOrEqualTo(6), reason: 'six in flight');
        return;
      }
      await tester.pump(const Duration(milliseconds: 100));
      final visible = [
        for (var n = 0; n < rig.count; n++)
          if (rig.tile(n).evaluate().isNotEmpty &&
              rig.viewport.overlaps(tester.getRect(rig.tile(n))))
            _local(n),
      ];
      final fresh = rig.fetched.skip(before.length).toList();
      expect(visible, isNotEmpty);
      expect(fresh.toSet(), containsAll(visible), reason: 'row-mates too');
      expect(
        fresh.toSet().intersection(before.toSet()),
        isEmpty,
        reason: 'nothing retained reloads',
      );
      expect(rig.fetched.toSet(), hasLength(rig.fetched.length));

      final retry = find.widgetWithText(FilledButton, 'Retry');
      int tries() => rig.fetched.where((id) => id == _local(38)).length;
      expect(retry, findsOneWidget, reason: 'the throttled tile only');
      expect(tester.widget<FilledButton>(retry).onPressed, isNull);
      final t0 = rig.retryDeliveredAt!;
      final grid = tester.widget<PhotosLibraryTimelineThumbnails>(
        find.byType(PhotosLibraryTimelineThumbnails, skipOffstage: false),
      );
      final throttled = PhotosTimelineBucketItem.fromJson(_item(38));
      final failure = rig.thumbnails.single.failureFor(
        throttled,
        scope: grid.scopeOf!(throttled),
        ownerGeneration: grid.ownerGeneration,
      );
      expect(
        (failure! as PhotosThumbnailRetryable).retryAt,
        t0.add(const Duration(seconds: 30)),
        reason: 'the loader honours Retry-After: 30 from delivery',
      );
      // 29 s on the injected clock: the fake pump moves the retry timer, the
      // clock says the deadline is still ahead.
      rig.clock = t0.add(const Duration(seconds: 29));
      await tester.pump(const Duration(seconds: 31));
      expect(retry, findsOneWidget);
      expect(
        tester.widget<FilledButton>(retry).onPressed,
        isNull,
        reason: 'disabled at +29 s',
      );
      await tester.tap(retry, warnIfMissed: false);
      await tester.pump(const Duration(seconds: 1));
      expect(tries(), 1, reason: 'not requested again before its deadline');
      rig.retryLater.clear();
      rig.holdThumbnails = false;
      rig.clock = t0.add(const Duration(seconds: 30));
      await tester.pump(const Duration(seconds: 31));
      expect(
        tester.widget<FilledButton>(retry).onPressed,
        isNotNull,
        reason: 'available at +30 s',
      );
      await tester.tap(retry);
      await settle(tester, done: () => tries() == 2);
      expect(tries(), 2, reason: 'requested once after the deadline');
      await settle(tester, done: () => retry.evaluate().isEmpty);
      expect(retry, findsNothing);
      expect(
        find.descendant(
          of: rig.tile(38),
          matching: find.byType(Image),
          skipOffstage: false,
        ),
        findsOneWidget,
        reason: 'the retried thumbnail shows',
      );
    });
  }

  testWidgets(
    'photos_library_still_back_after_swipe_only_move_targets_current_tile',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.openStill(4);
      await tester.fling(
        find.byType(PhotosLibraryStillPreview),
        const Offset(-300, 0),
        1200,
      );
      await settle(tester, done: () => rig.client.requests.length == 2);
      expect(rig.client.requests.last, _id(5), reason: 'the swipe moved');
      await rig.back();
      expect(rig.focusedIn(rig.tile(5)), isTrue);
      expect(rig.focusedIn(rig.tile(4)), isFalse);
    },
  );

  testWidgets(
    'photos_library_still_back_after_sibling_denied_externally_targets_current_tile',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 1);
      await rig.denyOnGrid(4);
      await tester.pump();
      expect(rig.tile(4), findsNothing, reason: 'the quarantined tile is gone');
      await rig.back();
      expect(rig.focusedIn(rig.tile(5)), isTrue, reason: 'never a sibling');
      for (final sibling in [3, 6]) {
        expect(rig.focusedIn(rig.tile(sibling)), isFalse);
      }
    },
  );

  for (final cause in ['quarantine', 'refresh']) {
    testWidgets('photos_library_still_auto_dismissal_after_navigation_never_uses_back_last_viewed_logic'
        '${cause == 'quarantine' ? '' : '_by_$cause'}', (tester) async {
      final semantics = tester.ensureSemantics();
      final rig = await _Rig.open(tester);
      await rig.reveal(4);
      final offset = rig.pixels;
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 40);
      // Judged when focus moves, so a tile that holds it for one frame and
      // then unmounts still leaves its trace.
      final tileFocus = <String>[];
      void log() {
        final tile = _tileKeyOf(FocusManager.instance.primaryFocus);
        if (tile != null) tileFocus.add(tile);
      }

      FocusManager.instance.addListener(log);
      addTearDown(() => FocusManager.instance.removeListener(log));
      if (cause == 'quarantine') {
        await rig.denyOnGrid(44);
      } else {
        await rig.refresh();
      }
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(rig.tile(44), findsNothing, reason: 'the far tile never mounts');
      expect(
        rig.pixels,
        lessThanOrEqualTo(offset),
        reason:
            'only the month heading is revealed, never the last-viewed tile',
      );
      expect(tileFocus, isEmpty, reason: 'no tile ever takes focus');
      semantics.dispose();
    });
  }
  testWidgets(
    'photos_library_still_back_yields_to_a_newer_route_without_focus_or_scroll',
    (tester) async {
      final rig = await _Rig.open(tester);
      final offset = rig.pixels;
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 40);
      tester.takeAnnouncements();
      final dialogFocus = await rig.backUnderDialog();
      expect(find.text('Synthetic dialog'), findsOneWidget);
      expect(
        dialogFocus.hasPrimaryFocus,
        isTrue,
        reason: 'the dialog keeps it',
      );
      expect(rig.pixels, offset, reason: 'the grid is not scrolled under it');
      expect(rig.tile(44), findsNothing, reason: 'the far tile never mounts');
      expect(tester.takeAnnouncements(), isEmpty);

      Navigator.of(tester.element(find.text('Synthetic dialog'))).pop();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await settle(tester, done: () => true);
      expect(rig.pixels, offset, reason: 'nothing jumps once it is gone');
      expect(rig.tile(44), findsNothing);
      expect(rig.focusedIn(rig.tile(4)), isFalse);
      expect(tester.takeAnnouncements(), isEmpty);
    },
  );

  for (final placement in ['deeper', 'gone']) {
    testWidgets(
      'photos_library_still_back_then_screen_${placement == 'gone' ? 'removed' : 'reparented'}_'
      '${placement == 'gone' ? 'requests_nothing_and_throws_nothing' : 'keeps_its_state_and_returns_to_the_tile'}',
      (tester) async {
        final rig = await _Rig.open(tester);
        await rig.openStill(4);
        await rig.move(PhotosLibraryStillDirection.next, 40);
        tester.takeAnnouncements();
        await tester.tap(find.byTooltip('Back to Library'));
        rig.placement.value = placement;
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        for (var i = 0; i < 4; i++) {
          await tester.pump(const Duration(milliseconds: 16));
        }
        expect(tester.takeException(), isNull);
        expect(tester.takeAnnouncements(), isEmpty);
        if (placement == 'gone') {
          expect(
            find.byType(PhotosLibraryScreen, skipOffstage: false),
            findsNothing,
          );
          expect(rig.tile(44), findsNothing);
          expect(
            FocusManager.instance.primaryFocus?.context?.mounted ?? true,
            isTrue,
          );
        } else {
          // The screen kept its state through the move, so the return holds.
          expect(rig.focusedIn(rig.tile(44)), isTrue);
        }
      },
    );
  }

  testWidgets(
    'photos_library_tile_return_scroll_slot_follows_the_live_viewport',
    (tester) async {
      final tileReturn = PhotosLibraryTileReturn();
      final items = PhotosTimelineBucketContents.fromJson({
        'items': [for (var n = 0; n < 6; n++) _item(n)],
      }).items;
      final identity = ValueNotifier<int>(0);
      addTearDown(identity.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ValueListenableBuilder<int>(
            valueListenable: identity,
            builder: (_, value, _) => Scaffold(
              body: value < 0
                  ? const SizedBox.shrink()
                  : PhotosLibraryTimelineGrid(
                      key: ValueKey(value),
                      months: [
                        PhotosLibraryTimelineMonth(
                          _april,
                          count: items.length,
                          items: items,
                        ),
                      ],
                      tileReturn: tileReturn,
                    ),
            ),
          ),
        ),
      );
      final first = tileReturn.scrollTo;
      expect(first, isNotNull);

      identity.value = 1;
      await tester.pump();
      final second = tileReturn.scrollTo;
      expect(second, isNotNull, reason: 'the old viewport left the successor');
      expect(identical(first, second), isFalse);
      expect(
        second!(PhotosLibraryTileReturn.keyOf(items.first), jump: false),
        isTrue,
      );

      identity.value = -1;
      await tester.pump();
      expect(tileReturn.scrollTo, isNull, reason: 'the only viewport is gone');
    },
  );

  testWidgets(
    'photos_library_still_back_falls_back_to_a_safe_target_when_the_target_is_invalidated_after_the_pop',
    (tester) async {
      final rig = await _Rig.open(tester);
      final offset = rig.pixels;
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 40);
      tester.takeAnnouncements();
      await rig.backThenRefresh();
      expect(
        rig.primaryLabel,
        'photos-library-region',
        reason: 'the safe target while the refreshed month loads',
      );
      expect(
        rig.tile(44),
        findsNothing,
        reason: 'the last-viewed tile is not used',
      );
      expect(
        rig.pixels,
        lessThanOrEqualTo(offset),
        reason: 'heading reveal only',
      );
      expect(tester.takeAnnouncements(), isEmpty);
    },
  );

  testWidgets(
    'photos_library_still_back_without_navigation_keeps_a_partly_clipped_source_where_it_is',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.scrollToAClippedTile();
      final n = rig.clippedTile;
      expect(n, isNonNegative, reason: 'a tile is cut off at the bottom');
      final rect = tester.getRect(rig.tile(n));
      expect(rect.bottom, greaterThan(rig.viewport.bottom + 20));
      final offset = rig.pixels;
      await rig.tapOpen(n);
      tester.takeAnnouncements();
      await rig.back();
      expect(rig.pixels, offset, reason: 'no reveal without a move');
      expect(tester.getRect(rig.tile(n)), rect);
      expect(rig.focusedIn(rig.tile(n)), isTrue, reason: 'the source tile');
      expect(tester.takeAnnouncements(), isEmpty);
    },
  );

  testWidgets(
    'photos_library_still_back_after_navigation_moves_a_clipped_last_viewed_tile_only_by_the_clipped_amount',
    (tester) async {
      final rig = await _Rig.open(tester);
      await rig.scrollToAClippedTile();
      final x = rig.clippedTile;
      expect(x, greaterThan(0));
      expect(x % 3, 0, reason: 'the first tile of the cut-off row');
      final clipped = tester.getRect(rig.tile(x)).bottom - rig.viewport.bottom;
      expect(clipped, greaterThan(20));
      final offset = rig.pixels;
      await rig.openStill(x - 1);
      await rig.move(PhotosLibraryStillDirection.next, 1);
      await rig.back();
      expect(rig.pixels - offset, closeTo(clipped, 1), reason: 'clipped part');
      final after = tester.getRect(rig.tile(x));
      expect(after.bottom, closeTo(rig.viewport.bottom, 1), reason: 'flush');
      expect(rig.focusedIn(rig.tile(x)), isTrue);
    },
  );

  testWidgets(
    'photos_library_still_back_across_a_day_heading_reveals_the_next_groups_tile_to_its_nearest_edge',
    (tester) async {
      final rig = await _Rig.open(tester, secondDayFrom: 30);
      while (rig.tile(29).evaluate().isEmpty) {
        await tester.drag(rig.scrollable, const Offset(0, -300));
        await settle(tester, done: () => true);
      }
      await rig.reveal(29);
      final room = rig.viewport.bottom - tester.getRect(rig.tile(29)).bottom;
      final position = tester.state<ScrollableState>(rig.scrollable).position;
      position.jumpTo(position.pixels - (room - 2));
      await settle(tester, done: () => true);
      expect(
        rig.viewport.contains(
          tester.getRect(rig.tile(29)).bottomRight - const Offset(1, 0),
        ),
        isTrue,
      );
      if (rig.tile(30).evaluate().isNotEmpty) {
        expect(
          tester.getRect(rig.tile(30)).top,
          greaterThanOrEqualTo(rig.viewport.bottom),
          reason: 'the next group is below the view',
        );
      }
      await rig.openStill(29);
      await rig.move(PhotosLibraryStillDirection.next, 1);
      await rig.back();
      final next = tester.getRect(rig.tile(30));
      expect(
        next.bottom,
        closeTo(rig.viewport.bottom, 1),
        reason: 'nearest edge',
      );
      expect(next.top, greaterThanOrEqualTo(rig.viewport.top));
      final within =
          tester.getRect(rig.tile(29)).top -
          tester.getRect(rig.tile(26)).bottom;
      final across = next.top - tester.getRect(rig.tile(29)).bottom;
      expect(
        across,
        greaterThan(within + 8),
        reason: 'a day heading sits between',
      );
      expect(rig.focusedIn(rig.tile(30)), isTrue);
    },
  );

  for (final system in [false, true]) {
    testWidgets(
      'photos_library_still_back_after_keyboard_moves_by_${system ? 'system_back' : 'escape'}_focuses_the_last_viewed_tile',
      (tester) async {
        final rig = await _Rig.open(tester);
        expect(
          await rig.focusTile(4),
          isTrue,
          reason: 'keyboard focus on the tile',
        );
        final before = rig.client.requests.length;
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pump();
        await settle(
          tester,
          done: () => rig.client.requests.length == before + 1,
        );
        expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
        await rig.pressOn(
          'photos-library-still-next',
          LogicalKeyboardKey.enter,
        );
        await rig.pressOn(
          'photos-library-still-next',
          LogicalKeyboardKey.enter,
        );
        expect(rig.client.requests.last, _id(6));
        if (system) {
          await tester.binding.handlePopRoute();
        } else {
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        }
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        for (var i = 0; i < 4; i++) {
          await tester.pump(const Duration(milliseconds: 16));
        }
        expect(find.byType(PhotosLibraryStillPreview), findsNothing);
        expect(rig.focusedIn(rig.tile(6)), isTrue, reason: 'the last-viewed');
        expect(rig.focusedIn(rig.tile(4)), isFalse);
      },
    );
  }

  testWidgets(
    'photos_library_still_back_reveal_starts_six_at_a_time_and_skips_deferred_and_quarantined_tiles',
    (tester) async {
      final rig = await _Rig.open(tester);
      await settle(tester, done: () => rig.thumbnails.single.inFlight == 0);
      await rig.denyOnGrid(46);
      await settle(tester, done: () => rig.thumbnails.single.inFlight == 0);
      rig.retryLater.add(_local(43));
      await rig.demandOnGrid(43);
      final seeded = [...rig.fetched];
      await rig.openStill(4);
      await rig.move(PhotosLibraryStillDirection.next, 40);
      rig.holdThumbnails = true;
      await rig.back();
      await tester.pump(const Duration(milliseconds: 100));
      List<String> fresh() => rig.fetched.skip(seeded.length).toList();
      int open() => rig.held.where((c) => !c.isCompleted).length;
      final onScreen = [
        for (var n = 0; n < rig.count; n++)
          if (rig.tile(n).evaluate().isNotEmpty &&
              rig.viewport.overlaps(tester.getRect(rig.tile(n))))
            n,
      ];
      final eligible = [
        for (final n in onScreen)
          if (!seeded.contains(_local(n)) && n != 43 && n != 46) _local(n),
      ];
      expect(eligible.length, greaterThan(6), reason: 'more than one batch');
      expect(onScreen, contains(43), reason: 'the deferred tile is on screen');
      expect(fresh(), hasLength(6), reason: 'exactly six start');
      expect(open(), 6);
      await tester.pump(const Duration(milliseconds: 200));
      expect(fresh(), hasLength(6), reason: 'the seventh waits');

      final deltas = <int>[];
      while (open() > 0) {
        final started = fresh().length;
        rig.held.firstWhere((c) => !c.isCompleted).complete();
        var steady = 0;
        var seen = started;
        while (steady < 3) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump(const Duration(milliseconds: 50));
          steady = fresh().length == seen ? steady + 1 : 0;
          seen = fresh().length;
        }
        deltas.add(seen - started);
      }
      await tester.pump(const Duration(seconds: 1));
      final total = fresh();
      expect(rig.peakHeld, 6, reason: 'six, never seven');
      expect(deltas.every((d) => d <= 1), isTrue, reason: '$deltas');
      expect(
        deltas.take(total.length - 6),
        everyElement(1),
        reason: 'each release starts exactly one: $deltas',
      );
      expect(total.toSet(), hasLength(total.length), reason: 'once each');
      expect(total.toSet(), containsAll(eligible));
      expect(total, isNot(contains(_local(43))), reason: 'under its deadline');
      expect(total, isNot(contains(_local(46))), reason: 'quarantined');
    },
  );
}

/// The Library item key of the tile that [node] sits in, or null.
String? _tileKeyOf(FocusNode? node) {
  final context = node?.context;
  if (context == null || !context.mounted) return null;
  String? found;
  void look(Element element) {
    final key = element.widget.key;
    if (found == null &&
        key is ValueKey<String> &&
        key.value.startsWith('photos-library-item-')) {
      found = key.value;
    }
  }

  look(context as Element);
  context.visitAncestorElements((element) {
    look(element);
    return found == null;
  });
  return found;
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_grid.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:photos/photos_library_tile_return.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';

const _april = '2026-04';
const _forbidden = 'urn:stube:problem:forbidden';

String _local(int n) => _id(n).split(':').last;

String _id(int n) =>
    'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
    '${n.toString().padLeft(12, '0')}';

Map<String, Object?> _item(int n) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': _id(n),
  'kind': 'photo',
  'taken_local': '2026-04-05T12:00:00',
  'thumb_v': 'revision-$n',
};

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers every viewer preview request with a one-pixel photo, and records it.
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
    return Future.value(Stream.value(_png));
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
        matching: find.byType(Scrollable),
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
  }) async {
    platform(TargetPlatform.android);
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    final rig = _Rig(tester);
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
        return _problem('urn:stube:problem:unavailable', 503, retryAfter: 30);
      }
      if (unauthorized.contains(id)) {
        events.add('done:$id:401');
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
      }) => _grid.getAssetThumbnail(
        assetId: assetId,
        variant: 'thumb',
        version: thumbV,
        transfer: transfer,
        canSendRequest: canSendRequest,
      );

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
          'gone' => const SizedBox.shrink(),
          _ => _screen(),
        },
      ),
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
            'items': [for (var n = 0; n < count; n++) _item(n)],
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
        viewport.contains(rect.topLeft) && viewport.contains(rect.bottomRight);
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
      expect(rig.viewport.contains(row.bottomRight), isTrue);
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
      unawaited(
        back.show(item, scroll: true, valid: () => true).then((v) => shown = v),
      );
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
      unawaited(
        back.show(item, scroll: true, valid: () => live).then((v) => shown = v),
      );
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
      (unauthenticated ? rig.unauthorized : rig.retryLater).add(_local(44));
      await rig.back();
      await tester.pump(const Duration(milliseconds: 100));
      expect(rig.peakHeld, lessThanOrEqualTo(6), reason: 'six in flight');
      final signIn = find.text('Sign in again to view your library.');
      final target = _local(44);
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
        final started = rig.events.where((e) => e.startsWith('start:')).length;
        while (rig.held.any((c) => !c.isCompleted)) {
          rig.held.firstWhere((c) => !c.isCompleted).complete();
          await tester.pump(const Duration(milliseconds: 50));
        }
        await tester.pump(const Duration(seconds: 5));
        expect(
          rig.events.where((e) => e.startsWith('start:')),
          hasLength(started),
          reason: 'nothing starts after the 401: ${rig.events.join(' ')}',
        );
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
      int tries() => rig.fetched.where((id) => id == _local(44)).length;
      expect(retry, findsOneWidget, reason: 'the throttled tile only');
      expect(tester.widget<FilledButton>(retry).onPressed, isNull);
      await tester.tap(retry, warnIfMissed: false);
      await tester.pump(const Duration(seconds: 10));
      expect(tries(), 1, reason: 'not requested again before its deadline');
      rig.retryLater.clear();
      rig.clock = rig.clock.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      expect(tester.widget<FilledButton>(retry).onPressed, isNotNull);
      await tester.tap(retry);
      await settle(tester, done: () => tries() == 2);
      expect(tries(), 2, reason: 'requested once after the deadline');
      expect(retry, findsNothing);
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
                  : PhotosLibraryMonthGrid(
                      bucketKey: _april,
                      items: items,
                      scrollIdentity: value,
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

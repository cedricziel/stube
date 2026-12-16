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
  final loaders = <PhotosLibraryMonthLoader>[];
  final thumbnails = <PhotosLibraryThumbnailLoader>[];
  var bucketReads = 0;
  var monthReads = 0;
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
  double get pixels =>
      tester.state<ScrollableState>(scrollable).position.pixels;
  Rect get viewport =>
      tester.getRect(find.byType(CustomScrollView, skipOffstage: false));

  static Future<_Rig> open(WidgetTester tester, {int at = 4}) async {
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
    rig.session = await librarySession(tester, locks, account: 'return');
    await tester.pumpWidget(rig._app());
    await settle(tester, done: () => rig.tile(at).evaluate().isNotEmpty);
    return rig;
  }

  /// The grid's thumbnail client over a synthetic server that answers a photo.
  late final _grid = OwnerAlbumContentsClient(
    session: session,
    httpClient: http_testing.MockClient((request) async {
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

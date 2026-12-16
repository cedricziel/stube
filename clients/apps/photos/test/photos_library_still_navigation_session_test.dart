import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/rendering.dart' show RendererBinding;
import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';

const _forbidden = 'urn:stube:problem:forbidden';
const _monthKey = '2026-04';

Map<String, Object?> _itemJson(int n) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
};

final _a = PhotosTimelineBucketItem.fromJson(_itemJson(0));
final _b = PhotosTimelineBucketItem.fromJson(_itemJson(1));
final _c = PhotosTimelineBucketItem.fromJson(_itemJson(2));

StubeProblem _denied() =>
    StubeProblem(type: _forbidden, title: 'Synthetic', status: 403);

StubeProblem _rateLimited() => StubeProblem(
  type: 'urn:stube:problem:rate-limited',
  title: 'Synthetic',
  status: 429,
  retryAfter: const Duration(minutes: 5),
);

ImageCache get _cache => PaintingBinding.instance.imageCache;

/// Fresh bytes per call, so no preview shares a cache key with a thumbnail.
List<int> _png() => base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers each preview request on its own completer, keyed by asset id.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];

  final delivered = <String>[];
  final _pending = <String, List<Completer<Stream<List<int>>>>>{};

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
    final held = Completer<Stream<List<int>>>();
    (_pending[assetId] ??= []).add(held);
    return held.future;
  }

  void body(PhotosTimelineBucketItem item) {
    delivered.add(item.id);
    _pending[item.id]!.removeAt(0).complete(Stream.value(_png()));
  }

  void fail(PhotosTimelineBucketItem item, [StubeProblem? problem]) {
    delivered.add(item.id);
    _pending[item.id]!.removeAt(0).completeError(problem ?? _denied());
  }
}

class _Observer extends NavigatorObserver {
  var leaves = 0;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => leaves++;

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) =>
      leaves++;
}

class _Rig {
  _Rig(this.tester);

  final WidgetTester tester;
  final client = _Client();
  final driver = PhotosLibraryStillPreviewDriver();
  final observer = _Observer();
  final months = <PhotosLibraryMonthLoader>[];
  final thumbnails = <PhotosLibraryThumbnailLoader>[];
  final dropped = <int>{};
  final deniedThumbnails = <String>{};
  var indexForbidden = false;
  ImageProvider<Object>? shown;
  var etag = 0;
  var active = true;
  var refreshRequest = 0;

  Future<AccountSession> session(String account) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-session-test'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    return librarySession(tester, locks, account: account);
  }

  PhotosThumbnailFetch _fetchFor(AccountSession session) {
    final grid = OwnerAlbumContentsClient(
      session: session,
      httpClient: http_testing.MockClient((request) async {
        final id = request.url.pathSegments.reversed.elementAt(2);
        if (!deniedThumbnails.contains(id)) {
          return http.Response.bytes(_png(), 200);
        }
        return http.Response(
          jsonEncode({'type': _forbidden, 'title': 'Synthetic', 'status': 403}),
          403,
          headers: const {'content-type': 'application/problem+json'},
        );
      }),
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

  PhotosLibraryScreen screen(AccountSession session) => PhotosLibraryScreen(
    session: session,
    stillPreviewDriver: driver,
    refreshRequest: refreshRequest,
    isSessionActive: (_) => active,
    createLoader: (_) {
      final loader = PhotosLibraryMonthLoader(
        readBuckets: () async {
          if (indexForbidden) throw _denied();
          return PhotosTimelineBucketList.fromJson({
            'buckets': [
              {'count': 3, 'etag': 'e${++etag}', 'key': _monthKey},
            ],
          });
        },
        readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
          'items': [
            for (var n = 0; n < 3; n++)
              if (!dropped.contains(n)) _itemJson(n),
          ],
        }),
        isSessionCurrent: () => true,
        refreshGeneration: () => 1,
      );
      months.add(loader);
      return loader;
    },
    createThumbnailLoader: (session, _) {
      final loader = PhotosLibraryThumbnailLoader(
        accountKey: session.record.accountId,
        fetch: _fetchFor(session),
      );
      thumbnails.add(loader);
      return loader;
    },
    createPreviewClient: ({required session, required isCurrent}) => client,
  );

  Widget app(AccountSession session, {bool keyed = false}) => MaterialApp(
    theme: StubeTheme.light(),
    navigatorObservers: [observer],
    home: keyed
        ? PhotosLibraryNavigation(
            key: ObjectKey(session),
            library: screen(session),
            albums: const SizedBox.shrink(),
            accountName: 'Synthetic',
            onAccount: () {},
          )
        : Scaffold(body: screen(session)),
  );

  Finder tile(PhotosTimelineBucketItem item) =>
      find.byKey(ValueKey('photos-library-item-${item.id}'));

  Finder get viewerImage => find.descendant(
    of: find.byType(PhotosLibraryStillPreview, skipOffstage: false),
    matching: find.byWidgetPredicate((w) => w is Image || w is RawImage),
    skipOffstage: false,
  );

  /// Opens [_a], moves to [_b] with the driver and shows B's body.
  Future<void> openAndMove(
    AccountSession session, {
    bool keyed = false,
    bool showB = true,
  }) async {
    await tester.pumpWidget(app(session, keyed: keyed));
    await settle(tester, done: () => tile(_a).evaluate().isNotEmpty);
    await tester.tap(tile(_a));
    await settle(tester, done: () => client.requests.length == 1);
    expect(
      driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
      true,
    );
    await tester.pump();
    await settle(tester, done: () => client.requests.length == 2);
    expect(client.requests, [_a.id, _b.id]);
    if (!showB) return;
    client.body(_b);
    await settle(tester, done: () => viewerImage.evaluate().isNotEmpty);
    expect(viewerImage, findsAtLeastNWidgets(1), reason: 'B is shown');
    final provider = tester.widgetList<Image>(viewerImage).first.image;
    for (var i = 0; i < 40 && !_cache.containsKey(provider); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 25)),
      );
      await tester.pump();
    }
    expect(_cache.containsKey(provider), isTrue, reason: 'B is decoded');
    shown = provider;
  }

  Future<void> expectClosedOnFirstFrame({VoidCallback? whileLeaving}) async {
    expect(
      viewerImage,
      findsNothing,
      reason: 'no image or pixels on frame one',
    );
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    final provider = shown;
    expect(
      provider == null || !_cache.containsKey(provider),
      isTrue,
      reason: 'B evicted',
    );
    expect(provider == null || !_cache.statusForKey(provider).live, isTrue);
    final gates = find.byType(
      PhotosLibraryPreviewPaintGate,
      skipOffstage: false,
    );
    expect(
      tester
          .renderObjectList<PhotosLibraryPreviewPaintGateRenderObject>(gates)
          .every((gate) => gate.paintSuppressed),
      isTrue,
      reason: 'B is gated on frame one',
    );
    whileLeaving?.call();
    await tester.pumpAndSettle();
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(observer.leaves, 1);
    expect(client.requests, [_a.id, _b.id], reason: 'no rebind');
    expect(tester.takeException(), isNull);
  }

  Future<void> denyOnGrid(
    AccountSession session,
    PhotosTimelineBucketItem item,
  ) async {
    final months = this.months.last;
    final accepted = months.captureAcceptedMonth(_monthKey)!;
    deniedThumbnails.add(item.id.split(':').last);
    final loader = thumbnails.last;
    loader.reset(
      accountKey: session.record.accountId,
      fetch: _fetchFor(session),
    );
    for (
      var g = 1;
      g <= 4 && months.containsAcceptedItem(accepted, item);
      g++
    ) {
      loader.demand(item, scope: accepted, ownerGeneration: g);
      await settle(tester, done: () => loader.inFlight == 0);
    }
    expect(months.containsAcceptedItem(accepted, item), isFalse);
  }
}

/// The label and tooltip of every node in the semantics tree, hidden or not.
List<String> semanticsTexts() {
  final texts = <String>[];
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    texts
      ..add(data.label)
      ..add(data.tooltip);
    node.visitChildren((child) {
      visit(child);
      return true;
    });
  }

  final root = RendererBinding
      .instance
      .renderViews
      .first
      .owner
      ?.semanticsOwner
      ?.rootSemanticsNode;
  if (root != null) visit(root);
  return texts;
}

/// Watches frames until the viewer's paint gate is revoked, then records what
/// that first revoked frame still shows of the bottom bar. A control counts as
/// hidden only if it is absent or under a revoked paint gate.
class _RevokedFrame {
  _RevokedFrame() {
    _arm();
  }

  static const _controls = [
    ValueKey('photos-library-still-previous'),
    ValueKey('photos-library-still-next'),
    ValueKey('photos-library-still-position'),
  ];

  final leaks = <String>[];
  var revokedGates = 0;
  var framesBefore = 0;

  void _arm() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final viewer = find.byType(PhotosLibraryStillPreview, skipOffstage: false);
    final gates = find
        .descendant(
          of: viewer,
          matching: find.byType(PhotosLibraryPreviewPaintGate),
          skipOffstage: false,
        )
        .evaluate();
    bool revoked(Element e) =>
        (e.renderObject! as PhotosLibraryPreviewPaintGateRenderObject)
            .paintSuppressed;
    if (!gates.any(revoked)) {
      framesBefore++;
      _arm();
      return;
    }
    revokedGates = gates.where(revoked).length;
    for (final key in _controls) {
      final control = find.descendant(
        of: viewer,
        matching: find.byKey(key),
        skipOffstage: false,
      );
      for (final element in control.evaluate()) {
        var gated = false;
        element.visitAncestorElements((ancestor) {
          if (ancestor.widget is! PhotosLibraryPreviewPaintGate) return true;
          gated = revoked(ancestor);
          return false;
        });
        if (!gated) leaks.add('${key.value} is still painted');
      }
    }
    for (final image in [find.byType(Image), find.byType(RawImage)]) {
      final built = find.descendant(
        of: viewer,
        matching: image,
        skipOffstage: false,
      );
      for (final element in built.evaluate()) {
        var gated = false;
        element.visitAncestorElements((ancestor) {
          if (ancestor.widget is! PhotosLibraryPreviewPaintGate) return true;
          gated = revoked(ancestor);
          return false;
        });
        if (!gated) leaks.add('viewer image is painted');
      }
    }
    final texts = semanticsTexts().join('|');
    for (final shown in ['Photo 1 of 3', 'Photo 2 of 3', 'Photo 3 of 3']) {
      if (texts.contains(shown)) leaks.add('position semantics node');
    }
    for (final name in ['Previous photo', 'Next photo']) {
      if (texts.contains(name)) leaks.add('semantics node for $name');
    }
  });

  bool get seen => revokedGates > 0;
}

/// A home below an unchanged [MaterialApp] and Navigator, as `AppRoot` is: a
/// session or refresh change rebuilds only this subtree, never the Navigator.
class _Home extends StatefulWidget {
  const _Home({
    required this.rig,
    required this.session,
    required this.keyed,
    super.key,
  });

  final _Rig rig;
  final AccountSession session;
  final bool keyed;

  @override
  State<_Home> createState() => _HomeState();
}

class _HomeState extends State<_Home> {
  late AccountSession session = widget.session;

  void update(VoidCallback change) => setState(change);

  void useSession(AccountSession next) => setState(() => session = next);

  void refresh() => setState(() => widget.rig.refreshRequest++);

  @override
  Widget build(BuildContext context) => widget.keyed
      ? PhotosLibraryNavigation(
          key: ObjectKey(session),
          library: widget.rig.screen(session),
          albums: const SizedBox.shrink(),
          accountName: 'Synthetic',
          onAccount: () {},
        )
      : Scaffold(body: widget.rig.screen(session));
}

void main() {
  testWidgets(
    'photos_library_still_refresh_generation_change_closes_viewer_first_frame',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('refresh');
      await rig.openAndMove(session);
      final semantics = tester.ensureSemantics();

      rig.refreshRequest++;
      await tester.pumpWidget(rig.app(session));
      await rig.expectClosedOnFirstFrame();
      expect(rig.months, hasLength(1), reason: 'a refresh keeps the loader');
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_library_still_refresh_drops_b_after_navigation_closes_viewer',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('drops-b');
      await rig.openAndMove(session);

      rig.dropped.add(1);
      rig.refreshRequest++;
      await tester.pumpWidget(rig.app(session));
      await rig.expectClosedOnFirstFrame();
      await settle(tester, done: () => rig.tile(_c).evaluate().isNotEmpty);
      expect(rig.tile(_a), findsOneWidget);
      expect(rig.tile(_b), findsNothing, reason: 'the refresh dropped B');
    },
  );

  testWidgets(
    'photos_library_still_accepted_token_change_closes_but_sibling_quarantine_does_not',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('token');
      await rig.openAndMove(session);

      final months = rig.months.last;
      final token = months.captureAcceptedMonth(_monthKey)!;
      await rig.denyOnGrid(session, _c);
      await tester.pump();
      expect(
        identical(months.captureAcceptedMonth(_monthKey), token),
        isTrue,
        reason: 'a sibling quarantine keeps the accepted-month token',
      );
      expect(months.isAcceptedMonth(token), isTrue);
      expect(rig.viewerImage, findsAtLeastNWidgets(1), reason: 'B stays open');
      expect(rig.observer.leaves, 0);
      expect(rig.client.requests, [_a.id, _b.id]);

      unawaited(months.loadLatest());
      await tester.pump();
      expect(months.isAcceptedMonth(token), isFalse, reason: 'token replaced');
      await rig.expectClosedOnFirstFrame();
    },
  );

  testWidgets('photos_library_still_session_change_is_distinct_from_refresh', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    for (final keyed in [true, false]) {
      final rig = _Rig(tester);
      final first = await rig.session('first');
      final second = await rig.session('second');
      await rig.openAndMove(first, keyed: keyed);

      await tester.pumpWidget(rig.app(second, keyed: keyed));
      await rig.expectClosedOnFirstFrame();
      expect(rig.months, hasLength(2), reason: 'keyed=$keyed resets');
      expect(rig.thumbnails, hasLength(2), reason: 'keyed=$keyed resets');
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      expect(rig.tile(_b), findsOneWidget, reason: 'the new session loads');
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets(
    'photos_library_still_library_access_loss_clears_and_closes_first_frame',
    (tester) async {
      platform(TargetPlatform.android);
      for (final typed403 in [true, false]) {
        final rig = _Rig(tester);
        final session = await rig.session('access');
        await rig.openAndMove(session);

        if (typed403) {
          // The index is the only Library request that can fail with a month
          // loaded. No refresh runs, but it replaces the token too, so the
          // status below, not the closing, tells it from a refresh.
          rig.indexForbidden = true;
          unawaited(rig.months.last.loadLatest());
          await tester.pump();
        } else {
          rig.active = false;
          await tester.pumpWidget(rig.app(session));
        }
        await rig.expectClosedOnFirstFrame();
        await settle(tester);
        expect(rig.tile(_a), findsNothing, reason: 'no stale sibling');
        expect(rig.tile(_c), findsNothing, reason: 'no stale sibling');
        if (typed403) {
          expect(find.text('No access to Photos'), findsOneWidget);
          expect(rig.months, hasLength(1), reason: 'not a session change');
        }
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets(
    'photos_library_still_late_results_after_session_change_are_discarded',
    (tester) async {
      platform(TargetPlatform.android);
      for (final keyed in [true, false]) {
        for (final late in ['body', 'forbidden', 'rate-limited']) {
          final rig = _Rig(tester);
          // Same account, new session: a leaked retry deadline would collide.
          final first = await rig.session('household');
          final second = await rig.session('household');
          await rig.openAndMove(first, keyed: keyed, showB: false);
          expect(
            [for (final a in tester.takeAnnouncements()) a.message],
            ['Photo 1 of 3', 'Photo 2 of 3'],
            reason:
                'keyed=$keyed late $late: opening and moving announce the '
                'position, drained here',
          );
          // The old loader is disposed by the session change; nothing may
          // touch it or notify through it afterwards.
          final old = rig.months.last;
          final oldAccepted = old.captureAcceptedMonth(_monthKey)!;
          var oldNotifications = 0;
          old.addListener(() => oldNotifications++);
          var oldNotified = 0;
          Map<String, List<PhotosTimelineBucketItem>>? oldLoaded;
          await tester.pumpWidget(rig.app(second, keyed: keyed));
          void deliver(PhotosTimelineBucketItem item) => switch (late) {
            'body' => rig.client.body(item),
            'forbidden' => rig.client.fail(item),
            _ => rig.client.fail(item, _rateLimited()),
          };
          final reason = 'keyed=$keyed late $late';
          // Both held responses, B the current asset, arrive mid-exit.
          await rig.expectClosedOnFirstFrame(
            whileLeaving: () {
              expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
              expect(tester.takeAnnouncements(), isEmpty, reason: reason);
              oldLoaded = old.loadedMonths;
              oldNotified = oldNotifications;
              deliver(_a);
              deliver(_b);
            },
          );
          expect(rig.client.delivered, [_a.id, _b.id], reason: reason);
          await settle(tester, done: () => rig.tile(_b).evaluate().isNotEmpty);
          final accepted = rig.months.last.captureAcceptedMonth(_monthKey)!;

          expect(rig.viewerImage, findsNothing, reason: reason);
          expect(
            [for (final a in tester.takeAnnouncements()) a.message],
            // A keyed replacement disposes the dismissed Library: state 4.
            keyed ? <String>[] : ['Preview closed'],
            reason: '$reason: the one neutral announcement',
          );
          final loader = rig.months.last;
          for (final item in [_a, _b]) {
            expect(loader.containsAcceptedItem(accepted, item), isTrue);
          }
          expect(old.loadedMonths, oldLoaded, reason: '$reason: old body');
          expect(old.isAcceptedMonth(oldAccepted), isFalse, reason: reason);
          expect(oldNotifications, oldNotified, reason: '$reason: old loader');
          expect(rig.observer.leaves, 1, reason: reason);

          // No retry deadline survives: A and B are requested at once.
          await tester.tap(rig.tile(_a));
          await settle(tester, done: () => rig.client.requests.length == 3);
          expect(
            rig.driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
            isTrue,
          );
          await tester.pump();
          await settle(tester, done: () => rig.client.requests.length == 4);
          expect(rig.client.requests.skip(2), [_a.id, _b.id], reason: reason);
          expect(
            [for (final a in tester.takeAnnouncements()) a.message],
            ['Photo 1 of 3', 'Photo 2 of 3'],
            reason: '$reason: reopening and moving announce the position again',
          );
          await tester.pumpWidget(const SizedBox());
        }
      }
    },
  );

  testWidgets(
    'photos_library_still_invalidation_hides_controls_and_position_first_frame',
    (tester) async {
      platform(TargetPlatform.android);
      // Keyed session and refresh rebuild only the home below the Navigator;
      // token and quarantine go through the loader and grid, outside a build.
      for (final lever in [
        'keyed session',
        'refresh generation',
        'accepted token',
        'grid quarantine of the current item',
      ]) {
        final rig = _Rig(tester);
        final first = await rig.session('first');
        final second = await rig.session('second');
        final home = GlobalKey<_HomeState>();
        // The root is pumped once and never again, so the MaterialApp and its
        // Navigator stay unchanged after the viewer opens.
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            navigatorObservers: [rig.observer],
            home: _Home(
              key: home,
              rig: rig,
              session: first,
              keyed: lever == 'keyed session',
            ),
          ),
        );
        await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
        await tester.tap(rig.tile(_a));
        await settle(tester, done: () => rig.client.requests.length == 1);
        expect(
          rig.driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
          true,
        );
        await tester.pump();
        await settle(tester, done: () => rig.client.requests.length == 2);
        rig.client.body(_b);
        await settle(tester, done: () => rig.viewerImage.evaluate().isNotEmpty);
        final semantics = tester.ensureSemantics();
        await tester.pump();
        expect(
          [for (final a in tester.takeAnnouncements()) a.message],
          ['Photo 1 of 3', 'Photo 2 of 3'],
          reason: '$lever: opening and moving announce the position',
        );
        // Before the revocation the bar is on screen and in the semantics tree.
        for (final key in _RevokedFrame._controls) {
          expect(find.byKey(key), findsOneWidget, reason: '$lever: before');
        }
        final before = semanticsTexts().join('|');
        for (final label in [
          'Photo 2 of 3, April 2026',
          'Previous photo',
          'Next photo',
        ]) {
          expect(before, contains(label), reason: '$lever: semantics before');
        }
        expect(rig.viewerImage, findsWidgets, reason: '$lever: before');

        final frame = _RevokedFrame();
        switch (lever) {
          case 'keyed session':
            home.currentState!.useSession(second);
            await tester.pump();
          case 'refresh generation':
            home.currentState!.refresh();
            await tester.pump();
          case 'accepted token':
            unawaited(rig.months.last.loadLatest());
            await tester.pump();
          default:
            await rig.denyOnGrid(first, _b);
        }
        await settle(tester, done: () => frame.seen);
        await tester.pumpAndSettle();

        expect(frame.seen, isTrue, reason: '$lever: the gate was revoked');
        expect(frame.leaks, isEmpty, reason: '$lever: first revoked frame');
        expect(
          [for (final a in tester.takeAnnouncements()) a.message],
          lever == 'keyed session' ? <String>[] : ['Preview closed'],
          reason: '$lever: the one neutral announcement',
        );
        semantics.dispose();
        await tester.pumpWidget(const SizedBox());
      }
    },
  );
}

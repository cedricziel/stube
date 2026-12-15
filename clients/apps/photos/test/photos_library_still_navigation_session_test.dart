import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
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

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// Answers each preview request on its own completer, keyed by asset id.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];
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

  void body(PhotosTimelineBucketItem item) =>
      _pending[item.id]!.removeAt(0).complete(Stream.value(_png));

  void fail(PhotosTimelineBucketItem item) =>
      _pending[item.id]!.removeAt(0).completeError(_denied());
}

/// Answers a grid thumbnail with a PNG, or a typed 403 for a denied local id.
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
  var pushes = 0;
  var removes = 0;

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) => pushes++;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => pops++;

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) =>
      removes++;
}

/// One Library with a viewer moved from [_a] to [_b], and the levers that
/// change the accepted token, refresh generation, session or access.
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
  var bucketsForbidden = false;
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

  /// Fetches grid thumbnails through the real client, so transfers release.
  PhotosThumbnailFetch _fetchFor(AccountSession session) {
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

  PhotosLibraryScreen screen(AccountSession session) => PhotosLibraryScreen(
    session: session,
    stillPreviewDriver: driver,
    refreshRequest: refreshRequest,
    isSessionActive: (_) => active,
    createLoader: (_) {
      final loader = PhotosLibraryMonthLoader(
        readBuckets: () async {
          if (bucketsForbidden) throw _denied();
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

  /// The root app; [keyed] wraps the Library as `SignedInScreen` does.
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
    matching: find.byType(Image, skipOffstage: false),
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
    expect(viewerImage, findsOneWidget, reason: 'B is shown before the change');
  }

  /// The first frame after a change has no viewer image or semantics, and the
  /// viewer then leaves without a rebind or a new request.
  Future<void> expectClosedOnFirstFrame({VoidCallback? whileLeaving}) async {
    expect(viewerImage, findsNothing, reason: 'no image on the first frame');
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    whileLeaving?.call();
    await tester.pumpAndSettle();
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(observer.pops + observer.removes, 1);
    expect(client.requests, [_a.id, _b.id], reason: 'no rebind');
    expect(tester.takeException(), isNull);
  }

  /// Denies [item] through the production grid path.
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
      expect(rig.viewerImage, findsNothing, reason: 'closed before B is gone');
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

      await rig.denyOnGrid(session, _c);
      await tester.pump();
      expect(rig.viewerImage, findsOneWidget, reason: 'sibling keeps B open');
      expect(rig.observer.pops + rig.observer.removes, 0);
      expect(rig.client.requests, [_a.id, _b.id]);

      final before = rig.months.last.captureAcceptedMonth(_monthKey)!;
      unawaited(rig.months.last.loadLatest());
      await tester.pump();
      expect(rig.months.last.isAcceptedMonth(before), isFalse);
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
      expect(rig.months, hasLength(2), reason: 'keyed=$keyed resets the state');
      expect(rig.thumbnails, hasLength(2), reason: 'keyed=$keyed');
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      expect(rig.tile(_b), findsOneWidget, reason: 'the new session loads');
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets(
    'photos_library_still_library_access_loss_clears_and_closes_first_frame',
    (tester) async {
      platform(TargetPlatform.android);
      for (final viaForbidden in [false, true]) {
        final rig = _Rig(tester);
        final session = await rig.session('access');
        await rig.openAndMove(session);

        if (viaForbidden) {
          rig.bucketsForbidden = true;
          rig.refreshRequest++;
        } else {
          rig.active = false;
        }
        await tester.pumpWidget(rig.app(session));
        await rig.expectClosedOnFirstFrame();
        await settle(tester);
        expect(rig.tile(_a), findsNothing, reason: 'no stale sibling');
        expect(rig.tile(_c), findsNothing, reason: 'no stale sibling');
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets(
    'photos_library_still_late_results_after_session_change_are_discarded',
    (tester) async {
      platform(TargetPlatform.android);
      for (final keyed in [true, false]) {
        for (final late in ['body', 'forbidden']) {
          final rig = _Rig(tester);
          final first = await rig.session('first');
          final second = await rig.session('second');
          await rig.openAndMove(first, keyed: keyed, showB: false);
          expect(
            [for (final a in tester.takeAnnouncements()) a.message],
            ['Photo 1 of 3', 'Photo 2 of 3'],
            reason: 'opening and moving announce the position, drained here',
          );
          await tester.pumpWidget(rig.app(second, keyed: keyed));
          void deliver(PhotosTimelineBucketItem item) =>
              late == 'body' ? rig.client.body(item) : rig.client.fail(item);
          // A answers while the retired viewer is still leaving, B after.
          await rig.expectClosedOnFirstFrame(whileLeaving: () => deliver(_a));
          await settle(tester, done: () => rig.tile(_b).evaluate().isNotEmpty);
          final pushes = rig.observer.pushes;
          final accepted = rig.months.last.captureAcceptedMonth(_monthKey)!;

          deliver(_b);
          await elapse(tester);

          final reason = 'keyed=$keyed late $late';
          expect(rig.viewerImage, findsNothing, reason: reason);
          expect(find.byType(PhotosLibraryStillPreview), findsNothing);
          expect(tester.takeAnnouncements(), isEmpty, reason: reason);
          for (final item in [_a, _b]) {
            expect(
              rig.months.last.containsAcceptedItem(accepted, item),
              isTrue,
              reason: '$reason: the new session keeps its own item',
            );
          }
          expect(rig.observer.pushes, pushes, reason: reason);
          expect(rig.observer.pops + rig.observer.removes, 1, reason: reason);
          await tester.pumpWidget(const SizedBox());
        }
      }
    },
  );
}

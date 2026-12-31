import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_session.dart';
import 'support/vertical_scrollable.dart';

const _forbidden = 'urn:stube:problem:forbidden';
const _notFound = 'urn:stube:problem:not-found';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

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

const _heading = 'photos-library-month-heading';
const _region = 'photos-library-region';

List<int> _png() => base64.decode(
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

  void fail(PhotosTimelineBucketItem item, String type, int status) =>
      _pending[item.id]!.removeLast().completeError(
        StubeProblem(type: type, title: 'Synthetic', status: status),
      );
}

class _Observer extends NavigatorObserver {
  /// Runs on the first route leaving after it was armed, before any pump.
  VoidCallback? onLeave;

  void _leave() {
    final run = onLeave;
    onLeave = null;
    run?.call();
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) => _leave();

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) =>
      _leave();
}

/// One primary-focus change, judged when it happened.
class _Focus {
  const _Focus(this.label, this.stale);
  final String label;
  final bool stale;
  @override
  String toString() => '$label${stale ? ' (STALE)' : ''}';
}

class _Rig {
  _Rig(this.tester);

  final WidgetTester tester;
  final client = _Client();
  final driver = PhotosLibraryStillPreviewDriver();
  final observer = _Observer();
  final months = <PhotosLibraryMonthLoader>[];
  final thumbnails = <PhotosLibraryThumbnailLoader>[];
  final deniedThumbnails = <String>{};
  final focusLog = <_Focus>[];
  final retiredScopes = <FocusScopeNode>[];
  final onCreateLoader = <VoidCallback>[];
  final navigator = GlobalKey<NavigatorState>();
  Key? screenKey;
  var active = true;
  var refreshRequest = 0;
  var padded = false;
  var twoMonths = false;
  var itemCount = 3;
  var failOlder = false;
  var indexForbidden = false;
  var indexFails = false;
  var holdIndex = false;
  var gridRequests = 0;

  Future<AccountSession> session(String account) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-safe-target'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    return librarySession(tester, locks, account: account);
  }

  PhotosThumbnailFetch _fetchFor(AccountSession session) {
    final grid = OwnerAlbumContentsClient(
      session: session,
      httpClient: http_testing.MockClient((request) async {
        gridRequests++;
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

  Widget _screen(AccountSession session) => PhotosLibraryScreen(
    key: screenKey,
    session: session,
    stillPreviewDriver: driver,
    refreshRequest: refreshRequest,
    isSessionActive: (_) => active,
    createLoader: (_) {
      for (final probe in onCreateLoader) {
        probe();
      }
      final held = holdIndex;
      final loader = PhotosLibraryMonthLoader(
        readBuckets: () async {
          if (held) await Completer<void>().future;
          if (indexForbidden) {
            throw StubeProblem(
              type: _forbidden,
              title: 'Synthetic',
              status: 403,
            );
          }
          if (indexFails) {
            throw StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Synthetic',
              status: 500,
            );
          }
          return PhotosTimelineBucketList.fromJson({
            'buckets': [
              {'count': 3, 'etag': 'e1', 'key': '2026-04'},
              if (twoMonths) {'count': 3, 'etag': 'e2', 'key': '2026-03'},
            ],
          });
        },
        readMonth: (key) async {
          if (failOlder && key == '2026-03') {
            throw StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Synthetic',
              status: 500,
            );
          }
          final first = key == '2026-03' ? 1000 : 0;
          return PhotosTimelineBucketContents.fromJson({
            'items': [for (var n = 0; n < itemCount; n++) _itemJson(first + n)],
          });
        },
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

  Widget app(
    AccountSession session, {
    bool keyed = false,
    bool chrome = false,
  }) {
    final screen = _screen(session);
    return MaterialApp(
      theme: StubeTheme.light(),
      navigatorKey: navigator,
      navigatorObservers: [observer],
      home: keyed || chrome
          ? PhotosLibraryNavigation(
              key: keyed ? ObjectKey(session) : null,
              library: screen,
              albums: const SizedBox.shrink(),
              accountName: 'Synthetic',
              onAccount: () {},
            )
          : Scaffold(
              body: padded ? Padding(padding: .zero, child: screen) : screen,
            ),
    );
  }

  Finder tile(PhotosTimelineBucketItem item) =>
      find.byKey(ValueKey('photos-library-item-${item.id}'));

  /// The focus node the tile's own control owns.
  FocusNode tileNode(PhotosTimelineBucketItem item) => Focus.of(
    tester.element(
      find.descendant(of: tile(item), matching: find.byType(StubeMediaTile)),
    ),
  );

  /// The grid's focus scope: the nearest scope above any tile.
  FocusScopeNode gridScope([PhotosTimelineBucketItem? item]) =>
      FocusScope.of(tester.element(tile(item ?? _a)));

  bool get viewerOpen => find
      .byType(PhotosLibraryStillPreview, skipOffstage: false)
      .evaluate()
      .isNotEmpty;

  bool _stale(FocusNode node) {
    var tileKey = false;
    node.context?.visitAncestorElements((e) {
      final key = e.widget.key;
      if (key is ValueKey<String> &&
          key.value.startsWith('photos-library-item-')) {
        tileKey = true;
        return false;
      }
      return true;
    });
    return tileKey || retiredScopes.any((s) => node.ancestors.contains(s));
  }

  void _onFocus() {
    final node = FocusManager.instance.primaryFocus;
    if (node == null) return;
    focusLog.add(_Focus(node.debugLabel ?? '$node', _stale(node)));
  }

  Future<void> mount(
    AccountSession session, {
    bool keyed = false,
    bool chrome = false,
  }) async {
    await tester.pumpWidget(app(session, keyed: keyed, chrome: chrome));
    await settle(tester, done: () => tile(_a).evaluate().isNotEmpty);
  }

  /// Seeds a real remembered focus on [item], opens it with Enter, and logs
  /// every primary-focus change from here on.
  Future<FocusScopeNode> open(
    PhotosTimelineBucketItem item, {
    bool moved = false,
  }) async {
    final node = tileNode(item)..requestFocus();
    await tester.pump();
    expect(node.hasPrimaryFocus, isTrue, reason: 'the source tile is focused');
    final scope = gridScope(item);
    retiredScopes.add(scope);
    FocusManager.instance
      ..removeListener(_onFocus)
      ..addListener(_onFocus);
    addTearDown(() => FocusManager.instance.removeListener(_onFocus));
    final before = client.requests.length;
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester, done: () => client.requests.length == before + 1);
    expect(client.requests.last, item.id, reason: 'Enter opened the viewer');
    if (moved) {
      expect(driver.debugMoveStillPreview(.next), isTrue);
      await settle(tester, done: () => client.requests.length == before + 2);
    }
    return scope;
  }

  PhotosTimelineBucketItem get current =>
      client.requests.last == _b.id ? _b : _a;

  Future<void> cover(String name) async {
    unawaited(
      navigator.currentState!.push<void>(
        MaterialPageRoute<void>(
          builder: (_) => Scaffold(
            body: ElevatedButton(
              autofocus: true,
              onPressed: () {},
              child: Text(name),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(coverFocus(name).hasPrimaryFocus, isTrue);
  }

  FocusNode coverFocus(String name) =>
      Focus.of(tester.element(find.text(name)));

  Future<void> uncover(String name) async {
    expect(
      coverFocus(name).hasPrimaryFocus,
      isTrue,
      reason: '$name kept focus',
    );
    navigator.currentState!.pop();
    await tester.pumpAndSettle();
  }

  Future<void> denyOnGrid(
    AccountSession session,
    PhotosTimelineBucketItem item,
  ) async {
    final months = this.months.last;
    final accepted = months.captureAcceptedMonth('2026-04')!;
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
  }

  /// Pumps until the viewer's route is gone.
  Future<void> untilClosed() async {
    for (var i = 0; i < 80 && viewerOpen; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(viewerOpen, isFalse);
  }

  void expectNoStaleFocus([String? reason]) => expect(
    focusLog.where((entry) => entry.stale),
    isEmpty,
    reason: '${reason ?? ''} log: $focusLog',
  );

  /// Focus went to [target] once and never to a tile, and the heading sits in
  /// the live scope, which is enabled by then.
  void expectSafeTarget(String target, String why) {
    expectNoStaleFocus(why);
    final moves = [
      for (final e in focusLog)
        if (e.label == _heading || e.label == _region) e.label,
    ];
    expect(moves, [target], reason: '$why: one move, log $focusLog');
    final node = FocusManager.instance.primaryFocus;
    expect(node?.debugLabel, target, reason: '$why: the target holds focus');
    if (target == _heading) {
      expect(node!.enclosingScope!.canRequestFocus, isTrue, reason: why);
      expect(retiredScopes, isNot(contains(node.enclosingScope)), reason: why);
    }
  }

  /// No safe target has taken focus.
  void expectNoTarget(String why) => expect(
    [for (final e in focusLog) e.label],
    isNot(anyOf(contains(_heading), contains(_region))),
    reason: '$why: nothing moved, log $focusLog',
  );

  /// The announcements made since the last call, in order.
  List<String> said() => [
    for (final a in tester.takeAnnouncements()) a.message,
  ];

  /// A tile of the replacement scope takes actual primary focus.
  Future<void> expectReplacementTakesFocus(
    FocusScopeNode old,
    PhotosTimelineBucketItem item,
  ) async {
    final scope = gridScope(item);
    expect(identical(scope, old), isFalse, reason: 'the scope was replaced');
    expect(scope.canRequestFocus, isTrue);
    final node = tileNode(item)..requestFocus();
    await tester.pump();
    expect(node.hasPrimaryFocus, isTrue, reason: 'a replacement tile focuses');
  }
}

void main() {
  /// The viewer's retire callback, as the Library handed it to the viewer.
  VoidCallback retireCallback(WidgetTester tester) => tester
      .widget<PhotosLibraryStillPreview>(find.byType(PhotosLibraryStillPreview))
      .onAutomaticRetire;

  const causes = ['403', '404', '401', 'grid'];
  testWidgets(
    'photos_library_still_auto_dismissal_never_refocuses_a_tile_later',
    (tester) async {
      platform(TargetPlatform.android);
      for (final cause in causes) {
        for (final moved in [false, true]) {
          for (final covers in [0, 1, 2]) {
            for (final refresh in [false, true]) {
              final label =
                  '$cause moved=$moved covers=$covers refresh=$refresh';
              final rig = _Rig(tester);
              final session = await rig.session('never-$cause');
              await rig.mount(session);
              final old = await rig.open(_a, moved: moved);
              var disabledAtLeave = true;
              if (covers >= 1) await rig.cover('c1');
              if (covers == 2) await rig.cover('c2');
              rig.observer.onLeave = () =>
                  disabledAtLeave = !old.canRequestFocus;

              final item = rig.current;
              if (cause == 'grid') {
                await rig.denyOnGrid(session, item);
              } else {
                final status = int.parse(cause);
                final type = switch (status) {
                  403 => _forbidden,
                  404 => _notFound,
                  _ => _unauthenticated,
                };
                rig.client.fail(item, type, status);
              }
              await rig.untilClosed();
              if (refresh) {
                rig.refreshRequest++;
                await tester.pumpWidget(rig.app(session));
                await settle(tester);
              }
              if (covers == 2) await rig.uncover('c2');
              if (covers >= 1) await rig.uncover('c1');
              await tester.pumpAndSettle();
              rig.expectNoStaleFocus(label);
              expect(
                disabledAtLeave,
                isTrue,
                reason: '$label: disabled before the pop',
              );
              expect(old.canRequestFocus, isFalse, reason: label);
              if (cause != '401') {
                await rig.expectReplacementTakesFocus(old, _c);
              }
              await tester.pumpWidget(const SizedBox());
            }
          }
        }
      }
    },
    timeout: const Timeout(Duration(minutes: 8)),
  );

  testWidgets(
    'photos_library_still_automatic_retire_disables_stale_scope_when_session_inactive_without_invalidate',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('inactive');
      await rig.mount(session);
      final old = await rig.open(_a);
      var disabledAtLeave = false;
      rig.observer.onLeave = () => disabledAtLeave = !old.canRequestFocus;

      // A loader notification re-checks ownership; the screen is not rebuilt
      // and its ownership counter does not move.
      rig.active = false;
      final months = rig.months.last;
      months.removeAcceptedItem(months.captureAcceptedMonth('2026-04')!, _c);
      expect(old.canRequestFocus, isFalse, reason: 'disabled before any pump');
      await rig.untilClosed();
      expect(disabledAtLeave, isTrue, reason: 'disabled before the pop');
      rig.expectNoStaleFocus();
      rig.active = true;
      await tester.pumpWidget(rig.app(session));
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      await rig.expectReplacementTakesFocus(old, _a);
    },
  );

  testWidgets('photos_library_still_stale_callback_after_epoch_moved_is_noop', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    final rig = _Rig(tester);
    final session = await rig.session('stale');
    await rig.mount(session);
    final first = await rig.open(_a);
    final callback = retireCallback(tester);
    rig.client.fail(_a, _forbidden, 403);
    await rig.untilClosed();
    await tester.pumpAndSettle();
    final second = rig.gridScope(_b);
    expect(identical(first, second), isFalse, reason: 'epoch 1 is live');

    callback();
    callback();
    await tester.pumpAndSettle();
    expect(second.canRequestFocus, isTrue, reason: 'a stale callback is inert');
    expect(identical(rig.gridScope(_b), second), isTrue, reason: 'no rebump');
    await rig.expectReplacementTakesFocus(first, _b);
  });

  testWidgets(
    'photos_library_still_session_replacement_during_build_disables_old_scope_and_replaces_it',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final first = await rig.session('first');
      final second = await rig.session('second');
      await rig.mount(first);
      final old = await rig.open(_a);
      // The screen's didUpdateWidget builds the new loader after it revoked.
      var disabledInBuild = false;
      rig.onCreateLoader.add(() => disabledInBuild = !old.canRequestFocus);

      await tester.pumpWidget(rig.app(second));
      expect(disabledInBuild, isTrue, reason: 'disabled during the build');
      expect(old.canRequestFocus, isFalse);
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      rig.expectNoStaleFocus();
      await rig.expectReplacementTakesFocus(old, _a);
    },
  );

  testWidgets(
    'photos_library_still_keyed_session_replacement_never_restores_old_tile',
    (tester) async {
      // The keyed tree is the one signed_in_screen.dart builds: ObjectKey(session).
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final first = await rig.session('first');
      final second = await rig.session('second');
      await rig.mount(first, keyed: true);
      final old = await rig.open(_a);

      await tester.pumpWidget(rig.app(second, keyed: true));
      expect(old.canRequestFocus, isFalse, reason: 'deactivate disabled it');
      await rig.untilClosed();
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      rig.expectNoStaleFocus();
      expect(
        tester.takeException(),
        isNull,
        reason: 'dispose skipped the bump',
      );
      await rig.expectReplacementTakesFocus(old, _a);
    },
  );

  testWidgets(
    'photos_library_still_rebuild_before_bump_does_not_reenable_old_node',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('rebuild');
      await rig.mount(session);
      final old = await rig.open(_a);
      // Registered before the retirement, so it runs before the bump, after the
      // build that the rebuild below forces in the same frame.
      var enabledAfterRebuild = true;
      var oldNodeStillMounted = false;
      tester.binding.addPostFrameCallback((_) {
        enabledAfterRebuild = old.canRequestFocus;
        oldNodeStillMounted = old.parent != null;
      });
      rig.client.fail(_a, _forbidden, 403);
      await tester.pumpWidget(rig.app(session));
      expect(oldNodeStillMounted, isTrue, reason: 'rebuilt before the bump');
      expect(
        enabledAfterRebuild,
        isFalse,
        reason: 'a rebuild did not re-enable',
      );
      await rig.untilClosed();
      await settle(tester, done: () => rig.tile(_b).evaluate().isNotEmpty);
      rig.expectNoStaleFocus();
      await rig.expectReplacementTakesFocus(old, _b);
    },
  );

  testWidgets(
    'photos_library_still_same_session_inactive_disables_and_replaces',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('same');
      await rig.mount(session);
      final old = await rig.open(_a);

      rig.active = false;
      await tester.pumpWidget(rig.app(session));
      expect(old.canRequestFocus, isFalse);
      await rig.untilClosed();
      rig.active = true;
      await tester.pumpWidget(rig.app(session));
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      rig.expectNoStaleFocus();
      await rig.expectReplacementTakesFocus(old, _a);
    },
  );

  testWidgets(
    'photos_library_still_library_unmounted_before_bump_does_nothing',
    (tester) async {
      platform(TargetPlatform.android);
      for (final whileOpen in [false, true]) {
        final rig = _Rig(tester);
        final session = await rig.session('unmount');
        await rig.mount(session);
        final old = await rig.open(_a);
        if (!whileOpen) rig.client.fail(_a, _forbidden, 403);
        // Unmounting runs dispose, which revokes the viewer, before the bump.
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
        expect(old.canRequestFocus, isFalse, reason: 'whileOpen=$whileOpen');
        expect(
          tester.takeException(),
          isNull,
          reason: 'no setState after dispose',
        );
        rig.expectNoStaleFocus();
      }
    },
  );

  testWidgets(
    'photos_library_still_benign_month_load_and_manual_back_leave_grid_scope_focusable',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)..twoMonths = true;
      final session = await rig.session('benign');
      await rig.mount(session);
      final scope = await rig.open(_a);

      unawaited(rig.months.last.loadMonth('2026-03'));
      await tester.pump();
      await tester.pump();
      expect(rig.viewerOpen, isTrue, reason: 'a month load keeps the viewer');
      expect(scope.canRequestFocus, isTrue);

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      expect(scope.canRequestFocus, isTrue, reason: 'manual Back is benign');
      expect(identical(rig.gridScope(_a), scope), isTrue, reason: 'not bumped');
      expect(rig.tileNode(_a).hasPrimaryFocus, isTrue, reason: 'Back restores');

      // An automatic retirement afterwards still disables and replaces it.
      rig.focusLog.clear();
      await rig.open(_a);
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      expect(scope.canRequestFocus, isFalse);
      await rig.expectReplacementTakesFocus(scope, _b);
    },
  );

  testWidgets(
    'photos_library_tiles_remain_focusable_after_load_refresh_and_reparent_without_viewer',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)..screenKey = GlobalKey();
      final session = await rig.session('plain');
      Future<void> expectFocusable(String when) async {
        final scope = rig.gridScope(_b);
        expect(scope.canRequestFocus, isTrue, reason: when);
        final node = rig.tileNode(_b)..requestFocus();
        await tester.pump();
        expect(node.hasPrimaryFocus, isTrue, reason: when);
        expect(scope.canRequestFocus, isTrue, reason: when);
      }

      await rig.mount(session);
      await expectFocusable('first load');
      rig.refreshRequest++;
      await tester.pumpWidget(rig.app(session));
      await settle(tester, done: () => rig.tile(_b).evaluate().isNotEmpty);
      await expectFocusable('refresh');
      rig.padded = true;
      await tester.pumpWidget(rig.app(session));
      await tester.pump();
      await expectFocusable('reparent');
    },
  );

  bool inGrid(FocusNode? node) =>
      node != null &&
      node.ancestors.any((a) => a.debugLabel == 'photos-library-grid');

  bool inNavigation(FocusNode? node) {
    var found = false;
    node?.context?.visitAncestorElements((e) {
      found = e.widget.runtimeType.toString() == '_IndicatorInkWell';
      return !found;
    });
    return found;
  }

  Future<void> key(
    WidgetTester tester,
    LogicalKeyboardKey k, {
    bool shift = false,
  }) async {
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(k);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  }

  testWidgets(
    'photos_library_still_grid_scope_lets_tab_shift_tab_and_arrows_leave_the_grid',
    (tester) async {
      platform(TargetPlatform.android);
      for (final replaced in [false, true]) {
        final rig = _Rig(tester);
        final session = await rig.session('tab');
        await rig.mount(session, chrome: true);
        if (replaced) {
          await rig.open(_a);
          rig.client.fail(_a, _forbidden, 403);
          await rig.untilClosed();
          await tester.pumpAndSettle();
        }
        final first = replaced ? _b : _a;
        final label = 'replaced=$replaced';
        final account = Focus.of(
          tester.element(
            find.descendant(
              of: find.byTooltip('Account'),
              matching: find.byType(CircleAvatar),
            ),
          ),
        );
        Future<FocusNode?> press(
          PhotosTimelineBucketItem from,
          LogicalKeyboardKey k, {
          bool shift = false,
        }) async {
          rig.tileNode(from).requestFocus();
          await tester.pump();
          expect(
            rig.tileNode(from).hasPrimaryFocus,
            isTrue,
            reason:
                '$label: ${replaced ? 'replacement' : 'initial'} scope, '
                'tile ${from.id} must hold focus before ${k.keyLabel}'
                '${shift ? ' with Shift' : ''}; '
                'primaryFocus is ${FocusManager.instance.primaryFocus}',
          );
          await key(tester, k, shift: shift);
          return FocusManager.instance.primaryFocus;
        }

        var node = await press(_c, LogicalKeyboardKey.tab);
        expect(inGrid(node), isFalse, reason: '$label: Tab from the last tile');
        // Tab starts over: the rail, then the bar with Go to month and Account.
        expect(inNavigation(node), isTrue, reason: '$label: Tab starts over');
        while (inNavigation(FocusManager.instance.primaryFocus)) {
          await key(tester, LogicalKeyboardKey.tab);
        }
        await key(tester, LogicalKeyboardKey.tab);
        expect(
          account.hasPrimaryFocus,
          isTrue,
          reason: '$label: Tab reaches Account',
        );
        node = await press(first, LogicalKeyboardKey.tab, shift: true);
        final select = Focus.of(tester.element(find.text('Select')));
        expect(node, select, reason: '$label: Shift+Tab reaches Select');
        await key(tester, LogicalKeyboardKey.tab, shift: true);
        expect(
          account.hasPrimaryFocus,
          isTrue,
          reason: '$label: Shift+Tab reaches the bar',
        );
        await key(tester, LogicalKeyboardKey.tab, shift: true);
        await key(tester, LogicalKeyboardKey.tab, shift: true);
        expect(
          inNavigation(FocusManager.instance.primaryFocus),
          isTrue,
          reason: '$label: Shift+Tab reaches navigation',
        );
        node = await press(_c, LogicalKeyboardKey.arrowUp);
        expect(node, select, reason: '$label: Up reaches Select');
        await key(tester, LogicalKeyboardKey.arrowUp);
        expect(
          FocusManager.instance.primaryFocus,
          Focus.of(tester.element(find.byIcon(Icons.calendar_month_outlined))),
          reason: '$label: Up reaches the bar, at Go to month above Select',
        );
        node = await press(first, LogicalKeyboardKey.arrowLeft);
        expect(
          inGrid(node),
          isFalse,
          reason: '$label: Left from the first tile',
        );
        expect(
          inNavigation(node),
          isTrue,
          reason: '$label: Left reaches navigation',
        );
        node = await press(first, LogicalKeyboardKey.arrowUp);
        expect(
          node,
          select,
          reason: '$label: Up from the first tile reaches Select',
        );
        await key(tester, LogicalKeyboardKey.arrowUp);
        expect(
          inGrid(FocusManager.instance.primaryFocus),
          isFalse,
          reason: '$label: Up leaves Select',
        );
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets(
    'photos_library_still_month_retry_takes_focus_after_the_grid_scope_is_replaced',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)
        ..twoMonths = true
        ..failOlder = true;
      final session = await rig.session('status');
      await rig.mount(session);
      final retry = find.widgetWithText(TextButton, 'Retry');
      await settle(tester, done: () => retry.evaluate().isNotEmpty);
      expect(retry, findsOneWidget, reason: 'the month failed');

      final old = await rig.open(_a);
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      expect(old.canRequestFocus, isFalse);
      final button = Focus.of(
        tester.element(
          find.descendant(of: retry, matching: find.text('Retry')),
        ),
      )..requestFocus();
      await tester.pump();
      expect(
        button.hasPrimaryFocus,
        isTrue,
        reason: 'Retry takes focus after it',
      );
    },
  );

  testWidgets(
    'photos_library_still_grid_scope_leaves_status_retry_outside_and_focusable',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final session = await rig.session('full-status');
      await rig.mount(session);
      final old = await rig.open(_a);
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      expect(old.canRequestFocus, isFalse);

      rig.indexFails = true;
      rig.refreshRequest++;
      await tester.pumpWidget(rig.app(session));
      final retry = find.widgetWithText(FilledButton, 'Retry');
      await settle(tester, done: () => retry.evaluate().isNotEmpty);
      expect(
        FocusScope.of(tester.element(retry)).debugLabel,
        isNot('photos-library-grid'),
        reason: 'Retry sits outside the grid scope',
      );
      final button = Focus.of(
        tester.element(
          find.descendant(of: retry, matching: find.text('Retry')),
        ),
      )..requestFocus();
      await tester.pump();
      expect(
        button.hasPrimaryFocus,
        isTrue,
        reason: 'Retry takes focus after it',
      );
    },
  );

  testWidgets(
    'photos_library_still_grid_scope_replacement_keeps_the_scroll_offset',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)..itemCount = 60;
      final session = await rig.session('scroll');
      await rig.mount(session);
      final source = PhotosTimelineBucketItem.fromJson(_itemJson(9));
      await tester.dragUntilVisible(
        rig.tile(source),
        verticalScrollable.first,
        const Offset(0, -150),
      );
      await tester.pumpAndSettle();
      final scrollable = tester.state<ScrollableState>(
        verticalScrollable.first,
      );
      final offset = scrollable.position.pixels;
      expect(offset, greaterThan(0), reason: 'the grid is scrolled');

      final old = await rig.open(source);
      // A cover keeps the safe target from moving the offset meanwhile.
      await rig.cover('c1');
      rig.client.fail(source, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      final live = tester.state<ScrollableState>(
        find.byType(Scrollable, skipOffstage: false).first,
      );
      expect(live.mounted, isTrue, reason: 'the scroll view is still mounted');
      expect(identical(live, scrollable), isTrue, reason: 'it was reparented');
      expect(live.position.pixels, offset, reason: 'the offset survives');
      await rig.uncover('c1');
      await rig.expectReplacementTakesFocus(old, _c);
    },
  );

  testWidgets(
    'photos_library_still_retired_grid_scopes_are_disposed_once_after_replacement',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)..itemCount = 5;
      final session = await rig.session('lifetime');
      await rig.mount(session);
      final items = [
        for (var n = 0; n < 5; n++)
          PhotosTimelineBucketItem.fromJson(_itemJson(n)),
      ];
      final retired = <FocusScopeNode>[];
      for (final item in items.take(3)) {
        final old = await rig.open(item);
        rig.client.fail(item, _forbidden, 403);
        await rig.untilClosed();
        await tester.pumpAndSettle();
        retired.add(old);
        await rig.expectReplacementTakesFocus(old, items.last);
      }
      for (final node in retired) {
        expect(
          () => node.addListener(() {}),
          throwsFlutterError,
          reason: 'every retired scope is disposed once it has detached',
        );
      }
      // The screen disposes in the frame after the bump, before the retired
      // scope's own post-frame disposal: that disposal must not be a second one.
      await rig.open(items[3]);
      rig.client.fail(items[3], _forbidden, 403);
      await tester.pump();
      await tester.pumpWidget(const SizedBox());
      expect(
        tester.takeException(),
        isNull,
        reason: 'dispose is not a second one',
      );
    },
  );

  for (final cause in [
    'session',
    'account',
    'access',
    'refresh_generation',
    'accepted_token',
    'quarantine',
    'unauthenticated',
  ]) {
    testWidgets(
      'photos_library_still_auto_dismissal_${cause}_focuses_safe_target',
      (tester) async {
        platform(TargetPlatform.android);
        for (final (moved, covered) in [
          (false, false),
          (true, false),
          (false, true),
          (true, true),
        ]) {
          final label = '$cause moved=$moved covered=$covered';
          final semantics = tester.ensureSemantics();
          final rig = _Rig(tester);
          final session = await rig.session('cause');
          await rig.mount(session);
          final old = await rig.open(_a, moved: moved);
          final item = rig.current;
          if (covered) await rig.cover('c1');
          rig.said();
          switch (cause) {
            case 'session' || 'account':
              final next = await rig.session(
                cause == 'session' ? 'cause' : 'x',
              );
              await tester.pumpWidget(rig.app(next));
            case 'access':
              rig.indexForbidden = true;
              unawaited(rig.months.last.loadLatest());
              await tester.pump();
            case 'refresh_generation':
              rig.refreshRequest++;
              await tester.pumpWidget(rig.app(session));
            case 'accepted_token':
              unawaited(rig.months.last.loadLatest());
              await tester.pump();
            case 'quarantine':
              await rig.denyOnGrid(session, item);
            default:
              rig.client.fail(item, _unauthenticated, 401);
          }
          await rig.untilClosed();
          await settle(tester);
          await tester.pumpAndSettle();
          if (covered) {
            rig.expectNoTarget(label);
            expect(rig.said(), isEmpty, reason: '$label: silent while covered');
            if (cause == 'unauthenticated') {
              const text = 'Sign in again to view your library.';
              expect(
                find.text(text, skipOffstage: false),
                findsOneWidget,
                reason: '$label: built while covered',
              );
              final exposed = <String>[];
              void walk(SemanticsNode node) {
                if (node.label.contains(text)) exposed.add(node.label);
                node.visitChildren((child) {
                  walk(child);
                  return true;
                });
              }

              walk(
                tester
                    .binding
                    .renderViews
                    .first
                    .owner!
                    .semanticsOwner!
                    .rootSemanticsNode!,
              );
              expect(exposed, isEmpty, reason: '$label: not exposed covered');
            }
            await rig.uncover('c1');
          }
          final status = cause == 'access' || cause == 'unauthenticated';
          rig.expectSafeTarget(status ? _region : _heading, label);
          expect(old.canRequestFocus, isFalse, reason: label);
          final unauthenticated = cause == 'unauthenticated';
          expect(
            rig.said(),
            unauthenticated ? isEmpty : ['Preview closed'],
            reason: '$label: exactly one neutral announcement, none after 401',
          );
          if (unauthenticated) {
            expectLiveNotice(tester, 'Sign in again to view your library.');
          }
          await tester.pump(const Duration(seconds: 2));
          expect(rig.said(), isEmpty, reason: '$label: nothing repeats');
          semantics.dispose();
          await tester.pumpWidget(const SizedBox());
        }
      },
    );
  }

  testWidgets(
    'photos_library_still_month_heading_is_focusable_but_not_a_tab_stop',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('heading'));
      final heading = Focus.of(
        tester.element(
          find.byKey(const ValueKey('photos-library-month-heading')),
        ),
      );
      expect(heading.debugLabel, _heading);
      expect(heading.canRequestFocus && heading.skipTraversal, isTrue);
      heading.requestFocus();
      await tester.pump();
      expect(heading.hasPrimaryFocus, isTrue, reason: 'focusable by code');
      rig.tileNode(_a).requestFocus();
      await tester.pump();
      final stops = <String?>[];
      for (final shift in [true, true, false, false, false, false]) {
        if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        stops.add(FocusManager.instance.primaryFocus?.debugLabel);
      }
      expect(stops, isNot(contains(_heading)), reason: 'never a tab stop');
    },
  );

  testWidgets(
    'photos_library_still_auto_dismissal_with_invalid_library_moves_nothing_now_or_later',
    (tester) async {
      platform(TargetPlatform.android);
      for (final keyed in [false, true]) {
        final rig = _Rig(tester);
        final first = await rig.session('invalid');
        await rig.mount(first, keyed: keyed);
        await rig.open(_a);
        rig.said();
        if (keyed) {
          // The old Library is disposed; the new one is not the dismissed one.
          await tester.pumpWidget(
            rig.app(await rig.session('invalid-2'), keyed: true),
          );
        } else {
          rig.active = false;
          await tester.pumpWidget(rig.app(first));
        }
        await rig.untilClosed();
        await settle(tester);
        rig.active = true;
        await tester.pumpWidget(rig.app(first, keyed: keyed));
        await tester.pump(const Duration(seconds: 2));
        rig.expectNoTarget('keyed=$keyed: now or later');
        expect(rig.said(), isEmpty, reason: 'keyed=$keyed: silent throughout');
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets('photos_library_still_safe_target_is_made_visible', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    // 5: fully visible; 30: partly clipped; 100 and 3000: far above.
    for (final offset in [5.0, 30.0, 100.0, 3000.0]) {
      final rig = _Rig(tester)..itemCount = 60;
      await rig.mount(await rig.session('visible'));
      await rig.open(_a);
      final scrolled = find
          .descendant(
            of: find.byType(PhotosLibraryScreen),
            matching: verticalScrollable,
          )
          .first;
      tester.state<ScrollableState>(scrolled).position.jumpTo(offset);
      await tester.pump();
      final heading = find.byKey(
        const ValueKey('photos-library-month-heading'),
      );
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await settle(tester);
      rig.expectSafeTarget(_heading, 'offset $offset');
      final live = tester.state<ScrollableState>(scrolled);
      final view = tester.getRect(scrolled);
      final box = tester.getRect(heading);
      expect(box.top, greaterThanOrEqualTo(view.top), reason: '$offset: top');
      expect(box.bottom, lessThanOrEqualTo(view.bottom), reason: '$offset');
      if (offset == 5) {
        expect(live.position.pixels, 5, reason: 'visible: offset unchanged');
      } else {
        // At most the heading's own top padding above it.
        expect(
          box.top - view.top,
          lessThanOrEqualTo(16.5),
          reason: '$offset: no further',
        );
      }
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets(
    'photos_library_still_stale_retire_callback_after_epoch_moved_does_not_move_focus_or_scroll',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester)..itemCount = 60;
      await rig.mount(await rig.session('stale'));
      await rig.open(_a);
      final stale = retireCallback(tester);
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await settle(tester);
      final scrolled = find
          .descendant(
            of: find.byType(PhotosLibraryScreen),
            matching: verticalScrollable,
          )
          .first;
      tester.state<ScrollableState>(scrolled).position.jumpTo(100);
      await tester.pump();
      final node = rig.tileNode(_c)..requestFocus();
      await tester.pump();
      expect(node.hasPrimaryFocus, isTrue);
      final offset = tester.state<ScrollableState>(scrolled).position.pixels;

      stale();
      stale();
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus, same(node));
      expect(tester.state<ScrollableState>(scrolled).position.pixels, offset);
    },
  );

  testWidgets(
    'photos_library_still_safe_target_never_focuses_a_detached_heading',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      final first = await rig.session('detached');
      await rig.mount(first);
      await rig.open(_a);
      final second = await rig.session('detached-2');
      final third = await rig.session('detached-3');
      // The replacement is still reading its index, so no heading is built.
      rig.holdIndex = true;
      await tester.pumpWidget(rig.app(second));
      await rig.untilClosed();
      await settle(tester, done: () => false);
      expect(tester.takeException(), isNull);
      rig.expectSafeTarget(_region, 'the detached heading falls back');
      rig.holdIndex = false;
      await tester.pumpWidget(rig.app(third));
      await settle(tester, done: () => rig.tile(_a).evaluate().isNotEmpty);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(
        [for (final e in rig.focusLog) e.label],
        isNot(contains(_heading)),
        reason: 'a detached heading takes no focus, now or when reattached',
      );
    },
  );

  testWidgets(
    'photos_library_still_safe_target_waits_for_the_replacement_scope',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('order'));
      final old = await rig.open(_a);
      await rig.cover('c1');
      rig.client.fail(_a, _forbidden, 403);
      await tester.idle();
      // The eligible moment comes before the replacement scope was built.
      rig.navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(old.canRequestFocus, isFalse);
      rig.expectSafeTarget(_heading, 'pop before the replacement scope');
    },
  );

  testWidgets(
    'photos_library_still_auto_dismissal_makes_one_neutral_announcement',
    (tester) async {
      platform(TargetPlatform.android);
      for (final moved in [false, true]) {
        final rig = _Rig(tester);
        await rig.mount(await rig.session('say'));
        await rig.open(_a, moved: moved);
        rig.said();
        rig.client.fail(rig.current, _forbidden, 403);
        final heard = <String>[];
        for (var i = 0; i < 40 && heard.isEmpty; i++) {
          await tester.pump(const Duration(milliseconds: 100));
          heard.addAll(rig.said());
          if (heard.isNotEmpty) {
            expect(
              rig.viewerOpen,
              isFalse,
              reason: 'said after the route left',
            );
          }
        }
        await tester.pumpAndSettle();
        heard.addAll(rig.said());
        expect(heard, ['Preview closed'], reason: 'moved=$moved: one, neutral');
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets(
    'photos_library_still_auto_dismissal_401_announces_only_the_reauthentication_status',
    (tester) async {
      platform(TargetPlatform.android);
      for (final moved in [false, true]) {
        final rig = _Rig(tester);
        await rig.mount(await rig.session('say401'));
        final semantics = tester.ensureSemantics();
        await rig.open(_a, moved: moved);
        rig.said();
        rig.client.fail(rig.current, _unauthenticated, 401);
        await rig.untilClosed();
        await settle(tester);
        await tester.pumpAndSettle();
        expectLiveNotice(tester, 'Sign in again to view your library.');
        expect(rig.said(), isEmpty, reason: 'moved=$moved: no explicit speech');
        semantics.dispose();
        await tester.pumpWidget(const SizedBox());
      }
    },
  );

  testWidgets(
    'photos_library_still_covering_route_pop_401_announces_reauthentication_once_at_pop',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('cover401'));
      await rig.open(_a);
      await rig.cover('c1');
      rig.said();
      rig.client.fail(_a, _unauthenticated, 401);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      expect(
        find.text('Sign in again to view your library.', skipOffstage: false),
        findsOneWidget,
        reason: 'built while covered',
      );
      expect(rig.said(), isEmpty, reason: 'nothing is announced while covered');
      final semantics = tester.ensureSemantics();
      await rig.uncover('c1');
      expectLiveNotice(tester, 'Sign in again to view your library.');
      expect(rig.said(), isEmpty, reason: 'the live region is the only voice');
      rig.expectSafeTarget(_region, 'the reauthentication status');
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_library_still_auto_dismissal_under_covering_route_keeps_its_focus',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('keeps'));
      await rig.open(_a);
      await rig.cover('c1');
      rig.said();
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      await tester.pump(const Duration(seconds: 2));
      expect(rig.coverFocus('c1').hasPrimaryFocus, isTrue);
      rig.expectNoTarget('while covered');
      rig.expectNoStaleFocus('while covered');
      expect(rig.said(), isEmpty, reason: 'nothing is announced while covered');
    },
  );

  testWidgets(
    'photos_library_still_covering_route_pop_after_dismissal_focuses_safe_target_once',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('once'));
      await rig.open(_a);
      await rig.cover('c1');
      rig.said();
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      await rig.uncover('c1');
      await tester.pump(const Duration(seconds: 2));
      rig.expectSafeTarget(_heading, 'at the pop');
      expect(rig.said(), ['Preview closed'], reason: 'once, at the pop');
    },
  );

  testWidgets(
    'photos_library_still_covering_route_pop_with_another_route_on_top_moves_nothing_now_or_later',
    (tester) async {
      platform(TargetPlatform.android);
      final rig = _Rig(tester);
      await rig.mount(await rig.session('nested'));
      await rig.open(_a);
      await rig.cover('c1');
      await rig.cover('c2');
      rig.said();
      rig.client.fail(_a, _forbidden, 403);
      await rig.untilClosed();
      await tester.pumpAndSettle();
      await rig.uncover('c2');
      expect(rig.coverFocus('c1').hasPrimaryFocus, isTrue, reason: 'c1 on top');
      await rig.uncover('c1');
      await tester.pump(const Duration(seconds: 2));
      rig.expectNoTarget('now or later');
      rig.expectNoStaleFocus('now or later');
      expect(rig.said(), isEmpty, reason: 'nothing is announced either');
    },
  );

  testWidgets(
    'photos_library_still_screen_reader_restoration_never_targets_a_stale_tile',
    (tester) async {
      final tileIds = <int>{};
      for (final target in [TargetPlatform.iOS, TargetPlatform.android]) {
        for (final flow in ['back', 'denial', 'cover']) {
          final label = '$target $flow';
          platform(target);
          final semantics = tester.ensureSemantics();
          final rig = _Rig(tester);
          await rig.mount(await rig.session('reader'));
          await tester.pump();
          int idOf(Finder f) => tester.getSemantics(f).id;
          tileIds
            ..clear()
            ..addAll([
              for (final t in [_a, _b, _c]) idOf(rig.tile(t)),
            ]);
          Set<int> liveIds() {
            final ids = <int>{};
            void walk(SemanticsNode node) {
              ids.add(node.id);
              node.visitChildren((child) {
                walk(child);
                return true;
              });
            }

            walk(
              tester
                  .binding
                  .renderViews
                  .first
                  .owner!
                  .semanticsOwner!
                  .rootSemanticsNode!,
            );
            return ids;
          }

          // Every focus event the Navigator sends, and whether its node was
          // live in the semantics tree at the moment it was sent.
          final sent = <int?>[];
          final liveAtSend = <bool>[];
          tester.binding.defaultBinaryMessenger
              .setMockDecodedMessageHandler<dynamic>(
                SystemChannels.accessibility,
                (message) async {
                  if (message case {'type': 'focus'}) {
                    sent.add(message['nodeId'] as int?);
                    liveAtSend.add(liveIds().contains(message['nodeId']));
                  }
                  return null;
                },
              );
          final seeded = idOf(rig.tile(_a));
          // The platform reports that the screen reader is on tile A.
          await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
            SystemChannels.accessibility.name,
            SystemChannels.accessibility.codec.encodeMessage(<String, Object?>{
              'type': 'didGainFocus',
              'nodeId': seeded,
            }),
            (_) {},
          );
          await rig.open(_a, moved: true);
          if (flow == 'cover') await rig.cover('c1');
          final requested = rig.gridRequests;
          if (flow == 'back') {
            rig.navigator.currentState!.pop();
          } else {
            rig.client.fail(rig.current, _forbidden, 403);
          }
          await rig.untilClosed();
          if (flow == 'cover') await rig.uncover('c1');
          await tester.pump(const Duration(milliseconds: 500));
          await tester.pumpAndSettle();
          expect(rig.gridRequests, requested, reason: '$label: no refetch');
          final live = liveIds();
          expect(sent, [seeded], reason: '$label: one event, for the seed');
          if (flow == 'back') {
            expect(liveAtSend, [true], reason: '$label: control live at send');
            expect(live, contains(seeded), reason: '$label: Back keeps A live');
          } else {
            expect(liveAtSend, [false], reason: '$label: stale at send');
            expect(
              live,
              isNot(contains(seeded)),
              reason: '$label: stale after',
            );
          }
          // The denial quarantined B; every other tile stays accessible.
          for (final tile in flow == 'back' ? [_a, _b, _c] : [_a, _c]) {
            final node = tester.getSemantics(rig.tile(tile));
            expect(node.label, startsWith('Open photo'), reason: label);
            expect(
              node.getSemanticsData().hasAction(SemanticsAction.tap),
              isTrue,
              reason: '$label: tile is still tappable',
            );
          }
          if (flow != 'back') rig.expectNoStaleFocus(label);
          tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
            SystemChannels.accessibility,
            null,
          );
          semantics.dispose();
          await tester.pumpWidget(const SizedBox());
        }
      }
    },
  );
}

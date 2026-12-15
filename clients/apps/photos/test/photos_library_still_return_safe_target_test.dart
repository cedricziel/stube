import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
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
  final navigator = GlobalKey<NavigatorState>();
  var active = true;
  var refreshRequest = 0;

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
    session: session,
    stillPreviewDriver: driver,
    refreshRequest: refreshRequest,
    isSessionActive: (_) => active,
    createLoader: (_) {
      final loader = PhotosLibraryMonthLoader(
        readBuckets: () async => PhotosTimelineBucketList.fromJson({
          'buckets': [
            {'count': 3, 'etag': 'e1', 'key': '2026-04'},
          ],
        }),
        readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
          'items': [for (var n = 0; n < 3; n++) _itemJson(n)],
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

  Widget app(AccountSession session) => MaterialApp(
    theme: StubeTheme.light(),
    navigatorKey: navigator,
    navigatorObservers: [observer],
    home: Scaffold(body: _screen(session)),
  );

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

  Future<void> mount(AccountSession session) async {
    await tester.pumpWidget(app(session));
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
    expect(_coverFocus(name).hasPrimaryFocus, isTrue);
  }

  FocusNode _coverFocus(String name) =>
      Focus.of(tester.element(find.text(name)));

  Future<void> uncover(String name) async {
    expect(
      _coverFocus(name).hasPrimaryFocus,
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
}

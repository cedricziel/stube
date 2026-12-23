import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui show ImageByteFormat, instantiateImageCodec;
import 'dart:ui' show SemanticsAction, Tristate;

import 'package:flutter/foundation.dart'
    show ValueListenable, ValueNotifier, listEquals;
import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

final _pixel = Uint8List.fromList(
  base64.decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
    '60e6kgAAAABJRU5ErkJggg==',
  ),
);

PhotosTimelineBucketItem _item(
  int month,
  int number, {
  String kind = 'photo',
}) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${(month * 100 + number).toString().padLeft(12, '0')}',
  'kind': kind,
  'taken_local': '2026-${month.toString().padLeft(2, '0')}-05T23:30:00',
  'thumb_v': 'revision-$month-$number',
});

class _LibraryClient extends http.BaseClient {
  final requests = <http.BaseRequest>[];
  final previewStarted = Completer<http.BaseRequest>();
  final previewBodies = <StreamController<List<int>>>[];
  final previewBodyCancelled = <bool>[];
  final previewResponses = <http.StreamedResponse>[];
  final holdPreviewBodyCalls = <int>{};
  final thumbnailStatuses = <String, int>{};
  var autoPreviewBytes = false;
  var thumbnailStatus = 200;
  Completer<http.StreamedResponse>? heldPreviewResponse;

  /// One held preview response per asset, keyed by the id in the request path.
  final heldPreviewResponses = <String, Completer<http.StreamedResponse>>{};

  /// What each held preview request was answered with, in delivery order.
  final delivered = <({String asset, int status, String type})>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    requests.add(request);
    final path = request.url.path;
    if (path == '/oauth/token') {
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'expires_in': 3600,
        'token_type': 'Bearer',
        'scope': 'photos:read',
      });
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      return _json({
        'buckets': [
          {'count': 1, 'etag': 'july', 'key': '2026-07'},
          {'count': 40, 'etag': 'june', 'key': '2026-06'},
        ],
      });
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      final month = request.url.pathSegments.last == '2026-07' ? 7 : 6;
      final count = month == 7 ? 1 : 40;
      return _json({
        'items': [
          for (var n = 0; n < count; n++)
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': _item(month, n, kind: month == 7 ? 'video' : 'photo').id,
              'kind': month == 7 ? 'video' : 'photo',
              'taken_local':
                  '2026-${month.toString().padLeft(2, '0')}-05T23:30:00',
              'thumb_v': 'revision-$month-$n',
            },
        ],
      });
    }
    if (path.endsWith('/thumbnail/thumb')) {
      final assetId = path.split('/assets/').last.split('/').first;
      final status = thumbnailStatuses[assetId] ?? thumbnailStatus;
      if (status != 200) {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': status == 401
                    ? 'urn:stube:problem:unauthenticated'
                    : 'urn:stube:problem:forbidden',
                'title': status == 401 ? 'Sign in required' : 'Access denied',
                'status': status,
              }),
            ),
          ),
          status,
          headers: const {'content-type': 'application/problem+json'},
        );
      }
      return http.StreamedResponse(Stream.value(_pixel), 200);
    }
    if (path.endsWith('/thumbnail/preview')) {
      if (!previewStarted.isCompleted) previewStarted.complete(request);
      if (previewResponses.isNotEmpty) return previewResponses.removeAt(0);
      final asset = path.split('/assets/').last.split('/').first;
      final held = heldPreviewResponses[asset] ?? heldPreviewResponse;
      if (held != null) {
        return held.future.then((response) {
          delivered.add((
            asset: asset,
            status: response.statusCode,
            type: response.headers['x-problem-type'] ?? 'none',
          ));
          return response;
        });
      }
      final index = previewBodies.length;
      final body = StreamController<List<int>>(
        onCancel: () => previewBodyCancelled[index] = true,
      );
      previewBodies.add(body);
      previewBodyCancelled.add(false);
      if (autoPreviewBytes && !holdPreviewBodyCalls.contains(index + 1)) {
        body.add(_pixel);
        unawaited(body.close());
      }
      return http.StreamedResponse(body.stream, 200);
    }
    return http.StreamedResponse(Stream.value(utf8.encode('{}')), 404);
  }

  http.StreamedResponse _json(Object body) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    200,
    headers: const {'content-type': 'application/json'},
  );

  @override
  void close() {
    for (final body in previewBodies) {
      unawaited(body.close());
    }
  }
}

Future<AccountSession> _session(
  WidgetTester tester,
  Directory locks, {
  String id = 'preview-route-session',
  String account = subject,
  http.Client? tokenClient,
}) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: account,
    secrets: FakeSecrets(),
    httpClient: tokenClient ?? silentNetwork(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: account,
        sessionId: id,
        household: 'stube:identity:household:h1',
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: account,
      name: 'Synthetic Alex',
    ),
    server: server,
    tokens: tokens,
  );
}

class _RecordingNavigatorObserver extends NavigatorObserver {
  var pops = 0;
  var removes = 0;
  final pushed = <Route<dynamic>>[];
  final removed = <Route<dynamic>>[];
  void Function(Route<dynamic> route)? onPush;

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pushed.add(route);
    onPush?.call(route);
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pops++;
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    removes++;
    removed.add(route);
  }
}

class _RestoredSession extends AccountSessions {
  _RestoredSession(Directory base, SecretStore secrets, this.session)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final AccountSession session;
  var signOutCalls = 0;

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: [session]);

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: accountKey == session.record.accountKey ? [session] : [],
  );

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    signOutCalls++;
    return const AccountSignedOut(revoked: true);
  }
}

Widget _app(PhotosLibraryScreen screen, {NavigatorObserver? observer}) =>
    MaterialApp(
      theme: StubeTheme.light(),
      navigatorObservers: [?observer],
      home: Scaffold(body: screen),
    );

Widget _appWithScreen(
  ValueListenable<PhotosLibraryScreen> screen, {
  NavigatorObserver? observer,
}) => MaterialApp(
  theme: StubeTheme.light(),
  navigatorObservers: [?observer],
  home: ValueListenableBuilder<PhotosLibraryScreen>(
    valueListenable: screen,
    builder: (_, value, _) => Scaffold(body: value),
  ),
);

Future<ImageProvider<Object>> _visibleDecodedPreview(
  WidgetTester tester,
) async {
  await settle(
    tester,
    done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
  );
  final imageFinder = _previewImage(tester);
  final imageWidget = tester.widget<Image>(imageFinder);
  final provider = imageWidget.image;
  final frameResult = Completer<bool>();
  Object? decodeError;
  final stream = provider.resolve(
    createLocalImageConfiguration(tester.element(imageFinder)),
  );
  final listener = ImageStreamListener(
    (_, _) {
      if (!frameResult.isCompleted) frameResult.complete(true);
    },
    onError: (Object error, StackTrace? _) {
      decodeError = error;
      if (!frameResult.isCompleted) frameResult.complete(false);
    },
  );
  stream.addListener(listener);
  for (var attempt = 0; attempt < 20 && !frameResult.isCompleted; attempt++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pump(const Duration(milliseconds: 50));
  }
  expect(frameResult.isCompleted, isTrue, reason: 'image decode completed');
  expect(
    await frameResult.future,
    isTrue,
    reason: 'image decode succeeded: $decodeError',
  );
  stream.removeListener(listener);
  expect(
    PaintingBinding.instance.imageCache.containsKey(provider),
    isTrue,
    reason: 'the preview is decoded and visible, not only represented by an Image widget',
  );
  await settle(
    tester,
    done: () => _previewRawImage(tester).evaluate().isNotEmpty,
  );
  final renderedImage = tester.widget<RawImage>(_previewRawImage(tester)).image;
  expect(renderedImage, isNotNull, reason: 'RawImage holds a decoded frame');
  final pixelMatch = await tester.runAsync(() async {
    final expectedCodec = await ui.instantiateImageCodec(_pixel);
    try {
      final expectedFrame = await expectedCodec.getNextFrame();
      try {
        final expectedPixels = await expectedFrame.image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        );
        final renderedPixels = await renderedImage!.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        );
        if (expectedPixels == null || renderedPixels == null) return false;
        return listEquals(
          renderedPixels.buffer.asUint8List(),
          expectedPixels.buffer.asUint8List(),
        );
      } finally {
        expectedFrame.image.dispose();
      }
    } finally {
      expectedCodec.dispose();
    }
  });
  expect(
    pixelMatch,
    isTrue,
    reason: 'the mounted RawImage shows the expected preview rendition',
  );
  return provider;
}

int _tapActionCount(SemanticsNode node) {
  var count = 0;
  bool visit(SemanticsNode current) {
    if (current.getSemanticsData().hasAction(SemanticsAction.tap)) count++;
    current.visitChildren(visit);
    return true;
  }

  visit(node);
  return count;
}

Finder _previewImage(WidgetTester tester) => find.descendant(
  of: find.bySemanticsLabel('Photo preview'),
  matching: find.byType(Image),
);

Finder _previewRawImage(WidgetTester tester) => find.descendant(
  of: find.bySemanticsLabel('Photo preview'),
  matching: find.byType(RawImage),
);

/// The image and the navigation bar each sit under a gate that shares one
/// revocation, so a split state is itself a leak.
bool _previewPaintSuppressed(WidgetTester tester) {
  final states = tester
      .renderObjectList<PhotosLibraryPreviewPaintGateRenderObject>(
        find.byType(PhotosLibraryPreviewPaintGate),
      )
      .map((gate) => gate.paintSuppressed)
      .toSet();
  expect(states, isNotEmpty, reason: 'no preview paint gate is built');
  expect(states, hasLength(1), reason: 'preview paint gates disagree');
  return states.single;
}

PhotosLibraryScreen _screen({
  Key? key,
  required AccountSession session,
  required _LibraryClient client,
  PhotosThumbnailFetch? thumbnailFetch,
  ValueChanged<AccountSession>? onReauthenticate,
  ValueChanged<AccountSession>? onPreviewAuthenticationFailure,
  ValueChanged<PhotosLibraryThumbnailLoader>? onThumbnailLoaderCreated,
  ValueChanged<PhotosLibraryMonthLoader>? onMonthLoaderCreated,
  DateTime Function()? now,
  Future<PhotosTimelineBucketList> Function()? readBuckets,
  Future<PhotosTimelineBucketContents> Function(String key)? readMonth,
  PhotosLibraryStillPreviewDriver? driver,
}) => PhotosLibraryScreen(
  key: key,
  now: now,
  stillPreviewDriver: driver,
  session: session,
  createLoader: (active) {
    final loader = PhotosLibraryMonthLoader(
      readBuckets:
          readBuckets ??
          () async => PhotosTimelineBucketList.fromJson({
            'buckets': [
              {'count': 1, 'etag': 'july', 'key': '2026-07'},
              {'count': 40, 'etag': 'june', 'key': '2026-06'},
            ],
          }),
      readMonth:
          readMonth ??
          (key) async => PhotosTimelineBucketContents.fromJson({
            'items': [
              for (var n = 0; n < (key == '2026-07' ? 1 : 40); n++)
                {
                  'archived': false,
                  'favourite': false,
                  'has_motion': false,
                  'id': _item(
                    key == '2026-07' ? 7 : 6,
                    n,
                    kind: key == '2026-07' ? 'video' : 'photo',
                  ).id,
                  'kind': key == '2026-07' ? 'video' : 'photo',
                  'taken_local':
                      '2026-${key.endsWith('07') ? '07' : '06'}-05T23:30:00',
                  'thumb_v': 'revision-${key.endsWith('07') ? '7' : '6'}-$n',
                },
            ],
          }),
      isSessionCurrent: () => true,
      refreshGeneration: () => 1,
    );
    onMonthLoaderCreated?.call(loader);
    return loader;
  },
  isSessionActive: (_) => true,
  createThumbnailLoader: (active, _) {
    final loader = PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch:
          thumbnailFetch ??
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) async => Stream<List<int>>.value(_pixel),
    );
    onThumbnailLoaderCreated?.call(loader);
    return loader;
  },
  createPreviewClient: ({required session, required isCurrent}) =>
      OwnerAlbumContentsClient(
        session: session,
        httpClient: client,
        isCurrent: isCurrent,
        onAuthenticationFailure: (session) async =>
            onPreviewAuthenticationFailure?.call(session),
        endSessionOnAuthenticationFailure: false,
      ),
  onReauthenticate: onReauthenticate == null
      ? null
      : () => onReauthenticate(session),
);

Widget _keyedApp(
  ValueListenable<AccountSession?> session,
  _LibraryClient client,
  NavigatorObserver observer,
) => MaterialApp(
  theme: StubeTheme.light(),
  navigatorObservers: [observer],
  home: ValueListenableBuilder<AccountSession?>(
    valueListenable: session,
    builder: (_, active, _) => active == null
        ? const Scaffold(body: Text('Signed out'))
        : PhotosLibraryNavigation(
            key: ObjectKey(active),
            library: _screen(session: active, client: client),
            albums: const SizedBox.shrink(),
            accountName: 'Synthetic Alex',
            onAccount: () {},
          ),
  ),
);

Future<Finder> _showJune(WidgetTester tester) async {
  await settle(
    tester,
    done: () => find
        .byKey(ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'))
        .evaluate()
        .isNotEmpty,
  );
  final older = find.byKey(const ValueKey('photos-library-older-action'));
  await tester.scrollUntilVisible(
    older,
    100,
    scrollable: find.byType(Scrollable).first,
  );
  await tester.tap(older);
  final tile = find.byKey(ValueKey('photos-library-item-${_item(6, 0).id}'));
  await settle(tester, done: () => tile.evaluate().isNotEmpty);
  expect(
    [for (final a in tester.takeAnnouncements()) a.message],
    ['June 2026'],
    reason: 'the change of month is announced, drained here',
  );
  await tester.ensureVisible(tile);
  return tile;
}

Future<void> _openJunePreview(
  WidgetTester tester,
  _LibraryClient client,
) async {
  await tester.tap(await _showJune(tester));
  await settle(tester, done: () => client.previewStarted.isCompleted);
}

http.StreamedResponse _problemResponse(
  int status, {
  String? type,
  Map<String, String> headers = const {},
}) => http.StreamedResponse(
  Stream.value(
    utf8.encode(
      type == null
          ? 'Gateway answered'
          : jsonEncode({'type': type, 'title': 'Slow down', 'status': status}),
    ),
  ),
  status,
  headers: {
    'content-type': type == null ? 'text/plain' : 'application/problem+json',
    ...headers,
  },
);

List<http.BaseRequest> _previewRequests(_LibraryClient client) => client
    .requests
    .where((request) => request.url.path.endsWith('/thumbnail/preview'))
    .toList();

String _localId(PhotosTimelineBucketItem item) => item.id.split(':').last;

const _problemTypes = {
  401: 'urn:stube:problem:unauthenticated',
  403: 'urn:stube:problem:forbidden',
  404: 'urn:stube:problem:not-found',
};

http.StreamedResponse _typedProblem(int status) => _problemResponse(
  status,
  type: _problemTypes[status],
  headers: {'x-problem-type': _problemTypes[status]!},
);

/// Fetches grid thumbnails through the same fake client the viewer uses.
PhotosThumbnailFetch _gridFetch(AccountSession session, _LibraryClient client) {
  final thumbnails = OwnerAlbumContentsClient(
    session: session,
    httpClient: client,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
  );
  return ({
    required assetId,
    required thumbV,
    required transfer,
    required canSendRequest,
  }) => thumbnails.getAssetThumbnail(
    assetId: assetId,
    variant: 'thumb',
    version: thumbV,
    transfer: transfer,
    canSendRequest: canSendRequest,
  );
}

/// Denies [item] through the production grid path: the thumbnail loader fetches
/// a 403, and the screen's outcome handler quarantines the accepted item.
Future<void> _denyOnGrid(
  WidgetTester tester, {
  required _LibraryClient client,
  required PhotosLibraryThumbnailLoader thumbnails,
  required PhotosLibraryMonthLoader months,
  required PhotosLibraryAcceptedMonth accepted,
  required AccountSession session,
  required PhotosThumbnailFetch fetch,
  required PhotosTimelineBucketItem item,
}) async {
  client.thumbnailStatuses[_localId(item)] = 403;
  thumbnails.reset(accountKey: session.record.accountId, fetch: fetch);
  for (
    var generation = 1;
    generation <= 4 && months.containsAcceptedItem(accepted, item);
    generation++
  ) {
    thumbnails.demand(item, scope: accepted, ownerGeneration: generation);
    for (var i = 0; i < 80; i++) {
      await tester.idle();
      if (thumbnails.inFlight == 0) break;
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 25)),
      );
    }
    expect(thumbnails.inFlight, 0, reason: 'the grid answer was delivered');
  }
}

/// One way a viewer is dismissed on its own, with or without a covering route.
typedef _Dismissal = ({
  String label,
  bool grid,
  int status,
  bool moved,
  bool covered,
});

const _dismissals = <_Dismissal>[
  (label: '401', grid: false, status: 401, moved: false, covered: true),
  (label: '403', grid: false, status: 403, moved: false, covered: true),
  (
    label: 'unmoved_own_404',
    grid: false,
    status: 404,
    moved: false,
    covered: true,
  ),
  (
    label: 'moved_own_403',
    grid: false,
    status: 403,
    moved: true,
    covered: true,
  ),
  (
    label: 'moved_own_404',
    grid: false,
    status: 404,
    moved: true,
    covered: true,
  ),
  (
    label: 'moved_own_401',
    grid: false,
    status: 401,
    moved: true,
    covered: true,
  ),
  (
    label: 'unmoved_grid_403',
    grid: true,
    status: 403,
    moved: false,
    covered: true,
  ),
  (
    label: 'moved_grid_403',
    grid: true,
    status: 403,
    moved: true,
    covered: true,
  ),
  (
    label: 'unmoved_own_403',
    grid: false,
    status: 403,
    moved: false,
    covered: false,
  ),
  (
    label: 'moved_own_401',
    grid: false,
    status: 401,
    moved: true,
    covered: false,
  ),
  (
    label: 'moved_grid_403',
    grid: true,
    status: 403,
    moved: true,
    covered: false,
  ),
];

const _keyedRemovals = [
  (name: 'sign_out', signOut: true, cover: false, decoded: true),
  (name: 'account_replacement', signOut: false, cover: false, decoded: true),
  (name: 'covered_replacement', signOut: false, cover: true, decoded: true),
  (name: 'pending_sign_out', signOut: true, cover: false, decoded: false),
];

void main() {
  testWidgets(
    'signed_in_library_opens_older_still_and_back_restores_exact_month_offset',
    (tester) async {
      platform(TargetPlatform.android);
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final phone = (await tester.runAsync(Phone.create))!;
      addTearDown(phone.dispose);
      final active = (await tester.runAsync(phone.seed))!;
      final client = _LibraryClient();
      client.autoPreviewBytes = true;
      addTearDown(client.close);
      final semantics = tester.ensureSemantics();

      await tester.pumpWidget(
        StubeApp(
          httpClient: client,
          openStorage: phone.open,
          secrets: phone.secrets,
          createSessions: (base) =>
              _RestoredSession(base, phone.secrets, active),
        ),
      );
      await settle(
        tester,
        done: () => find
            .byKey(
              ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'),
            )
            .evaluate()
            .isNotEmpty,
      );

      final july = _item(7, 0, kind: 'video');
      final julyTile = find.byKey(ValueKey('photos-library-item-${july.id}'));
      expect(_tapActionCount(tester.getSemantics(julyTile)), 1);
      await tester.tap(julyTile);
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(find.byType(PhotosVideoPage), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(
        client.requests.where(
          (request) => request.url.path.endsWith('/thumbnail/preview'),
        ),
        isEmpty,
        reason: 'a video never opens the still preview',
      );

      final older = find.byKey(const ValueKey('photos-library-older-action'));
      await tester.ensureVisible(older);
      await tester.tap(older);
      await settle(
        tester,
        done: () => find.text('June 2026').evaluate().isNotEmpty,
      );

      final item = _item(6, 12);
      final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
      await tester.ensureVisible(tile);
      await tester.pumpAndSettle();
      final scrollable = find.byType(Scrollable).first;
      final scrollState = tester.state<ScrollableState>(scrollable);
      expect(scrollState.position.pixels, greaterThan(0));

      final itemData = tester.getSemantics(tile).getSemanticsData();
      expect(itemData.hasAction(SemanticsAction.tap), isTrue);
      expect(itemData.hasAction(SemanticsAction.longPress), isFalse);
      expect(itemData.label, startsWith('Open photo'));
      expect(
        _tapActionCount(tester.getSemantics(tile)),
        1,
        reason:
            'the still tile has one Open action across its semantics subtree',
      );
      var isFocused =
          tester
              .getSemantics(tile)
              .getSemanticsData()
              .flagsCollection
              .isFocused ==
          Tristate.isTrue;
      for (var n = 0; n < 40 && !isFocused; n++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
        isFocused =
            tester
                .getSemantics(tile)
                .getSemanticsData()
                .flagsCollection
                .isFocused ==
            Tristate.isTrue;
      }
      expect(isFocused, isTrue, reason: 'still tiles are keyboard reachable');
      await tester.pumpAndSettle();
      final enterMonth = item.takenLocal.substring(0, 7);
      expect(enterMonth, '2026-06');
      final enterOffset = scrollState.position.pixels;
      expect(enterOffset, greaterThan(0));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester, done: () => client.previewStarted.isCompleted);
      expect(client.previewStarted.isCompleted, isTrue);
      final previewRequest = await client.previewStarted.future;
      expect(find.text('Still preview'), findsOneWidget);
      await _visibleDecodedPreview(tester);
      expect(_previewImage(tester), findsOneWidget);

      expect(previewRequest.url.path, endsWith('/thumbnail/preview'));
      expect(previewRequest.url.queryParameters['v'], item.thumbV);
      expect(previewRequest.headers['authorization'], 'Bearer $accessToken');

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();

      expect(
        find.byKey(ValueKey('photos-library-item-${item.id}')),
        findsOneWidget,
      );
      expect(scrollState.position.pixels, closeTo(enterOffset, 0.01));
      scrollState.position.jumpTo(0);
      await tester.pumpAndSettle();
      expect(find.text('June 2026'), findsOneWidget);
      scrollState.position.jumpTo(enterOffset);
      await tester.pumpAndSettle();
      expect(item.takenLocal.substring(0, 7), enterMonth);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      expect(
        client.requests.where(
          (request) => request.url.path.endsWith('/thumbnail/preview'),
        ),
        hasLength(1),
        reason: 'AppRoot supplies the production authenticated preview factory',
      );
      isFocused =
          tester
              .getSemantics(tile)
              .getSemanticsData()
              .flagsCollection
              .isFocused ==
          Tristate.isTrue;
      for (var n = 0; n < 40 && !isFocused; n++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
        isFocused =
            tester
                .getSemantics(tile)
                .getSemanticsData()
                .flagsCollection
                .isFocused ==
            Tristate.isTrue;
      }
      expect(isFocused, isTrue);
      await tester.pumpAndSettle();
      final spaceMonth = item.takenLocal.substring(0, 7);
      expect(spaceMonth, '2026-06');
      final spaceOffset = scrollState.position.pixels;
      expect(spaceOffset, greaterThan(0));
      client.autoPreviewBytes = false;
      client.holdPreviewBodyCalls.add(2);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await settle(
        tester,
        done: () =>
            client.requests
                .where(
                  (request) => request.url.path.endsWith('/thumbnail/preview'),
                )
                .length ==
            2,
      );
      final previewRequests = client.requests
          .where((request) => request.url.path.endsWith('/thumbnail/preview'))
          .toList();
      expect(previewRequests, hasLength(2));
      expect(
        client.previewBodies.last.hasListener,
        isTrue,
        reason: 'the preview is reading the second response body',
      );
      expect(client.previewBodies.last.isClosed, isFalse);
      expect(
        client.previewBodyCancelled.last,
        isFalse,
        reason: 'the second response body is still open before system Back',
      );
      unawaited(tester.binding.handlePopRoute());
      await tester.pump();
      expect(
        client.previewBodyCancelled.last,
        isTrue,
        reason: 'accepted system Back cancels the held body before disposal',
      );
      expect(
        find.text('Still preview'),
        findsOneWidget,
        reason: 'the response was cancelled while the Back transition is open',
      );
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(scrollState.position.pixels, closeTo(spaceOffset, 0.01));
      scrollState.position.jumpTo(0);
      await tester.pumpAndSettle();
      expect(find.text('June 2026'), findsOneWidget);
      scrollState.position.jumpTo(spaceOffset);
      await tester.pumpAndSettle();
      expect(item.takenLocal.substring(0, 7), spaceMonth);
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
  );

  testWidgets('preview_is_invalidated_before_first_build_without_request', (
    tester,
  ) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-preview-first-frame-loss'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final active = await _session(tester, locks);
    final client = _LibraryClient();
    addTearDown(client.close);
    PhotosLibraryMonthLoader? monthLoader;
    final observer = _RecordingNavigatorObserver();
    await tester.pumpWidget(
      _app(
        _screen(
          session: active,
          client: client,
          onMonthLoaderCreated: (loader) => monthLoader = loader,
        ),
        observer: observer,
      ),
    );
    await settle(
      tester,
      done: () => find
          .byKey(
            ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'),
          )
          .evaluate()
          .isNotEmpty,
    );
    await tester.tap(find.byKey(const ValueKey('photos-library-older-action')));
    final item = _item(6, 0);
    final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
    await settle(tester, done: () => tile.evaluate().isNotEmpty);
    final accepted = monthLoader!.captureAcceptedMonth('2026-06')!;
    observer.onPush = (_) {
      if (observer.pushed.length == 2) {
        expect(monthLoader!.removeAcceptedItem(accepted, item), isTrue);
      }
    };

    await tester.tap(tile);
    final previewRoute = observer.pushed.last;
    await tester.pump();
    await settle(
      tester,
      done: () => find.text('Still preview').evaluate().isEmpty,
    );
    expect(
      client.requests.where(
        (request) => request.url.path.endsWith('/thumbnail/preview'),
      ),
      isEmpty,
    );
    expect(
      find.byType(StubeLoading),
      findsNothing,
      reason: 'no stranded preview spinner',
    );
    expect(previewRoute.isActive, isFalse);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'unrelated_month_and_sibling_denial_preserve_preview_then_rendition_loss_hides_first_frame',
    (tester) async {
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-preview-recheck'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient()..autoPreviewBytes = true;
      addTearDown(client.close);
      final item = _item(6, 0);
      final sibling = _item(6, 1);
      final heldMay = Completer<PhotosTimelineBucketContents>();
      var holdMay = false;
      var mayReads = 0;
      final thumbnailClient = OwnerAlbumContentsClient(
        session: active,
        httpClient: client,
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );
      var siblingThumbnailCalls = 0;
      Future<Stream<List<int>>> fetch({
        required String assetId,
        required String thumbV,
        required ThumbnailTransfer transfer,
        required bool Function() canSendRequest,
      }) {
        if (assetId == sibling.id) siblingThumbnailCalls++;
        return thumbnailClient.getAssetThumbnail(
          assetId: assetId,
          variant: 'thumb',
          version: thumbV,
          transfer: transfer,
          canSendRequest: canSendRequest,
        );
      }

      PhotosTimelineBucketContents contents(
        int month,
        int count, {
        String? replacementVersion,
      }) => PhotosTimelineBucketContents.fromJson({
        'items': [
          for (var n = 0; n < count; n++)
            {
              'archived': false,
              'favourite': false,
              'has_motion': false,
              'id': _item(month, n, kind: month == 7 ? 'video' : 'photo').id,
              'kind': month == 7 ? 'video' : 'photo',
              'taken_local':
                  '2026-${month.toString().padLeft(2, '0')}-05T23:30:00',
              'thumb_v': replacementVersion ?? 'revision-$month-$n',
            },
        ],
      });
      Future<PhotosTimelineBucketContents> readMonth(String key) {
        if (key == '2026-05') {
          mayReads++;
          if (holdMay) return heldMay.future;
        }
        final month = int.parse(key.substring(5));
        final count = month == 7
            ? 1
            : month == 6
            ? 40
            : 2;
        return Future.value(contents(month, count));
      }

      PhotosLibraryMonthLoader? monthLoader;
      PhotosLibraryThumbnailLoader? thumbnailLoader;
      final observer = _RecordingNavigatorObserver();
      final driver = PhotosLibraryStillPreviewDriver();
      await tester.pumpWidget(
        _app(
          _screen(
            session: active,
            client: client,
            driver: driver,
            readMonth: readMonth,
            readBuckets: () async => PhotosTimelineBucketList.fromJson({
              'buckets': [
                {'count': 1, 'etag': 'july', 'key': '2026-07'},
                {'count': 40, 'etag': 'june', 'key': '2026-06'},
                {'count': 2, 'etag': 'may', 'key': '2026-05'},
              ],
            }),
            onMonthLoaderCreated: (loader) => monthLoader = loader,
            onThumbnailLoaderCreated: (loader) => thumbnailLoader = loader,
            thumbnailFetch: fetch,
          ),
          observer: observer,
        ),
      );
      await settle(
        tester,
        done: () => find
            .byKey(
              ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'),
            )
            .evaluate()
            .isNotEmpty,
      );
      await tester.tap(
        find.byKey(const ValueKey('photos-library-older-action')),
      );
      final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
      await settle(tester, done: () => tile.evaluate().isNotEmpty);
      await tester.ensureVisible(tile);
      await tester.tap(tile);
      final provider = await _visibleDecodedPreview(tester);
      final previewRoute = observer.pushed.last;
      expect(_previewPaintSuppressed(tester), isFalse);
      final accepted = monthLoader!.captureAcceptedMonth('2026-06')!;

      holdMay = true;
      final unrelatedLoad = monthLoader!.loadOlderThan('2026-06');
      await tester.pump();
      expect(
        mayReads,
        1,
        reason: 'the unrelated May body request is in flight',
      );
      expect(find.text('Still preview'), findsOneWidget);
      expect(_previewRawImage(tester), findsOneWidget);
      expect(previewRoute.isCurrent, isTrue);
      heldMay.complete(contents(5, 2, replacementVersion: 'unrelated-new-v'));
      await unrelatedLoad;
      await tester.pump();
      expect(find.text('Still preview'), findsOneWidget);
      expect(_previewRawImage(tester), findsOneWidget);
      expect(previewRoute.isCurrent, isTrue);

      final siblingLocalId = sibling.id.split(':').last;
      final previousSiblingCalls = siblingThumbnailCalls;
      client.thumbnailStatuses[siblingLocalId] = 403;
      thumbnailLoader!.reset(accountKey: active.record.accountId, fetch: fetch);
      for (
        var generation = 1;
        generation <= 4 && siblingThumbnailCalls == previousSiblingCalls;
        generation++
      ) {
        thumbnailLoader!.demand(
          sibling,
          scope: accepted,
          ownerGeneration: generation,
        );
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
      }
      expect(siblingThumbnailCalls, previousSiblingCalls + 1);
      await settle(
        tester,
        done: () => !monthLoader!.containsAcceptedItem(accepted, sibling),
      );
      expect(monthLoader!.containsAcceptedItem(accepted, item), isTrue);
      expect(find.text('Still preview'), findsOneWidget);
      expect(_previewRawImage(tester), findsOneWidget);
      expect(previewRoute.isCurrent, isTrue);

      expect(monthLoader!.removeAcceptedItem(accepted, item), isTrue);
      await tester.pump();
      expect(
        _previewPaintSuppressed(tester),
        isTrue,
        reason: 'the retained route render object suppresses stale pixels now',
      );
      await tester.runAsync(() async {
        for (var attempt = 0; attempt < 40; attempt++) {
          if (!PaintingBinding.instance.imageCache.containsKey(provider)) {
            return;
          }
          await Future<void>.delayed(const Duration(milliseconds: 25));
        }
      });
      expect(
        PaintingBinding.instance.imageCache.containsKey(provider),
        isFalse,
      );
      expect(find.text('Still preview'), findsOneWidget);
      expect(previewRoute.navigator, isNotNull);
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);

      // After a move from A to B the grid denies a sibling, then A, then B.
      final a = _item(6, 2);
      final b = _item(6, 3);
      final other = _item(6, 4);
      final source = find.byKey(
        ValueKey('photos-library-item-${a.id}'),
        skipOffstage: false,
      );
      await tester.ensureVisible(source);
      await tester.tap(source);
      await _visibleDecodedPreview(tester);
      expect(
        driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
        isTrue,
      );
      await tester.pump();
      final movedProvider = await _visibleDecodedPreview(tester);
      expect(_previewRequests(client).last.url.path, contains(_localId(b)));
      final movedRoute = observer.pushed.last;
      Future<void> deny(PhotosTimelineBucketItem denied) => _denyOnGrid(
        tester,
        client: client,
        thumbnails: thumbnailLoader!,
        months: monthLoader!,
        accepted: accepted,
        session: active,
        fetch: fetch,
        item: denied,
      );
      void expectBStaysOpen() {
        expect(find.text('Still preview'), findsOneWidget);
        expect(_previewRawImage(tester), findsOneWidget);
        expect(_previewPaintSuppressed(tester), isFalse);
        expect(movedRoute.isCurrent, isTrue);
      }

      final may = monthLoader!.captureAcceptedMonth('2026-05')!;
      // The unrelated month was accepted with a replacement thumb_v, so the
      // denied item is the accepted one, not a rebuilt revision.
      final mayItem = monthLoader!.acceptedMonths[may]!.first;
      expect(mayItem.thumbV, 'unrelated-new-v');
      expect(
        monthLoader!.containsAcceptedItem(may, mayItem),
        isTrue,
        reason: 'the denial will hit an item the accepted month holds',
      );
      final popsBefore = observer.pops;
      await _denyOnGrid(
        tester,
        client: client,
        thumbnails: thumbnailLoader!,
        months: monthLoader!,
        accepted: may,
        session: active,
        fetch: fetch,
        item: mayItem,
      );
      expect(
        monthLoader!.containsAcceptedItem(may, mayItem),
        isFalse,
        reason: 'the unrelated month denial removed its accepted item',
      );
      expectBStaysOpen();
      expect(observer.pops, popsBefore, reason: 'nothing was popped');
      expect(observer.removed, isEmpty, reason: 'nothing was removed');
      await deny(other);
      expect(monthLoader!.containsAcceptedItem(accepted, other), isFalse);
      expectBStaysOpen();
      expect(source, findsOneWidget, reason: 'the source tile stays attached');
      await deny(a);
      expect(monthLoader!.containsAcceptedItem(accepted, a), isFalse);
      expectBStaysOpen();
      expect(monthLoader!.containsAcceptedItem(accepted, b), isTrue);

      await deny(b);
      await tester.pump();
      expect(_previewPaintSuppressed(tester), isTrue);
      await tester.runAsync(() async {
        for (var attempt = 0; attempt < 40; attempt++) {
          if (!PaintingBinding.instance.imageCache.containsKey(movedProvider)) {
            return;
          }
          await Future<void>.delayed(const Duration(milliseconds: 25));
        }
      });
      expect(
        PaintingBinding.instance.imageCache.containsKey(movedProvider),
        isFalse,
      );
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('session_replacement_retires_preview_before_late_body', (
    tester,
  ) async {
    final oldLocks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-preview-old-session'),
    ))!;
    final newLocks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-preview-new-session'),
    ))!;
    addTearDown(() async {
      await tester.runAsync(() => oldLocks.delete(recursive: true));
      await tester.runAsync(() => newLocks.delete(recursive: true));
    });
    final oldSession = await _session(tester, oldLocks, id: 'old-session');
    final newSession = await _session(tester, newLocks, id: 'new-session');
    final client = _LibraryClient();
    client.autoPreviewBytes = true;
    final observer = _RecordingNavigatorObserver();
    addTearDown(client.close);

    await tester.pumpWidget(
      _app(
        _screen(session: oldSession, client: client),
        observer: observer,
      ),
    );
    await settle(
      tester,
      done: () => find
          .byKey(
            ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'),
          )
          .evaluate()
          .isNotEmpty,
    );
    final older = find.byKey(const ValueKey('photos-library-older-action'));
    await tester.ensureVisible(older);
    await tester.tap(older);
    final item = _item(6, 0);
    final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
    await settle(tester, done: () => tile.evaluate().isNotEmpty);
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await settle(tester, done: () => client.previewStarted.isCompleted);
    final decodedProvider = await _visibleDecodedPreview(tester);
    expect(_previewImage(tester), findsOneWidget);

    await tester.pumpWidget(
      _app(
        _screen(session: newSession, client: client),
        observer: observer,
      ),
    );
    expect(_previewImage(tester), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(
      PaintingBinding.instance.imageCache.containsKey(decodedProvider),
      isFalse,
      reason: 'account replacement evicts the decoded preview bytes',
    );
    await tester.pump();
    await tester.pumpAndSettle();

    expect(
      observer.pops,
      1,
      reason: 'replacement dismisses the owned preview route',
    );
    expect(find.text('Still preview'), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('account_replacement_removes_only_covered_preview_route', (
    tester,
  ) async {
    final oldLocks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-covered-old-session'),
    ))!;
    final newLocks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-covered-new-session'),
    ))!;
    addTearDown(() async {
      await tester.runAsync(() => oldLocks.delete(recursive: true));
      await tester.runAsync(() => newLocks.delete(recursive: true));
    });
    final oldSession = await _session(tester, oldLocks, id: 'covered-old');
    final newSession = await _session(tester, newLocks, id: 'covered-new');
    final client = _LibraryClient()..autoPreviewBytes = true;
    final observer = _RecordingNavigatorObserver();
    addTearDown(client.close);
    final currentScreen = ValueNotifier<PhotosLibraryScreen>(
      _screen(session: oldSession, client: client),
    );
    addTearDown(currentScreen.dispose);
    await tester.pumpWidget(_appWithScreen(currentScreen, observer: observer));
    await settle(
      tester,
      done: () => find
          .byKey(
            ValueKey('photos-library-item-${_item(7, 0, kind: 'video').id}'),
          )
          .evaluate()
          .isNotEmpty,
    );
    await tester.tap(find.byKey(const ValueKey('photos-library-older-action')));
    final item = _item(6, 0);
    final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
    await settle(tester, done: () => tile.evaluate().isNotEmpty);
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    final decodedProvider = await _visibleDecodedPreview(tester);
    expect(_previewImage(tester), findsOneWidget);
    final previewRoute = observer.pushed.last;

    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    final cover = MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'account-picker-cover'),
      builder: (_) => const Scaffold(body: Text('Account picker remains')),
    );
    unawaited(navigator.push<void>(cover));
    await tester.pumpAndSettle();
    currentScreen.value = _screen(session: newSession, client: client);
    await tester.pump();
    await tester.pump();

    expect(observer.removed, contains(previewRoute));
    expect(
      PaintingBinding.instance.imageCache.containsKey(decodedProvider),
      isFalse,
    );
    expect(observer.removed.where((route) => identical(route, previewRoute)), [
      previewRoute,
    ]);
    expect(observer.pops, 0);
    expect(cover.isCurrent, isTrue);
    expect(find.text('Account picker remains'), findsOneWidget);
    expect(find.text('Still preview'), findsNothing);
    navigator.pop();
    await tester.pumpAndSettle();
    expect(_previewImage(tester), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  for (final dismissal in _dismissals) {
    final name = dismissal.covered
        ? 'covered_preview_${dismissal.label}_removes_only_its_owned_route'
        : 'uncovered_preview_${dismissal.label}_pops_its_own_route';
    testWidgets(name, (tester) async {
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-dismissal-preview'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final tokenClient = dismissal.status == 401
          ? http_testing.MockClient(
              (_) async => http.Response(
                jsonEncode({'error': 'invalid_grant'}),
                400,
                headers: const {'content-type': 'application/json'},
              ),
            )
          : null;
      if (tokenClient != null) addTearDown(tokenClient.close);
      final active = await _session(tester, locks, tokenClient: tokenClient);
      final client = _LibraryClient()..autoPreviewBytes = dismissal.grid;
      addTearDown(client.close);
      final source = _item(6, 0);
      final shown = dismissal.moved ? _item(6, 1) : source;
      final sibling = _item(6, 2);
      final held = {
        for (final item in [source, shown])
          item.id: Completer<http.StreamedResponse>(),
      };
      if (!dismissal.grid) {
        for (final item in [source, shown]) {
          client.heldPreviewResponses[_localId(item)] = held[item.id]!;
        }
      }
      final observer = _RecordingNavigatorObserver();
      final driver = PhotosLibraryStillPreviewDriver();
      final fetch = _gridFetch(active, client);
      var signOutCalls = 0;
      var reauthentications = 0;
      PhotosLibraryMonthLoader? months;
      PhotosLibraryThumbnailLoader? thumbnails;
      await tester.pumpWidget(
        _app(
          _screen(
            session: active,
            client: client,
            driver: driver,
            thumbnailFetch: fetch,
            onMonthLoaderCreated: (loader) => months = loader,
            onThumbnailLoaderCreated: (loader) => thumbnails = loader,
            onPreviewAuthenticationFailure: (_) => signOutCalls++,
            onReauthenticate: (_) => reauthentications++,
          ),
          observer: observer,
        ),
      );
      await tester.tap(await _showJune(tester));
      await settle(tester, done: () => _previewRequests(client).isNotEmpty);
      final accepted = months!.captureAcceptedMonth('2026-06')!;
      final viewerRoute = observer.pushed.last;
      final viewer = tester.element(find.byType(PhotosLibraryStillPreview));
      final coverFocus = FocusNode();
      addTearDown(coverFocus.dispose);
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      final cover = MaterialPageRoute<void>(
        settings: const RouteSettings(name: 'covering-route'),
        builder: (_) => Scaffold(
          body: Focus(
            focusNode: coverFocus,
            autofocus: true,
            child: const Text('Cover remains visible'),
          ),
        ),
      );
      // An own answer is held, so its viewer never builds an image; a grid row
      // loads one and is checked from the moment the grid denies it.
      var imagesAllowed = dismissal.grid;
      void expectNoViewerImage() {
        if (imagesAllowed || !viewer.mounted) return;
        final within = find.byElementPredicate(
          (element) => identical(element, viewer),
          skipOffstage: false,
        );
        for (final image in [find.byType(Image), find.byType(RawImage)]) {
          expect(
            find.descendant(of: within, matching: image, skipOffstage: false),
            findsNothing,
            reason: 'no viewer image is built before unmount',
          );
        }
      }

      // The cover's autofocus control keeps focus from its push until it pops.
      void expectCoverFocus() {
        if (dismissal.covered && cover.isActive && cover.isCurrent) {
          expect(
            coverFocus.hasPrimaryFocus,
            isTrue,
            reason: 'the cover keeps primary focus until it pops',
          );
        }
      }

      void expectFrame() {
        expectNoViewerImage();
        expectCoverFocus();
      }

      expectFrame();
      if (dismissal.moved) {
        expect(
          driver.debugMoveStillPreview(PhotosLibraryStillDirection.next),
          isTrue,
        );
        await tester.pump();
        await settle(tester, done: () => _previewRequests(client).length == 2);
        expect(
          _previewRequests(client),
          hasLength(2),
          reason: 'B was requested',
        );
        expectFrame();
      }
      expect(
        [for (final a in tester.takeAnnouncements()) a.message],
        ['Photo 1 of 40', if (dismissal.moved) 'Photo 2 of 40'],
        reason: 'opening and moving announce the position, drained here',
      );
      final provider = dismissal.grid
          ? await _visibleDecodedPreview(tester)
          : null;

      if (provider != null) {
        expect(
          PaintingBinding.instance.imageCache.containsKey(provider),
          isTrue,
          reason: 'the decoded preview is cached before any cover is pushed',
        );
      }
      if (dismissal.covered) {
        unawaited(navigator.push<void>(cover));
        await tester.pumpAndSettle();
        expect(cover.isCurrent, isTrue);
        expect(viewerRoute.isActive, isTrue);
        expect(viewerRoute.isCurrent, isFalse, reason: 'the viewer is covered');
        expectFrame();
      }
      var quarantined = false;
      void probeQuarantine() {
        if (months!.isAcceptedMonth(accepted) &&
            !months!.containsAcceptedItem(accepted, shown)) {
          quarantined = true;
        }
      }

      months!.addListener(probeQuarantine);
      addTearDown(() => months!.removeListener(probeQuarantine));
      for (var frame = 0; frame < 3; frame++) {
        await tester.pump(const Duration(milliseconds: 50));
        expectFrame();
      }

      expectFrame();
      if (dismissal.grid) {
        imagesAllowed = false;
        await _denyOnGrid(
          tester,
          client: client,
          thumbnails: thumbnails!,
          months: months!,
          accepted: accepted,
          session: active,
          fetch: fetch,
          item: shown,
        );
      } else {
        held[shown.id]!.complete(_typedProblem(dismissal.status));
      }
      bool dismissed() => dismissal.covered
          ? observer.removed.contains(viewerRoute)
          : observer.pops > 0;
      // An own answer arrives through real async work and removes the route in
      // the same call; a grid removal is post-frame, so frames must run.
      for (var i = 0; i < 80 && !dismissed(); i++) {
        await tester.idle();
        if (dismissed()) break;
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        if (dismissal.grid) {
          await tester.pump();
          expectFrame();
        }
      }
      expect(dismissed(), isTrue, reason: 'the viewer route was dismissed');
      expectFrame();
      await tester.pump();
      if (!dismissal.covered) {
        // A pop animates out; allowSnapshotting is off, so every frame is checked.
        expectFrame();
        await tester.pump(const Duration(milliseconds: 500));
      }
      expect(viewer.mounted, isFalse, reason: 'the viewer element unmounted');
      expectCoverFocus();
      await tester.pump();
      expectCoverFocus();
      expect(viewerRoute.isActive, isFalse);
      if (provider != null) {
        for (var i = 0; i < 40; i++) {
          if (!PaintingBinding.instance.imageCache.containsKey(provider)) break;
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 25)),
          );
        }
        expect(
          PaintingBinding.instance.imageCache.containsKey(provider),
          isFalse,
          reason: 'the denied preview was evicted',
        );
      }

      if (!dismissal.grid) {
        expect(client.delivered, [
          (
            asset: _localId(shown),
            status: dismissal.status,
            type: _problemTypes[dismissal.status]!,
          ),
        ], reason: 'only the typed error was delivered, never a 200 body');
        expect(
          client.previewBodies,
          isEmpty,
          reason: 'no unheld fallback 200 preview request',
        );
      }
      expect(quarantined, dismissal.status != 401);
      expect(reauthentications, 0, reason: 'no reauthentication callback');
      if (dismissal.status == 401) {
        expect(
          find.text('Sign in again to view your library.', skipOffstage: false),
          findsOneWidget,
          reason: 'built, offstage-safe, before any semantics are claimed',
        );
        expect(tester.binding.takeAnnouncements(), isEmpty);
      }
      if (dismissal.covered) {
        expect(observer.removed.where((r) => identical(r, viewerRoute)), [
          viewerRoute,
        ]);
        expect(
          observer.pops,
          0,
          reason: 'covered route is removed, not popped',
        );
        expect(cover.isCurrent, isTrue);
        expect(find.text('Cover remains visible'), findsOneWidget);
        expectCoverFocus();
        navigator.pop();
        await tester.pumpAndSettle();
      } else {
        expect(observer.pops, 1);
        expect(observer.removed, isEmpty);
        await tester.pumpAndSettle();
      }
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      if (dismissal.status == 401) {
        expect(
          find.text('Sign in again to view your library.'),
          findsOneWidget,
          reason: 'onstage once uncovered',
        );
        final semantics = tester.ensureSemantics();
        await tester.pump();
        expectLiveNotice(tester, 'Sign in again to view your library.');
        expect(tester.binding.takeAnnouncements(), isEmpty);
        semantics.dispose();
        expect(
          signOutCalls,
          0,
          reason: 'Library policy keeps account signed in',
        );
      } else {
        for (final (item, kept) in [
          (shown, false),
          (sibling, true),
          if (dismissal.moved) (source, true),
        ]) {
          expect(
            find.byKey(ValueKey('photos-library-item-${item.id}')),
            kept ? findsOneWidget : findsNothing,
            reason: kept
                ? 'the tile stays attached'
                : 'the denied tile is gone',
          );
        }
      }
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('late_held_response_after_close_is_inert', (tester) async {
    for (final lateStatus in [200, 403]) {
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-late-held'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient();
      addTearDown(client.close);
      final a = _item(6, 0);
      final b = _item(6, 1);
      final held = {
        a.id: Completer<http.StreamedResponse>(),
        b.id: Completer<http.StreamedResponse>(),
      };
      for (final item in [a, b]) {
        client.heldPreviewResponses[_localId(item)] = held[item.id]!;
      }
      final observer = _RecordingNavigatorObserver();
      final driver = PhotosLibraryStillPreviewDriver();
      PhotosLibraryMonthLoader? months;
      await tester.pumpWidget(
        _app(
          _screen(
            session: active,
            client: client,
            driver: driver,
            onMonthLoaderCreated: (loader) => months = loader,
          ),
          observer: observer,
        ),
      );
      await tester.tap(await _showJune(tester));
      await settle(tester, done: () => _previewRequests(client).isNotEmpty);
      final accepted = months!.captureAcceptedMonth('2026-06')!;
      driver.debugMoveStillPreview(PhotosLibraryStillDirection.next);
      await tester.pump();
      await settle(tester, done: () => _previewRequests(client).length == 2);
      expect(
        [for (final a in tester.takeAnnouncements()) a.message],
        ['Photo 1 of 40', 'Photo 2 of 40'],
        reason: 'opening and moving announce the position, drained here',
      );
      held[b.id]!.complete(_typedProblem(403));
      await settle(tester, done: () => observer.pops == 1);
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(months!.containsAcceptedItem(accepted, b), isFalse);
      final pushes = observer.pushed.length;
      expect(
        [for (final a in tester.takeAnnouncements()) a.message],
        ['Preview closed'],
        reason: "B's own dismissal announces once; the late A adds nothing",
      );

      held[a.id]!.complete(
        lateStatus == 200
            ? http.StreamedResponse(Stream.value(_pixel), 200)
            : _typedProblem(lateStatus),
      );
      for (var i = 0; i < 10; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        await tester.pump();
      }
      final reason = 'late $lateStatus for A';
      expect(client.delivered, [
        (asset: _localId(b), status: 403, type: _problemTypes[403]!),
        (
          asset: _localId(a),
          status: lateStatus,
          type: lateStatus == 200 ? 'none' : _problemTypes[lateStatus]!,
        ),
      ], reason: '$reason was received, and ignored');
      expect(
        find.byType(PhotosLibraryStillPreview),
        findsNothing,
        reason: reason,
      );
      expect(find.byType(Image), findsNothing, reason: reason);
      expect(tester.takeAnnouncements(), isEmpty, reason: reason);
      expect(months!.containsAcceptedItem(accepted, a), isTrue, reason: reason);
      expect(
        find.byKey(ValueKey('photos-library-item-${a.id}')),
        findsOneWidget,
        reason: reason,
      );
      expect(observer.pops, 1, reason: reason);
      expect(observer.pushed, hasLength(pushes), reason: reason);
      expect(observer.removed, isEmpty, reason: reason);
      await tester.pumpWidget(const SizedBox());
    }
    expect(tester.takeException(), isNull);
  });

  for (final decodedPreview in [false, true]) {
    testWidgets(
      'thumbnail_401_retires_${decodedPreview ? 'decoded' : 'pending'}_preview',
      (tester) async {
        final locks = (await tester.runAsync(
          () => Directory.systemTemp.createTemp('photos-thumb-401-preview'),
        ))!;
        addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
        final tokenClient = http_testing.MockClient(
          (_) async => http.Response(
            jsonEncode({'error': 'invalid_grant'}),
            400,
            headers: const {'content-type': 'application/json'},
          ),
        );
        addTearDown(tokenClient.close);
        final active = await _session(tester, locks, tokenClient: tokenClient);
        final client = _LibraryClient()..autoPreviewBytes = decodedPreview;
        addTearDown(client.close);
        final item = _item(6, 0);
        var targetThumbnailCalls = 0;
        final targetThumbnailGate = Completer<void>();
        var signOutCalls = 0;
        final observer = _RecordingNavigatorObserver();
        final thumbnailClient = OwnerAlbumContentsClient(
          session: active,
          httpClient: client,
          isCurrent: () => true,
          onAuthenticationFailure: (_) async => signOutCalls++,
          endSessionOnAuthenticationFailure: false,
        );
        Future<Stream<List<int>>> fetch({
          required String assetId,
          required String thumbV,
          required ThumbnailTransfer transfer,
          required bool Function() canSendRequest,
        }) async {
          if (assetId == item.id && ++targetThumbnailCalls == 1) {
            await targetThumbnailGate.future;
          }
          return thumbnailClient.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          );
        }

        PhotosLibraryThumbnailLoader? thumbnailLoader;
        await tester.pumpWidget(
          _app(
            _screen(
              session: active,
              client: client,
              thumbnailFetch: fetch,
              onThumbnailLoaderCreated: (loader) => thumbnailLoader = loader,
            ),
            observer: observer,
          ),
        );
        await settle(
          tester,
          done: () => find
              .byKey(
                ValueKey(
                  'photos-library-item-${_item(7, 0, kind: 'video').id}',
                ),
              )
              .evaluate()
              .isNotEmpty,
        );
        await tester.tap(
          find.byKey(const ValueKey('photos-library-older-action')),
        );
        final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
        await settle(tester, done: () => tile.evaluate().isNotEmpty);
        await tester.ensureVisible(tile);
        await tester.tap(tile);
        await settle(tester, done: () => client.previewStarted.isCompleted);
        final previewRoute = observer.pushed.last;
        ImageProvider<Object>? decodedProvider;
        if (decodedPreview) {
          decodedProvider = await _visibleDecodedPreview(tester);
          expect(_previewPaintSuppressed(tester), isFalse);
          expect(
            PaintingBinding.instance.imageCache.containsKey(decodedProvider),
            isTrue,
          );
          expect(_previewImage(tester), findsOneWidget);
        }

        // The grid's own request for this tile started before it was tapped and is still in
        // flight; the server now answers it with a 401.
        expect(targetThumbnailCalls, 1);
        client.thumbnailStatus = 401;
        targetThumbnailGate.complete();
        for (var attempt = 0; attempt < 80; attempt++) {
          await tester.idle();
          if (thumbnailLoader!.inFlight == 0) break;
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 25)),
          );
        }
        await tester.idle();
        expect(thumbnailLoader!.inFlight, 0, reason: 'the 401 was delivered');
        await tester.pump();
        expect(
          _previewPaintSuppressed(tester),
          isTrue,
          reason: 'the first frame after the 401 paints nothing of the photo',
        );
        expect(find.semantics.byLabel('Photo preview'), findsNothing);
        expect(find.bySemanticsLabel('Photo preview'), findsNothing);
        expect(
          find.text('Still preview'),
          findsOneWidget,
          reason: '401 hides and evicts the preview before route dismissal',
        );
        expect(
          previewRoute.navigator,
          isNotNull,
          reason: 'the owned route is still in its dismissal transition',
        );
        if (decodedPreview) {
          expect(
            PaintingBinding.instance.imageCache.containsKey(decodedProvider!),
            isFalse,
            reason: 'thumbnail 401 evicts a decoded preview immediately',
          );
        }
        await settle(
          tester,
          done: () => find.text('Still preview').evaluate().isEmpty,
        );
        expect(find.text('Still preview'), findsNothing);
        expect(
          find.text('Sign in again to view your library.'),
          findsOneWidget,
        );
        expect(
          signOutCalls,
          0,
          reason: 'Library reauthentication stays scoped',
        );
        if (!decodedPreview) {
          expect(client.previewBodyCancelled.single, isTrue);
        }
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final decodeFailure in [false, true]) {
    testWidgets(
      'preview_${decodeFailure ? 'decode' : 'derivative'}_failure_retries_same_rendition',
      (tester) async {
        final locks = (await tester.runAsync(
          () => Directory.systemTemp.createTemp('photos-preview-retry'),
        ))!;
        addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
        final active = await _session(tester, locks);
        final client = _LibraryClient();
        addTearDown(client.close);
        http.StreamedResponse response(
          int status,
          List<int> body,
          String type,
        ) => http.StreamedResponse(
          Stream.value(body),
          status,
          headers: {'content-type': type},
        );
        if (decodeFailure) {
          client.previewResponses.add(
            response(200, const [1, 2, 3], 'image/png'),
          );
        } else {
          client.previewResponses.add(
            response(
              404,
              utf8.encode(
                jsonEncode({
                  'type': 'urn:stube:problem:derivative-unavailable',
                  'title': 'Preview derivative unavailable',
                  'status': 404,
                }),
              ),
              'application/problem+json',
            ),
          );
        }
        client.previewResponses.add(response(200, _pixel, 'image/png'));

        await tester.pumpWidget(_app(_screen(session: active, client: client)));
        await settle(
          tester,
          done: () => find
              .byKey(
                ValueKey(
                  'photos-library-item-${_item(7, 0, kind: 'video').id}',
                ),
              )
              .evaluate()
              .isNotEmpty,
        );
        await tester.tap(
          find.byKey(const ValueKey('photos-library-older-action')),
        );
        final item = _item(6, 0);
        final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
        await settle(tester, done: () => tile.evaluate().isNotEmpty);
        await tester.ensureVisible(tile);
        await tester.tap(tile);
        final visibleError = decodeFailure
            ? find.text('Could not display preview')
            : find.text('Preview derivative unavailable');
        await settle(tester, done: () => visibleError.evaluate().isNotEmpty);
        expect(visibleError, findsOneWidget);
        expect(find.text('Retry'), findsOneWidget);
        List<http.BaseRequest> previewRequests() => client.requests
            .where((request) => request.url.path.endsWith('/thumbnail/preview'))
            .toList();
        final firstRequest = previewRequests().single;
        expect(firstRequest.url.queryParameters['v'], item.thumbV);
        expect(firstRequest.headers['authorization'], 'Bearer $accessToken');

        await tester.tap(find.text('Retry'));
        await _visibleDecodedPreview(tester);
        expect(visibleError, findsNothing);
        expect(_previewImage(tester), findsOneWidget);
        final requestsAfterRetry = previewRequests();
        expect(requestsAfterRetry, hasLength(2));
        for (final request in requestsAfterRetry) {
          expect(request.url.path, endsWith('/thumbnail/preview'));
          expect(request.url.queryParameters['v'], item.thumbV);
          expect(request.headers['authorization'], 'Bearer $accessToken');
        }
        await tester.tap(find.byTooltip('Back to Library'));
        await tester.pumpAndSettle();
        expect(
          find.byKey(ValueKey('photos-library-item-${item.id}')),
          findsOneWidget,
        );
        expect(_previewImage(tester), findsNothing);
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final variant in _keyedRemovals) {
    testWidgets(
      'keyed_removal_revokes_${variant.name}_preview_on_first_frame',
      (tester) async {
        final oldLocks = (await tester.runAsync(
          () => Directory.systemTemp.createTemp('photos-keyed-old'),
        ))!;
        final newLocks = (await tester.runAsync(
          () => Directory.systemTemp.createTemp('photos-keyed-new'),
        ))!;
        addTearDown(() async {
          await tester.runAsync(() => oldLocks.delete(recursive: true));
          await tester.runAsync(() => newLocks.delete(recursive: true));
        });
        final oldSession = await _session(tester, oldLocks, id: 'keyed-old');
        final newSession = await _session(tester, newLocks, id: 'keyed-new');
        final client = _LibraryClient()..autoPreviewBytes = variant.decoded;
        addTearDown(client.close);
        final observer = _RecordingNavigatorObserver();
        final active = ValueNotifier<AccountSession?>(oldSession);
        addTearDown(active.dispose);
        await tester.pumpWidget(_keyedApp(active, client, observer));
        await _openJunePreview(tester, client);
        final previewRoute = observer.pushed.last;
        final provider = variant.decoded
            ? await _visibleDecodedPreview(tester)
            : null;
        MaterialPageRoute<void>? cover;
        if (variant.cover) {
          cover = MaterialPageRoute<void>(
            builder: (_) =>
                const Scaffold(body: Text('Account picker remains')),
          );
          final navigator = tester.state<NavigatorState>(
            find.byType(Navigator),
          );
          unawaited(navigator.push<void>(cover));
          await tester.pumpAndSettle();
        }

        final announced = find.semantics.byLabel('Photo preview');
        if (variant.decoded && !variant.cover) {
          expect(announced, findsOneWidget);
        }
        active.value = variant.signOut ? null : newSession;
        await tester.pump();

        if (!variant.cover) {
          expect(
            _previewPaintSuppressed(tester),
            isTrue,
            reason: 'the first frame after the keyed removal paints no photo',
          );
          expect(announced, findsNothing);
        }
        if (provider != null) {
          expect(
            PaintingBinding.instance.imageCache.containsKey(provider),
            isFalse,
          );
        }
        await tester.pumpAndSettle();

        expect(previewRoute.isActive, isFalse);
        expect(find.text('Still preview'), findsNothing);
        expect(observer.pops, variant.cover ? 0 : 1);
        expect(observer.removes, variant.cover ? 1 : 0);
        if (cover != null) {
          expect(cover.isCurrent, isTrue);
          expect(find.text('Account picker remains'), findsOneWidget);
        }
        if (!variant.decoded) {
          expect(client.previewBodyCancelled.single, isTrue);
        }
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('reparented_library_screen_revokes_preview_and_opens_new_one', (
    tester,
  ) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-reparent'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final active = await _session(tester, locks, id: 'reparent');
    final client = _LibraryClient()..autoPreviewBytes = true;
    addTearDown(client.close);
    final observer = _RecordingNavigatorObserver();
    final screen = _screen(key: GlobalKey(), session: active, client: client);
    final moved = ValueNotifier<bool>(false);
    addTearDown(moved.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        navigatorObservers: [observer],
        home: ValueListenableBuilder<bool>(
          valueListenable: moved,
          builder: (_, value, _) => Scaffold(
            body: value
                ? Padding(padding: EdgeInsets.zero, child: screen)
                : screen,
          ),
        ),
      ),
    );
    await _openJunePreview(tester, client);
    final previewRoute = observer.pushed.last;
    final provider = await _visibleDecodedPreview(tester);

    moved.value = true;
    await tester.pump();

    expect(_previewPaintSuppressed(tester), isTrue);
    expect(find.semantics.byLabel('Photo preview'), findsNothing);
    expect(PaintingBinding.instance.imageCache.containsKey(provider), isFalse);
    await tester.pumpAndSettle();
    expect(previewRoute.isActive, isFalse);
    expect(observer.pops, 1);
    expect(find.text('Still preview'), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);

    final tile = find.byKey(ValueKey('photos-library-item-${_item(6, 0).id}'));
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    await _visibleDecodedPreview(tester);
    expect(find.text('Still preview'), findsOneWidget);
    expect(_previewPaintSuppressed(tester), isFalse);
    expect(tester.takeException(), isNull);
  });

  for (final switchAccount in [false, true]) {
    testWidgets(
      switchAccount
          ? 'preview_retry_after_is_not_read_by_another_account'
          : 'preview_retry_after_survives_back_and_reopen',
      (tester) async {
        final dirs = [
          for (final name in ['a', 'b'])
            (await tester.runAsync(
              () => Directory.systemTemp.createTemp('photos-hold-$name'),
            ))!,
        ];
        addTearDown(() async {
          for (final dir in dirs) {
            await tester.runAsync(() => dir.delete(recursive: true));
          }
        });
        final first = await _session(tester, dirs[0], id: 'hold-a');
        final second = await _session(
          tester,
          dirs[1],
          id: 'hold-b',
          account: 'stube:identity:account:other',
        );
        var clock = DateTime.utc(2026, 7, 5, 12);
        final client = _LibraryClient()..autoPreviewBytes = true;
        addTearDown(client.close);
        client.previewResponses.add(
          _problemResponse(
            429,
            type: 'urn:stube:problem:rate-limited',
            headers: {'retry-after': '30'},
          ),
        );
        PhotosLibraryScreen screenFor(AccountSession s) =>
            _screen(session: s, client: client, now: () => clock);
        final current = ValueNotifier<PhotosLibraryScreen>(screenFor(first));
        addTearDown(current.dispose);
        await tester.pumpWidget(_appWithScreen(current));
        var tile = await _showJune(tester);
        await tester.tap(tile);
        await settle(
          tester,
          done: () => find.text('Retry in 30 s').evaluate().isNotEmpty,
        );
        expect(_previewRequests(client), hasLength(1));
        await tester.tap(find.byTooltip('Back to Library'));
        await tester.pumpAndSettle();

        if (switchAccount) {
          current.value = screenFor(second);
          tester.takeAnnouncements();
          tile = await _showJune(tester);
          await tester.tap(tile);
          await _visibleDecodedPreview(tester);
          expect(_previewRequests(client), hasLength(2));
          expect(find.textContaining('Retry in'), findsNothing);
          return;
        }
        await tester.tap(tile);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.text('Retry in 30 s'), findsOneWidget);
        expect(_previewRequests(client), hasLength(1));
        clock = clock.add(const Duration(seconds: 31));
        await tester.pump(const Duration(seconds: 1));
        expect(find.text('Retry'), findsOneWidget);
        expect(_previewRequests(client), hasLength(1));
        await tester.tap(find.text('Retry'));
        await _visibleDecodedPreview(tester);
        expect(_previewRequests(client), hasLength(2));
      },
    );
  }

  for (final status in [403, 404]) {
    testWidgets('untyped_${status}_preview_error_is_retryable_and_keeps_tile', (
      tester,
    ) async {
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-untyped-preview'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient()..autoPreviewBytes = true;
      addTearDown(client.close);
      client.previewResponses.add(_problemResponse(status));
      final observer = _RecordingNavigatorObserver();
      await tester.pumpWidget(
        _app(
          _screen(session: active, client: client),
          observer: observer,
        ),
      );
      final tile = await _showJune(tester);
      await tester.tap(tile);
      await settle(
        tester,
        done: () => find.text('Retry').evaluate().isNotEmpty,
      );

      expect(find.text('Still preview'), findsOneWidget);
      expect(find.text('Retry'), findsOneWidget);
      expect(observer.pops, 0);
      await tester.tap(find.text('Retry'));
      await _visibleDecodedPreview(tester);
      expect(_previewRequests(client), hasLength(2));
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      expect(tile, findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  for (final decode in [false, true]) {
    Future<void> openError(
      WidgetTester tester,
      _LibraryClient client, {
      VoidCallback? whileLoading,
    }) async {
      final held = Completer<http.StreamedResponse>();
      client.heldPreviewResponse = held;
      await tester.tap(await _showJune(tester));
      await settle(tester, done: () => client.previewStarted.isCompleted);
      whileLoading?.call();
      held.complete(
        decode
            ? http.StreamedResponse(
                Stream.value(const [1, 2, 3]),
                200,
                headers: {'content-type': 'image/png'},
              )
            : _problemResponse(500, type: 'urn:stube:problem:internal'),
      );
      await settle(
        tester,
        done: () => find.text('Retry').evaluate().isNotEmpty,
      );
    }

    final kind = decode ? 'decode' : 'request';
    testWidgets('preview_${kind}_error_fits_short_landscape_at_double_text', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-short-error'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient()..autoPreviewBytes = true;
      addTearDown(client.close);
      await tester.pumpWidget(_app(_screen(session: active, client: client)));
      await openError(
        tester,
        client,
        whileLoading: () {
          tester.view.physicalSize = const Size(640, 240);
          tester.platformDispatcher.textScaleFactorTestValue = 2;
        },
      );

      expect(tester.takeException(), isNull);
      client.heldPreviewResponse = null;
      await tester.ensureVisible(find.text('Retry'));
      await tester.tap(find.text('Retry'));
      await _visibleDecodedPreview(tester);
      expect(_previewRequests(client), hasLength(2));
    });

    testWidgets('preview_${kind}_error_is_a_live_region_outside_image_label', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-live-error'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient();
      addTearDown(client.close);
      await tester.pumpWidget(_app(_screen(session: active, client: client)));
      FocusNode? focusWhileLoading;
      await openError(
        tester,
        client,
        whileLoading: () =>
            focusWhileLoading = FocusManager.instance.primaryFocus,
      );

      final title = decode ? 'Could not display preview' : 'Slow down';
      final flags = tester
          .getSemantics(find.text(title))
          .getSemanticsData()
          .flagsCollection;
      expect(flags.isLiveRegion, isTrue);
      expect(flags.isImage, isFalse);
      expect(find.semantics.byLabel('Photo preview'), findsNothing);
      expect(FocusManager.instance.primaryFocus, focusWhileLoading);
      semantics.dispose();
    });
  }

  testWidgets('preview_and_thumbnail_transfers_release_slots_in_the_sdk', (
    tester,
  ) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-transfer-release'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final active = await _session(tester, locks);
    final client = _LibraryClient();
    addTearDown(client.close);
    final sdk = _sdkClient(active, client);
    final id = _item(6, 0).id;
    Future<Stream<List<int>>> preview(ThumbnailTransfer transfer) =>
        sdk.getAssetThumbnail(
          assetId: id,
          variant: 'preview',
          version: 'v1',
          transfer: transfer,
        );
    const wait = Duration(seconds: 2);
    await tester.runAsync(() async {
      client.autoPreviewBytes = true;
      final completed = ThumbnailTransfer();
      await (await preview(completed)).drain<void>();
      await completed.released.timeout(wait);

      client.previewResponses.add(
        _problemResponse(500, type: 'urn:stube:problem:internal'),
      );
      final failed = ThumbnailTransfer();
      await expectLater(preview(failed), throwsA(isA<StubeProblem>()));
      await failed.released.timeout(wait);

      client.autoPreviewBytes = false;
      final cancelled = ThumbnailTransfer();
      final subscription = (await preview(cancelled)).listen((_) {});
      cancelled.cancel();
      await subscription.cancel();
      await cancelled.released.timeout(wait);
    });
  });

  testWidgets('thumbnail_queue_advances_when_sdk_transfers_release', (
    tester,
  ) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-queue-release'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    final active = await _session(tester, locks);
    final client = _LibraryClient();
    addTearDown(client.close);
    final sdk = _sdkClient(active, client);
    final loader = PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => sdk.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
    );
    addTearDown(loader.dispose);
    for (var n = 0; n < 9; n++) {
      loader.demand(_item(6, n));
    }
    int thumbnailRequests() => client.requests
        .where((request) => request.url.path.endsWith('/thumbnail/thumb'))
        .length;
    await tester.runAsync(() async {
      for (var i = 0; i < 80; i++) {
        if (thumbnailRequests() == 9 && loader.inFlight == 0) break;
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
    });

    expect(thumbnailRequests(), 9, reason: 'queued requests started');
    expect(loader.inFlight, 0);
  });
}

OwnerAlbumContentsClient _sdkClient(AccountSession s, _LibraryClient http) =>
    OwnerAlbumContentsClient(
      session: s,
      httpClient: http,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      endSessionOnAuthenticationFailure: false,
    );

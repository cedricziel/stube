import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show SemanticsAction, Tristate;

import 'package:flutter/foundation.dart' show ValueListenable, ValueNotifier;
import 'package:flutter/semantics.dart' show SemanticsNode;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart' as http_testing;
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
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
  var autoPreviewBytes = false;
  var thumbnailStatus = 200;
  Completer<http.StreamedResponse>? heldPreviewResponse;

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
      if (thumbnailStatus != 200) {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': 'urn:stube:problem:unauthenticated',
                'title': 'Sign in required',
                'status': thumbnailStatus,
              }),
            ),
          ),
          thumbnailStatus,
          headers: const {'content-type': 'application/problem+json'},
        );
      }
      return http.StreamedResponse(Stream.value(_pixel), 200);
    }
    if (path.endsWith('/thumbnail/preview')) {
      if (!previewStarted.isCompleted) previewStarted.complete(request);
      if (previewResponses.isNotEmpty) return previewResponses.removeAt(0);
      final held = heldPreviewResponse;
      if (held != null) return held.future;
      final index = previewBodies.length;
      final body = StreamController<List<int>>(
        onCancel: () => previewBodyCancelled[index] = true,
      );
      previewBodies.add(body);
      previewBodyCancelled.add(false);
      if (autoPreviewBytes) {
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
  http.Client? tokenClient,
}) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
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
        subject: subject,
        sessionId: id,
        household: 'stube:identity:household:h1',
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: subject,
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

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pushed.add(route);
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
  final imageFinder = find.byWidgetPredicate((widget) => widget is Image);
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

PhotosLibraryScreen _screen({
  required AccountSession session,
  required _LibraryClient client,
  PhotosThumbnailFetch? thumbnailFetch,
  ValueChanged<AccountSession>? onReauthenticate,
  ValueChanged<AccountSession>? onPreviewAuthenticationFailure,
  ValueChanged<PhotosLibraryThumbnailLoader>? onThumbnailLoaderCreated,
}) => PhotosLibraryScreen(
  session: session,
  createLoader: (active) => PhotosLibraryMonthLoader(
    readBuckets: () async => PhotosTimelineBucketList.fromJson({
      'buckets': [
        {'count': 1, 'etag': 'july', 'key': '2026-07'},
        {'count': 40, 'etag': 'june', 'key': '2026-06'},
      ],
    }),
    readMonth: (key) async => PhotosTimelineBucketContents.fromJson({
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
  ),
  isSessionActive: (_) => true,
  createThumbnailLoader: (active, _) {
    final loader = PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch:
          thumbnailFetch ??
          ({required assetId, required thumbV, required transfer}) async =>
              Stream<List<int>>.value(_pixel),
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
      expect(tester.getSemantics(julyTile).getSemanticsData().actions, 0);
      expect(_tapActionCount(tester.getSemantics(julyTile)), 0);
      await tester.tap(julyTile);
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(
        client.requests.where(
          (request) => request.url.path.endsWith('/thumbnail/preview'),
        ),
        isEmpty,
        reason: 'video tiles expose no Open action',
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
      final offset = scrollState.position.pixels;
      expect(offset, greaterThan(0));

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
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester, done: () => client.previewStarted.isCompleted);
      expect(client.previewStarted.isCompleted, isTrue);
      final previewRequest = await client.previewStarted.future;
      expect(find.text('Still preview'), findsOneWidget);
      await _visibleDecodedPreview(tester);
      expect(find.byType(Image), findsOneWidget);

      expect(previewRequest.url.path, endsWith('/thumbnail/preview'));
      expect(previewRequest.url.queryParameters['v'], item.thumbV);
      expect(previewRequest.headers['authorization'], 'Bearer $accessToken');

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();

      expect(
        find.byKey(ValueKey('photos-library-item-${item.id}')),
        findsOneWidget,
      );
      expect(scrollState.position.pixels, closeTo(offset, 0.01));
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
      await tester.binding.handlePopRoute();
      expect(client.previewBodyCancelled.last, isTrue);
      await tester.pumpAndSettle();
      expect(find.text('Still preview'), findsNothing);
      expect(scrollState.position.pixels, closeTo(offset, 0.01));
      expect(tester.takeException(), isNull);
      semantics.dispose();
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
    expect(find.byType(Image), findsOneWidget);

    await tester.pumpWidget(
      _app(
        _screen(session: newSession, client: client),
        observer: observer,
      ),
    );
    expect(find.byType(Image), findsNothing);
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
    expect(find.byType(Image), findsOneWidget);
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
    expect(previewRoute.isActive, isFalse);
    expect(cover.isCurrent, isTrue);
    expect(find.text('Account picker remains'), findsOneWidget);
    expect(find.text('Still preview'), findsNothing);
    navigator.pop();
    await tester.pumpAndSettle();
    expect(find.byType(Image), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  for (final status in [401, 403]) {
    testWidgets('covered_preview_${status}_removes_only_its_owned_route', (
      tester,
    ) async {
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-covered-preview'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final tokenClient = status == 401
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
      final client = _LibraryClient();
      final heldResponse = Completer<http.StreamedResponse>();
      client.heldPreviewResponse = heldResponse;
      final observer = _RecordingNavigatorObserver();
      var reauthentications = 0;
      var signOutCalls = 0;
      addTearDown(client.close);

      await tester.pumpWidget(
        _app(
          _screen(
            session: active,
            client: client,
            onReauthenticate: (_) => reauthentications++,
            onPreviewAuthenticationFailure: (_) => signOutCalls++,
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
      final item = _item(6, 0);
      final tile = find.byKey(ValueKey('photos-library-item-${item.id}'));
      await settle(tester, done: () => tile.evaluate().isNotEmpty);
      await tester.ensureVisible(tile);
      await tester.tap(tile);
      await settle(tester, done: () => client.previewStarted.isCompleted);
      final ownedPreviewRoute = observer.pushed.last;

      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      final cover = MaterialPageRoute<void>(
        settings: const RouteSettings(name: 'covering-route'),
        builder: (_) => const Scaffold(body: Text('Cover remains visible')),
      );
      unawaited(navigator.push<void>(cover));
      await tester.pumpAndSettle();
      expect(cover.isCurrent, isTrue);
      expect(ownedPreviewRoute.isActive, isTrue);
      expect(ownedPreviewRoute.isCurrent, isFalse);

      final type = status == 401
          ? 'urn:stube:problem:unauthenticated'
          : 'urn:stube:problem:forbidden';
      heldResponse.complete(
        http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': type,
                'title': status == 401 ? 'Sign in required' : 'Access denied',
                'status': status,
              }),
            ),
          ),
          status,
          headers: const {'content-type': 'application/problem+json'},
        ),
      );
      await settle(
        tester,
        done: () =>
            observer.removed.contains(ownedPreviewRoute) ||
            reauthentications > 0 ||
            find.text('Access denied').evaluate().isNotEmpty,
      );
      expect(
        observer.removed,
        contains(ownedPreviewRoute),
        reason:
            'pops=${observer.pops}, active=${ownedPreviewRoute.isActive}, '
            'current=${ownedPreviewRoute.isCurrent}, requests=${client.requests.length}, '
            'cover=${cover.isCurrent}',
      );
      expect(ownedPreviewRoute.isActive, isFalse);
      expect(cover.isCurrent, isTrue);
      expect(find.text('Cover remains visible'), findsOneWidget);
      expect(
        observer.pops,
        0,
        reason: 'covered route is removed, cover is not popped',
      );
      expect(reauthentications, 0);

      navigator.pop();
      await tester.pumpAndSettle();
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      if (status == 403) {
        expect(
          find.byKey(ValueKey('photos-library-item-${item.id}')),
          findsNothing,
        );
      } else {
        expect(
          find.text('Sign in again to view your library.'),
          findsOneWidget,
        );
        expect(
          signOutCalls,
          0,
          reason: 'Library policy keeps account signed in',
        );
      }
      expect(tester.takeException(), isNull);
    });
  }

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
        var signOutCalls = 0;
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
        }) async {
          if (assetId == item.id) targetThumbnailCalls++;
          return thumbnailClient.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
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
        ImageProvider<Object>? decodedProvider;
        if (decodedPreview) {
          decodedProvider = await _visibleDecodedPreview(tester);
          expect(
            PaintingBinding.instance.imageCache.containsKey(decodedProvider),
            isTrue,
          );
          expect(find.byType(Image), findsOneWidget);
        }

        client.thumbnailStatus = 401;
        thumbnailLoader!.reset(
          accountKey: active.record.accountId,
          fetch: fetch,
        );
        await settle(
          tester,
          done: () =>
              targetThumbnailCalls > 1 &&
              find.text('Still preview').evaluate().isEmpty,
        );
        await tester.pump();
        expect(find.byType(Image), findsNothing);
        expect(find.bySemanticsLabel('Photo preview'), findsNothing);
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
        expect(find.byType(Image), findsOneWidget);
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
        expect(find.byType(Image), findsNothing);
        expect(tester.takeException(), isNull);
      },
    );
  }
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show SemanticsAction, Tristate;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

final _pixel = Uint8List.fromList(
  base64.decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j/a0AAAAASUVORK5CYII=',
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
      return http.StreamedResponse(Stream.value(_pixel), 200);
    }
    if (path.endsWith('/thumbnail/preview')) {
      if (!previewStarted.isCompleted) previewStarted.complete(request);
      final index = previewBodies.length;
      final body = StreamController<List<int>>(
        onCancel: () => previewBodyCancelled[index] = true,
      );
      previewBodies.add(body);
      previewBodyCancelled.add(false);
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
}) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
    secrets: FakeSecrets(),
    httpClient: silentNetwork(),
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

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pops++;
  }
}

Widget _app(PhotosLibraryScreen screen, {NavigatorObserver? observer}) =>
    MaterialApp(
      theme: StubeTheme.light(),
      navigatorObservers: [?observer],
      home: Scaffold(body: screen),
    );

PhotosLibraryScreen _screen({
  required AccountSession session,
  required _LibraryClient client,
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
  createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
    accountKey: active.record.accountId,
    fetch: ({required assetId, required thumbV, required transfer}) async =>
        Stream<List<int>>.value(_pixel),
  ),
  createPreviewClient: ({required session, required isCurrent}) =>
      OwnerAlbumContentsClient(
        session: session,
        httpClient: client,
        isCurrent: isCurrent,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      ),
);

void main() {
  testWidgets(
    'signed_in_library_opens_older_still_and_back_restores_exact_month_offset',
    (tester) async {
      platform(TargetPlatform.android);
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-library-preview-route'),
      ))!;
      addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
      final active = await _session(tester, locks);
      final client = _LibraryClient();
      addTearDown(client.close);
      final semantics = tester.ensureSemantics();

      await tester.pumpWidget(_app(_screen(session: active, client: client)));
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

      expect(previewRequest.url.path, endsWith('/thumbnail/preview'));
      expect(previewRequest.url.queryParameters['v'], item.thumbV);
      expect(previewRequest.headers['authorization'], 'Bearer $accessToken');

      await tester.tap(find.byTooltip('Back to Library'));
      expect(
        client.previewBodyCancelled.single,
        isTrue,
        reason: 'Back retires transfer before route disposal',
      );
      client.previewBodies.single.add(_pixel);
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.bySemanticsLabel('Photo preview'), findsNothing);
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

    await tester.pumpWidget(
      _app(
        _screen(session: newSession, client: client),
        observer: observer,
      ),
    );
    expect(client.previewBodyCancelled.single, isTrue);
    client.previewBodies.single.add(_pixel);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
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
}

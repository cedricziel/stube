import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_grid_viewport.dart';
import 'support/semantics_labels.dart';
import 'support/vertical_scrollable.dart';

Uint8List _pngWide(int width) {
  final crcTable = List<int>.generate(256, (n) {
    var c = n;
    for (var k = 0; k < 8; k++) {
      c = c & 1 == 1 ? 0xedb88320 ^ (c >> 1) : c >> 1;
    }
    return c;
  });
  int crc(List<int> bytes) {
    var c = 0xffffffff;
    for (final b in bytes) {
      c = crcTable[(c ^ b) & 0xff] ^ (c >> 8);
    }
    return c ^ 0xffffffff;
  }

  List<int> chunk(String type, List<int> data) {
    final body = [...type.codeUnits, ...data];
    return [
      ...(ByteData(4)..setUint32(0, data.length)).buffer.asUint8List(),
      ...body,
      ...(ByteData(4)..setUint32(0, crc(body))).buffer.asUint8List(),
    ];
  }

  final header = ByteData(13)
    ..setUint32(0, width)
    ..setUint32(4, 1)
    ..setUint8(8, 8)
    ..setUint8(9, 0);
  return Uint8List.fromList([
    0x89,
    0x50,
    0x4e,
    0x47,
    0x0d,
    0x0a,
    0x1a,
    0x0a,
    ...chunk('IHDR', header.buffer.asUint8List()),
    ...chunk('IDAT', zlib.encode([0, ...List<int>.filled(width, 128)])),
    ...chunk('IEND', const []),
  ]);
}

bool _cached(ImageProvider image) => PaintingBinding.instance.imageCache
    .statusForKey(image as MemoryImage)
    .tracked;

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-screen');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<AccountSession> session(
    WidgetTester tester, {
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
          sessionId: 'synthetic-session',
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

  Widget app(Widget screen) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(body: screen),
  );

  PhotosTimelineBucketList buckets(List<String> keys) =>
      PhotosTimelineBucketList.fromJson({
        'buckets': [
          for (final key in keys) {'count': 1, 'etag': 'etag-$key', 'key': key},
        ],
      });

  PhotosTimelineBucketContents month(
    List<String> ids,
    String key, {
    String thumbV = 'synthetic-v1',
  }) => PhotosTimelineBucketContents.fromJson({
    'items': [
      for (final id in ids)
        {
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'id': id,
          'kind': 'photo',
          'taken_local': '$key-05T23:30:00',
          'thumb_v': thumbV,
        },
    ],
  });

  PhotosLibraryScreen screen({
    required AccountSession session,
    required PhotosLibraryReadBuckets readBuckets,
    required PhotosLibraryReadMonth readMonth,
    PhotosLibraryThumbnailLoaderFactory? createThumbnailLoader,
    bool Function(AccountSession)? isSessionActive,
    int Function()? refreshGeneration,
    DateTime Function()? now,
    int refreshRequest = 0,
    VoidCallback? onRefreshStarted,
    ValueChanged<bool>? onDestinationVisibilityChanged,
    bool keepsContent = false,
  }) => PhotosLibraryScreen(
    session: session,
    keepsContent: keepsContent,
    createLoader: (activeSession) => PhotosLibraryMonthLoader(
      readBuckets: readBuckets,
      readMonth: readMonth,
      isSessionCurrent: () => (isSessionActive ?? (_) => true)(activeSession),
      refreshGeneration: refreshGeneration ?? () => 1,
    ),
    isSessionActive: isSessionActive ?? (_) => true,
    // Unless a test is about them, thumbnails never arrive.
    createThumbnailLoader:
        createThumbnailLoader ??
        (active, _) => PhotosLibraryThumbnailLoader(
          accountKey: active.record.accountId,
          fetch: ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => Completer<Stream<List<int>>>().future,
        ),
    now: now,
    refreshRequest: refreshRequest,
    onRefreshStarted: onRefreshStarted,
    onDestinationVisibilityChanged: onDestinationVisibilityChanged,
  );

  const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
  const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
  const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';

  const slowDown = StubeProblem(
    type: 'urn:stube:problem:rate-limited',
    title: 'Slow down',
    status: 429,
    retryAfter: Duration(seconds: 30),
  );
  const unavailable = StubeProblem(
    type: 'urn:stube:problem:unavailable',
    title: 'Synthetic outage',
    status: 503,
  );
  const missing = StubeProblem(
    type: 'urn:stube:problem:not-found',
    title: 'Synthetic missing month',
    status: 404,
  );
  const forbidden = StubeProblem(
    type: 'urn:stube:problem:forbidden',
    title: 'No access to Photos',
    status: 403,
  );
  const unauthenticated = StubeProblem(
    type: 'urn:stube:problem:unauthenticated',
    title: 'Sign in required',
    status: 401,
  );

  /// The months the list holds, whether or not they are scrolled into view.
  List<PhotosLibraryTimelineMonth> listedMonths(WidgetTester tester) => [
    for (final grid in tester.widgetList<PhotosLibraryTimelineGrid>(
      find.byType(PhotosLibraryTimelineGrid),
    ))
      ...grid.months,
  ];

  List<String> listedKeys(WidgetTester tester) => [
    for (final month in listedMonths(tester)) month.key,
  ];

  /// The photos the list holds, in order.
  List<String> listed(WidgetTester tester) => [
    for (final month in listedMonths(tester))
      ...?month.items?.map((item) => item.id),
  ];

  String? noteOf(WidgetTester tester, String key) =>
      listedMonths(tester).singleWhere((month) => month.key == key).note;

  Finder gridScrollable() => find
      .descendant(
        of: find.byType(PhotosLibraryTimelineGrid),
        matching: verticalScrollable,
      )
      .first;

  Finder retryButton() => find.widgetWithText(TextButton, 'Retry');

  bool retryEnabled(WidgetTester tester) =>
      tester.widget<TextButton>(retryButton()).onPressed != null;

  Future<void> pull(WidgetTester tester) async {
    final scroll = find.byType(CustomScrollView);
    await tester.dragFrom(
      tester.getTopLeft(scroll) + const Offset(12, 12),
      const Offset(0, 400),
    );
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> pumpUpdates(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.pump();
    }
  }

  PhotosLibraryThumbnailLoader thumbnailLoader(
    AccountSession activeSession,
    Future<http.Response> Function(http.Request) respond, {
    bool Function()? isCurrent,
    int Function()? refreshGeneration,
    Future<void> Function(AccountSession)? onReauthenticationRequired,
    DateTime Function()? now,
  }) {
    final client = MockClient(respond);
    final library = PhotosLibraryClient(
      session: activeSession,
      httpClient: client,
      isCurrent: isCurrent ?? () => true,
      refreshGeneration: refreshGeneration ?? () => 1,
      onReauthenticationRequired: onReauthenticationRequired,
    );
    return PhotosLibraryThumbnailLoader(
      accountKey: activeSession.record.accountId,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) {
            final opened = Completer<Stream<List<int>>>();
            Zone.root.run(() {
              library
                  .getAssetThumbnail(
                    assetId: assetId,
                    thumbV: thumbV,
                    transfer: transfer,
                    canSendRequest: canSendRequest,
                  )
                  .then(opened.complete, onError: opened.completeError);
            });
            return opened.future;
          },
      now: now,
    );
  }

  testWidgets(
    'photos_library_renderer_removes_denied_sdk_thumbnails_from_accepted_month',
    (tester) async {
      final activeSession = await session(tester);
      const first = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const second = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const neighbor =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      const juneAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
      var denyAfterRefresh = false;
      const sessionActive = true;
      final monthReads = <String>[];
      final requests = <String>[];
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader imageLoader;
      PhotosLibraryThumbnailLoader createThumbs(
        AccountSession session,
        Future<void> Function(AccountSession) onReauthenticationRequired,
      ) {
        return imageLoader = thumbnailLoader(session, (request) async {
          requests.add(request.url.path);
          final id = request
              .url
              .pathSegments[request.url.pathSegments.indexOf('assets') + 1];
          if (denyAfterRefresh && id == first.split(':').last) {
            return http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:forbidden',
                'title': 'No access',
                'status': 403,
              }),
              403,
              headers: {'content-type': 'application/problem+json'},
            );
          }
          if (denyAfterRefresh && id == second.split(':').last) {
            return http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:not-found',
                'title': 'Gone',
                'status': 404,
              }),
              404,
              headers: {'content-type': 'application/problem+json'},
            );
          }
          if (denyAfterRefresh && id == neighbor.split(':').last) {
            return http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:forbidden',
                'title': 'No access',
                'status': 403,
              }),
              403,
              headers: {'content-type': 'application/problem+json'},
            );
          }
          if (denyAfterRefresh && id == juneAsset.split(':').last) {
            return http.Response(
              jsonEncode({
                'type': 'urn:stube:problem:forbidden',
                'title': 'No access',
                'status': 403,
              }),
              403,
              headers: {'content-type': 'application/problem+json'},
            );
          }
          return http.Response.bytes(
            _pngWide(
              id == first.split(':').last
                  ? 1
                  : id == second.split(':').last
                  ? 2
                  : 3,
            ),
            200,
            headers: {'content-type': 'image/png'},
          );
        }, onReauthenticationRequired: onReauthenticationRequired);
      }

      PhotosLibraryScreen screenFor(int refreshRequest) => PhotosLibraryScreen(
        session: activeSession,
        createLoader: (active) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async {
            monthReads.add(key);
            return month(
              key == '2026-07' ? [first, second, neighbor] : [juneAsset],
              key,
              thumbV: denyAfterRefresh ? 'synthetic-v2' : 'synthetic-v1',
            );
          },
          isSessionCurrent: () => sessionActive,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => sessionActive,
        createThumbnailLoader: createThumbs,
        refreshRequest: refreshRequest,
      );

      await tester.pumpWidget(app(screenFor(0)));
      await pumpUpdates(tester);
      for (var i = 0; i < 10 && requests.length < 4; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pumpAndSettle();
      expect(requests, hasLength(4));
      expect(find.text('No photos in this month'), findsNothing);
      final staleJuly = monthLoader.captureAcceptedMonth('2026-07')!;
      expect(
        imageLoader.imageFor(
          month([first], '2026-07').items.single,
          scope: staleJuly,
          ownerGeneration: 1,
        ),
        isNotNull,
        reason:
            'first thumbnail failure: ${imageLoader.failureFor(month([first], '2026-07').items.single, scope: staleJuly, ownerGeneration: 1)}; in-flight ${imageLoader.inFlight}',
      );
      expect(find.byType(RawImage), findsNWidgets(4));
      final oldFirst = imageLoader.imageFor(
        month([first], '2026-07').items.single,
        scope: staleJuly,
        ownerGeneration: 1,
      )!;
      final oldSecond = imageLoader.imageFor(
        month([second], '2026-07').items.single,
        scope: staleJuly,
        ownerGeneration: 1,
      )!;
      expect(_cached(oldFirst), isTrue);
      expect(_cached(oldSecond), isTrue);

      expect(monthReads, ['2026-07', '2026-06']);

      denyAfterRefresh = true;
      await tester.pumpWidget(app(screenFor(1)));
      await pumpUpdates(tester);
      for (var i = 0; i < 10 && requests.length < 8; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 200)),
      );
      await tester.pumpAndSettle();

      expect(requests, hasLength(8));
      expect(monthReads, ['2026-07', '2026-06', '2026-07', '2026-06']);
      expect(find.byType(RawImage), findsNothing);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(find.text('No accessible photos in this month'), findsNWidgets(2));
      expect(monthLoader.loadedMonths['2026-06'], isEmpty);
      expect(
        monthLoader.removeAcceptedItem(
          staleJuly,
          month([first], '2026-07').items.single,
        ),
        isFalse,
      );
      expect(_cached(oldFirst), isFalse);
      expect(_cached(oldSecond), isFalse);
      expect(find.text('Sign out'), findsNothing);
      expect(sessionActive, isTrue);
    },
  );

  testWidgets(
    'photos_library_denial_in_one_retained_month_does_not_hide_same_asset_in_another',
    (tester) async {
      final activeSession = await session(tester);
      final heldSecond = Zone.root.run(Completer<http.Response>.new);
      var requests = 0;
      late PhotosLibraryMonthLoader monthLoader;
      final screen = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async => month([julyId], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnailLoader(active, (_) {
              requests++;
              if (requests > 1) return heldSecond.future;
              return Future.value(
                http.Response(
                  jsonEncode({
                    'type': 'urn:stube:problem:forbidden',
                    'title': 'No access',
                    'status': 403,
                  }),
                  403,
                  headers: {'content-type': 'application/problem+json'},
                ),
              );
            }, onReauthenticationRequired: onReauthenticationRequired),
      );

      try {
        await tester.pumpWidget(app(screen));
        await pumpUpdates(tester);
        for (var i = 0; i < 30 && requests < 2; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        expect(requests, 2, reason: 'the other month asks for itself');
        expect(monthLoader.loadedMonths['2026-07'], isEmpty);
        expect(monthLoader.loadedMonths['2026-06']!.map((item) => item.id), [
          julyId,
        ]);
        expect(listed(tester), [julyId]);
        expect(find.byType(StubeMediaTile), findsOneWidget);
        expect(find.byType(RawImage), findsNothing);
      } finally {
        if (!heldSecond.isCompleted) {
          heldSecond.complete(
            http.Response.bytes(
              _pngWide(2),
              200,
              headers: {'content-type': 'image/png'},
            ),
          );
        }
      }
    },
  );

  testWidgets(
    'photos_library_an_asset_listed_in_two_months_is_requested_once',
    (tester) async {
      final activeSession = await session(tester);
      var requests = 0;
      // A photo whose date changed between the two month reads.
      final screen = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async =>
              month([julyId], key, thumbV: 'revision-$key'),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnailLoader(active, (_) async {
              requests++;
              return http.Response.bytes(
                _pngWide(1),
                200,
                headers: {'content-type': 'image/png'},
              );
            }, onReauthenticationRequired: onReauthenticationRequired),
      );

      await tester.pumpWidget(app(screen));
      for (var i = 0; i < 20; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }

      expect(requests, 1);
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      expect(find.byType(RawImage), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_retry_after_targets_only_the_failed_accepted_body_item',
    (tester) async {
      final activeSession = await session(tester);
      const target = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const neighbor =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      var now = DateTime.utc(2026, 1, 1);
      var targetRequests = 0;
      var neighborRequests = 0;
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader imageLoader;
      final screen = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07']),
          readMonth: (key) async => month([target, neighbor], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            imageLoader = thumbnailLoader(
              active,
              (request) {
                final id =
                    request.url.pathSegments[request.url.pathSegments.indexOf(
                          'assets',
                        ) +
                        1];
                if (id == target.split(':').last) {
                  targetRequests++;
                  if (targetRequests == 1) {
                    return Future.value(
                      http.Response(
                        jsonEncode({
                          'type': 'urn:stube:problem:derivative-unavailable',
                          'title': 'Preview is not ready',
                          'status': 404,
                        }),
                        404,
                        headers: {
                          'content-type': 'application/problem+json',
                          'retry-after': '30',
                        },
                      ),
                    );
                  }
                } else {
                  neighborRequests++;
                }
                return Future.value(
                  http.Response.bytes(
                    _pngWide(id == target.split(':').last ? 2 : 3),
                    200,
                    headers: {'content-type': 'image/png'},
                  ),
                );
              },
              now: () => now,
              onReauthenticationRequired: onReauthenticationRequired,
            ),
        now: () => now,
      );

      await tester.pumpWidget(app(screen));
      await pumpUpdates(tester);
      for (var i = 0; i < 30 && targetRequests == 0; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await pumpUpdates(tester);
      expect(targetRequests, 1);
      expect(neighborRequests, 1);
      expect(monthLoader.loadedMonths['2026-07']!.map((item) => item.id), [
        target,
        neighbor,
      ]);
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      final retry = find.bySemanticsLabel(RegExp('Retry thumbnail'));
      expect(retry, findsOneWidget);
      expect(
        tester
            .getSemantics(retry)
            .getSemanticsData()
            .hasAction(SemanticsAction.tap),
        isFalse,
      );

      now = now.add(const Duration(seconds: 30));
      await tester.pump(const Duration(seconds: 30));
      await tester.pump();
      expect(
        tester
            .getSemantics(retry)
            .getSemanticsData()
            .hasAction(SemanticsAction.tap),
        isTrue,
      );
      await tester.tap(find.text('Retry'));
      for (var i = 0; i < 30 && targetRequests < 2; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await pumpUpdates(tester);
      expect(targetRequests, 2);
      expect(neighborRequests, 1);
      expect(find.byType(RawImage), findsNWidgets(2));
      final accepted = monthLoader.captureAcceptedMonth('2026-07')!;
      expect(
        imageLoader.imageFor(
          month([target], '2026-07').items.single,
          scope: accepted,
          ownerGeneration: 1,
        ),
        isNotNull,
      );
    },
  );

  testWidgets(
    'photos_library_renderer_ignores_held_thumbnail_after_session_replace',
    (tester) async {
      final firstSession = await session(tester);
      final secondSession = await session(tester);
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final heldResponse = Completer<http.Response>();
      final oldRequestStarted = Zone.root.run(Completer<void>.new);
      var activeSession = firstSession;

      PhotosLibraryScreen view(AccountSession active) => PhotosLibraryScreen(
        session: active,
        createLoader: (session) => PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07']),
          readMonth: (key) async => month([asset], key),
          isSessionCurrent: () => identical(activeSession, session),
          refreshGeneration: () => 1,
        ),
        isSessionActive: (session) => identical(activeSession, session),
        createThumbnailLoader: (session, onReauthenticationRequired) =>
            thumbnailLoader(session, (_) {
              if (identical(session, firstSession)) {
                if (!oldRequestStarted.isCompleted) {
                  oldRequestStarted.complete();
                }
                return heldResponse.future;
              }
              return Future.value(
                http.Response.bytes(
                  _pngWide(2),
                  200,
                  headers: {'content-type': 'image/png'},
                ),
              );
            }, onReauthenticationRequired: onReauthenticationRequired),
      );

      await tester.pumpWidget(app(view(firstSession)));
      await pumpUpdates(tester);
      await tester.runAsync(
        () => oldRequestStarted.future.timeout(const Duration(seconds: 2)),
      );

      activeSession = secondSession;
      await tester.pumpWidget(app(view(secondSession)));
      await pumpUpdates(tester);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pumpAndSettle();
      expect(find.byType(RawImage), findsOneWidget);
      expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 2);

      heldResponse.complete(
        http.Response.bytes(
          _pngWide(1),
          200,
          headers: {'content-type': 'image/png'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 50)),
      );
      await pumpUpdates(tester);
      expect(find.byType(RawImage), findsOneWidget);
      expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 2);
      expect(identical(activeSession, secondSession), isTrue);
    },
  );

  testWidgets(
    'photos_library_removed_thumbnail_updates_a_retained_month_out_of_view',
    (tester) async {
      final activeSession = await session(tester);
      final june = [
        for (var i = 0; i < 60; i++)
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${(i + 100).toRadixString(16).padLeft(12, '0')}',
      ];
      final heldDenial = Completer<http.Response>();
      final requestStarted = Zone.root.run(Completer<void>.new);
      final monthReads = <String>[];
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader thumbnails;
      var reauthentications = 0;

      final view = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (active) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async {
            monthReads.add(key);
            return month(key == '2026-07' ? [julyId, mayId] : june, key);
          },
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (session, onReauthenticationRequired) =>
            thumbnails = thumbnailLoader(
              session,
              (request) {
                final segments = request.url.pathSegments;
                final id = segments[segments.indexOf('assets') + 1];
                if (id == julyId.split(':').last) {
                  if (!requestStarted.isCompleted) requestStarted.complete();
                  return heldDenial.future;
                }
                return Future.value(
                  http.Response.bytes(
                    _pngWide(3),
                    200,
                    headers: {'content-type': 'image/png'},
                  ),
                );
              },
              onReauthenticationRequired: (session) async {
                reauthentications++;
                await onReauthenticationRequired(session);
              },
            ),
      );

      await tester.pumpWidget(app(view));
      await pumpUpdates(tester);
      for (var i = 0; i < 30 && !requestStarted.isCompleted; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.runAsync(
        () => requestStarted.future.timeout(const Duration(seconds: 2)),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);
      final acceptedJuly = monthLoader.captureAcceptedMonth('2026-07')!;
      final sibling = month([mayId], '2026-07').items.single;
      final siblingImage = thumbnails.imageFor(
        sibling,
        scope: acceptedJuly,
        ownerGeneration: 1,
      );
      expect(siblingImage, isNotNull);
      expect(_cached(siblingImage!), isTrue);
      final position = tester.state<ScrollableState>(gridScrollable()).position;
      position.jumpTo(position.maxScrollExtent);
      await pumpUpdates(tester);
      expect(find.byKey(ValueKey('photos-library-item-$mayId')), findsNothing);

      heldDenial.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:forbidden',
            'title': 'No access',
            'status': 403,
          }),
          403,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);

      expect(monthLoader.loadedMonths['2026-07']!.map((i) => i.id), [mayId]);
      expect(monthLoader.loadedMonths['2026-06']!.map((i) => i.id), june);
      expect(listed(tester), [mayId, ...june]);
      expect(
        identical(
          thumbnails.imageFor(sibling, scope: acceptedJuly, ownerGeneration: 1),
          siblingImage,
        ),
        isTrue,
      );
      expect(_cached(siblingImage), isTrue);
      expect(reauthentications, 0);
      expect(monthReads, ['2026-07', '2026-06']);
    },
  );

  for (final (name, type, status) in [
    ('forbidden', 'urn:stube:problem:forbidden', 403),
    ('not_found', 'urn:stube:problem:not-found', 404),
  ]) {
    testWidgets(
      'photos_library_thumbnail_${name}_removes_only_asset_and_evicts_decoded_image',
      (tester) async {
        final activeSession = await session(tester);
        const ids = [julyId, juneId, mayId];
        var deny = false;
        var deniedRequests = 0;
        var reauthentications = 0;
        late PhotosLibraryMonthLoader monthLoader;
        late PhotosLibraryThumbnailLoader thumbnails;
        PhotosLibraryScreen view(int refreshRequest) => PhotosLibraryScreen(
          session: activeSession,
          refreshRequest: refreshRequest,
          createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
            readBuckets: () async => buckets(['2026-07']),
            readMonth: (key) async =>
                month(ids, key, thumbV: deny ? 'v2' : 'v1'),
            isSessionCurrent: () => true,
            refreshGeneration: () => 1,
          ),
          isSessionActive: (_) => true,
          createThumbnailLoader: (active, onReauthenticationRequired) =>
              thumbnails = thumbnailLoader(
                active,
                (request) async {
                  final segments = request.url.pathSegments;
                  final id = segments[segments.indexOf('assets') + 1];
                  final index = ids.indexWhere((asset) => asset.endsWith(id));
                  if (index == 1) deniedRequests++;
                  if (deny && index == 1) {
                    return http.Response(
                      jsonEncode({
                        'type': type,
                        'title': 'Denied',
                        'status': status,
                      }),
                      status,
                      headers: {'content-type': 'application/problem+json'},
                    );
                  }
                  return http.Response.bytes(
                    _pngWide(index + 1),
                    200,
                    headers: {'content-type': 'image/png'},
                  );
                },
                onReauthenticationRequired: (session) async {
                  reauthentications++;
                  await onReauthenticationRequired(session);
                },
              ),
        );
        Future<void> settle() async {
          for (var i = 0; i < 20; i++) {
            await tester.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await tester.pump();
          }
        }

        await tester.pumpWidget(app(view(0)));
        await settle();
        expect(find.byType(RawImage), findsNWidgets(3));
        final decoded = thumbnails.imageFor(
          month([juneId], '2026-07', thumbV: 'v1').items.single,
          scope: monthLoader.captureAcceptedMonth('2026-07'),
          ownerGeneration: 1,
        )!;
        expect(_cached(decoded), isTrue);

        deny = true;
        await tester.pumpWidget(app(view(1)));
        await settle();
        await tester.pumpAndSettle();

        expect(listed(tester), [julyId, mayId]);
        expect(_cached(decoded), isFalse);
        expect(
          tester
              .widgetList<RawImage>(find.byType(RawImage))
              .map((image) => image.image!.width),
          [1, 3],
        );
        expect(deniedRequests, 2, reason: 'a denial is not retried');
        expect(reauthentications, 0);
        expect(find.text('Sign out'), findsNothing);
      },
    );
  }

  testWidgets(
    'photos_library_screen_denial_preserves_decoded_visible_neighbor_after_rebuild',
    (tester) async {
      final activeSession = await session(tester);
      const denied = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';
      const neighbor =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000002';
      final deniedResponse = Zone.root.run(Completer<http.Response>.new);
      final deniedStarted = Zone.root.run(Completer<void>.new);
      var deniedRequests = 0;
      var neighborRequests = 0;
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader thumbnails;
      final view = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07']),
          readMonth: (key) async => month([denied, neighbor], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnails = thumbnailLoader(active, (request) {
              final segments = request.url.pathSegments;
              final id = segments[segments.indexOf('assets') + 1];
              if (id == denied.split(':').last) {
                deniedRequests++;
                deniedStarted.complete();
                return deniedResponse.future;
              }
              neighborRequests++;
              return Future.value(
                http.Response.bytes(
                  _pngWide(7),
                  200,
                  headers: {'content-type': 'image/png'},
                ),
              );
            }, onReauthenticationRequired: onReauthenticationRequired),
      );
      await tester.pumpWidget(app(view));
      await pumpUpdates(tester);
      await tester.runAsync(
        () => deniedStarted.future.timeout(const Duration(seconds: 2)),
      );
      for (var i = 0; i < 30 && find.byType(RawImage).evaluate().isEmpty; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      expect(find.byType(RawImage), findsOneWidget);
      final acceptedJuly = monthLoader.captureAcceptedMonth('2026-07')!;
      final neighborItem = month([neighbor], '2026-07').items.single;
      final neighborProvider = thumbnails.imageFor(
        neighborItem,
        scope: acceptedJuly,
        ownerGeneration: 1,
      )!;
      expect(_cached(neighborProvider), isTrue);
      expect(neighborRequests, 1);

      deniedResponse.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:forbidden',
            'title': 'No access',
            'status': 403,
          }),
          403,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);

      expect(monthLoader.loadedMonths['2026-07']!.map((item) => item.id), [
        neighbor,
      ]);
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(
        identical(
          thumbnails.imageFor(
            neighborItem,
            scope: acceptedJuly,
            ownerGeneration: 1,
          ),
          neighborProvider,
        ),
        isTrue,
      );
      expect(_cached(neighborProvider), isTrue);
      await tester.pumpAndSettle();
      final neighborTile = find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == neighbor,
      );
      expect(neighborTile, findsOneWidget);
      final neighborRawImage = find.descendant(
        of: neighborTile,
        matching: find.byType(RawImage),
      );
      expect(neighborRawImage, findsOneWidget);
      expect(tester.widget<RawImage>(neighborRawImage).image, isNotNull);
      expect(neighborRequests, 1);
      expect(deniedRequests, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_current_thumbnail_401_clears_library_without_sign_out',
    (tester) async {
      var tokenRefreshes = 0;
      final tokenClient = MockClient((_) async {
        tokenRefreshes++;
        return http.Response(
          jsonEncode({
            'access_token': 'refreshed-access-token',
            'refresh_token': 'refreshed-refresh-token',
            'expires_in': 3600,
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      });
      final activeSession = await session(tester, tokenClient: tokenClient);
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final active = true;
      var sdkReauthentications = 0;
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader thumbnails;
      final view = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (session) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07']),
          readMonth: (key) async => month([asset], key),
          isSessionCurrent: () => active,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => active,
        createThumbnailLoader: (session, onReauthenticationRequired) =>
            thumbnails = thumbnailLoader(
              session,
              (_) async => http.Response(
                jsonEncode({
                  'type': 'urn:stube:problem:unauthenticated',
                  'title': 'Sign in required',
                  'status': 401,
                }),
                401,
                headers: {'content-type': 'application/problem+json'},
              ),
              onReauthenticationRequired: (session) async {
                sdkReauthentications++;
                await onReauthenticationRequired(session);
              },
            ),
      );

      await tester.pumpWidget(app(view));
      await pumpUpdates(tester);
      for (var i = 0; i < 30 && thumbnails.inFlight == 0; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      // The token refresh takes real time, more of it on a busy machine.
      final signInAgain = find.text('Sign in again to view your library.');
      for (var i = 0; i < 500 && signInAgain.evaluate().isEmpty; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }
      await pumpUpdates(tester);

      expect(sdkReauthentications, 1);
      expect(tokenRefreshes, 1);
      expect(signInAgain, findsOneWidget);
      expect(find.text('Sign out'), findsNothing);
      expect(active, isTrue);
      expect(monthLoader.loadedMonths, isEmpty);
    },
  );

  testWidgets(
    'photos_library_stale_thumbnail_401_after_same_version_refresh_is_ignored',
    (tester) async {
      var tokenRefreshes = 0;
      final tokenClient = MockClient((_) async {
        tokenRefreshes++;
        return http.Response(
          jsonEncode({
            'access_token': 'refreshed-access-token',
            'refresh_token': 'refreshed-refresh-token',
            'expires_in': 3600,
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      });
      final activeSession = await session(tester, tokenClient: tokenClient);
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const neighbor =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      final old401 = Zone.root.run(Completer<http.Response>.new);
      final old403 = Zone.root.run(Completer<http.Response>.new);
      final started401 = Zone.root.run(Completer<void>.new);
      final started403 = Zone.root.run(Completer<void>.new);
      var currentGeneration = 1;
      var requests = 0;
      var reauthentications = 0;
      final monthLoader = PhotosLibraryMonthLoader(
        readBuckets: () async => buckets(['2026-07']),
        readMonth: (key) async =>
            month([asset, neighbor], key, thumbV: 'same-v'),
        isSessionCurrent: () => true,
        refreshGeneration: () => 1,
      );
      await monthLoader.loadLatest();
      final item = month([asset], '2026-07', thumbV: 'same-v').items.single;
      final sibling = month(
        [neighbor],
        '2026-07',
        thumbV: 'same-v',
      ).items.single;
      final thumbnails = thumbnailLoader(activeSession, (_) {
        requests++;
        if (requests == 1) {
          started401.complete();
          return old401.future;
        }
        if (requests == 2) {
          started403.complete();
          return old403.future;
        }
        return Future.value(
          http.Response.bytes(
            _pngWide(requests),
            200,
            headers: {'content-type': 'image/png'},
          ),
        );
      }, onReauthenticationRequired: (_) async => reauthentications++);
      thumbnails.bindScopeGuard(
        (accepted, candidate, generation) =>
            generation == currentGeneration &&
            monthLoader.containsAcceptedItem(accepted, candidate),
      );
      thumbnails.demand(
        item,
        scope: monthLoader.captureAcceptedMonth('2026-07')!,
        ownerGeneration: currentGeneration,
      );
      thumbnails.demand(
        sibling,
        scope: monthLoader.captureAcceptedMonth('2026-07')!,
        ownerGeneration: currentGeneration,
      );
      await tester.runAsync(
        () => Future.wait([
          started401.future.timeout(const Duration(seconds: 2)),
          started403.future.timeout(const Duration(seconds: 2)),
        ]),
      );

      currentGeneration++;
      await monthLoader.loadLatest();
      final refreshedMonth = monthLoader.captureAcceptedMonth('2026-07')!;
      thumbnails.retainAcceptedMonths(
        monthLoader.acceptedMonths,
        ownerGeneration: currentGeneration,
      );
      expect(
        thumbnails.imageFor(
          item,
          scope: refreshedMonth,
          ownerGeneration: currentGeneration,
        ),
        isNull,
      );
      thumbnails.demand(
        item,
        scope: refreshedMonth,
        ownerGeneration: currentGeneration,
      );
      thumbnails.demand(
        sibling,
        scope: refreshedMonth,
        ownerGeneration: currentGeneration,
      );
      for (
        var i = 0;
        i < 20 &&
            (thumbnails.imageFor(
                      item,
                      scope: refreshedMonth,
                      ownerGeneration: currentGeneration,
                    ) ==
                    null ||
                thumbnails.imageFor(
                      sibling,
                      scope: refreshedMonth,
                      ownerGeneration: currentGeneration,
                    ) ==
                    null);
        i++
      ) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 20)),
        );
      }
      expect(requests, 4);
      final currentImage = thumbnails.imageFor(
        item,
        scope: refreshedMonth,
        ownerGeneration: currentGeneration,
      );
      final currentSibling = thumbnails.imageFor(
        sibling,
        scope: refreshedMonth,
        ownerGeneration: currentGeneration,
      );
      expect(currentImage, isNotNull);
      expect(currentSibling, isNotNull);

      old401.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:unauthenticated',
            'title': 'Sign in required',
            'status': 401,
          }),
          401,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      old403.complete(
        http.Response(
          jsonEncode({
            'type': 'urn:stube:problem:forbidden',
            'title': 'No access',
            'status': 403,
          }),
          403,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );

      expect(reauthentications, 0);
      expect(
        tokenRefreshes,
        0,
        reason: 'a stale 401 cannot refresh credentials',
      );
      expect(
        identical(
          thumbnails.imageFor(
            item,
            scope: refreshedMonth,
            ownerGeneration: currentGeneration,
          ),
          currentImage,
        ),
        isTrue,
      );
      expect(
        identical(
          thumbnails.imageFor(
            sibling,
            scope: refreshedMonth,
            ownerGeneration: currentGeneration,
          ),
          currentSibling,
        ),
        isTrue,
      );
      expect(monthLoader.loadedMonths['2026-07']!.map((i) => i.id), [
        asset,
        neighbor,
      ]);
      expect(
        thumbnails.failureFor(
          item,
          scope: refreshedMonth,
          ownerGeneration: currentGeneration,
        ),
        isNull,
      );
      expect(
        thumbnails.failureFor(
          sibling,
          scope: refreshedMonth,
          ownerGeneration: currentGeneration,
        ),
        isNull,
      );
      thumbnails.dispose();
      monthLoader.dispose();
    },
  );

  testWidgets(
    'photos_library_pruning_a_month_cancels_and_discards_held_thumbnail_bytes',
    (tester) async {
      final activeSession = await session(tester);
      const julyAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const mayAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      const aprilAsset =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
      final heldResponse = Completer<http.Response>();
      final requestStarted = Zone.root.run(Completer<void>.new);
      var julyRequests = 0;
      var reauthentications = 0;
      late PhotosLibraryMonthLoader monthLoader;
      late PhotosLibraryThumbnailLoader thumbnails;
      final assetsByMonth = <String, String>{
        '2026-07': julyAsset,
        '2026-06': juneAsset,
        '2026-05': mayAsset,
        '2026-04': aprilAsset,
      };
      final view = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (session) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(assetsByMonth.keys.toList()),
          readMonth: (key) async => month([
            assetsByMonth[key]!,
            // Enough photos that one month fills the screen.
            for (var i = 0; i < 39; i++)
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${key.substring(5)}${i.toString().padLeft(10, '0')}',
          ], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (session, onReauthenticationRequired) =>
            thumbnails = thumbnailLoader(
              session,
              (request) {
                final segments = request.url.pathSegments;
                final id = segments[segments.indexOf('assets') + 1];
                if (id == julyAsset.split(':').last) {
                  julyRequests++;
                  if (!requestStarted.isCompleted) requestStarted.complete();
                  return heldResponse.future;
                }
                return Future.value(
                  http.Response.bytes(
                    _pngWide(2),
                    200,
                    headers: {'content-type': 'image/png'},
                  ),
                );
              },
              onReauthenticationRequired: (session) async {
                reauthentications++;
                await onReauthenticationRequired(session);
              },
            ),
      );

      await tester.pumpWidget(app(view));
      await pumpUpdates(tester);
      for (var i = 0; i < 30 && !requestStarted.isCompleted; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.runAsync(
        () => requestStarted.future.timeout(const Duration(seconds: 2)),
      );
      final retainedJuly = monthLoader.captureAcceptedMonth('2026-07')!;
      for (var i = 0; i < 8; i++) {
        final position = tester
            .state<ScrollableState>(gridScrollable())
            .position;
        position.jumpTo(position.maxScrollExtent);
        await pumpUpdates(tester);
      }
      expect(listed(tester), contains(aprilAsset));
      expect(monthLoader.loadedMonths.containsKey('2026-07'), isFalse);
      expect(
        thumbnails.imageFor(
          month([julyAsset], '2026-07').items.single,
          scope: retainedJuly,
          ownerGeneration: 1,
        ),
        isNull,
      );

      heldResponse.complete(
        http.Response.bytes(
          _pngWide(1),
          200,
          headers: {'content-type': 'image/png'},
        ),
      );
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);

      expect(julyRequests, 1);
      expect(reauthentications, 0);
      expect(monthLoader.loadedMonths.containsKey('2026-07'), isFalse);
      expect(
        thumbnails.imageFor(
          month([julyAsset], '2026-07').items.single,
          scope: retainedJuly,
          ownerGeneration: 1,
        ),
        isNull,
      );
      expect(listed(tester), contains(aprilAsset));
      expect(listed(tester), isNot(contains(julyAsset)));
      expect(find.text('Sign in again to view your library.'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_loads_newest_server_ordered_granted_items',
    (tester) async {
      final activeSession = await session(tester);
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(['2026-07']),
            readMonth: (key) async => month([mayId, julyId], key),
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(listedKeys(tester), ['2026-07']);
      expect(listed(tester), [mayId, julyId]);
      expect(
        tester
            .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
            .map((tile) => tile.item.id),
        [mayId, julyId],
      );
    },
  );

  testWidgets(
    'photos_library_screen_empty_month_with_neighbors_is_not_library_empty',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async =>
                month(key == '2026-07' ? const [] : [juneId], key),
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('July 2026'), findsOneWidget);
      expect(find.text('0 items'), findsOneWidget);
      expect(listed(tester), [juneId]);
      expect(indexReads, 1, reason: 'an empty month does not reread the index');
    },
  );

  testWidgets('photos_library_screen_empty_requires_an_empty_index', (
    tester,
  ) async {
    final activeSession = await session(tester);
    // No months, or months that all hold nothing.
    for (final keys in [
      const <String>[],
      ['2026-07', '2026-06'],
    ]) {
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(keys),
            readMonth: (key) async => month(const [], key),
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('No photos yet'), findsOneWidget, reason: '$keys');
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets(
    'photos_library_unauthenticated_clears_active_library_without_signing_out',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      const assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      PhotosLibraryScreen screenFor(int refreshRequest) => screen(
        session: activeSession,
        refreshRequest: refreshRequest,
        readBuckets: () async {
          indexReads++;
          if (indexReads == 1) return buckets(['2026-07']);
          if (indexReads == 2) {
            throw const StubeProblem(
              type: 'urn:stube:problem:forbidden',
              title: 'No access',
              status: 403,
            );
          }
          throw const StubeProblem(
            type: 'urn:stube:problem:unauthenticated',
            title: 'Sign in required',
            status: 401,
          );
        },
        readMonth: (key) async => month([assetId], key),
      );
      await tester.pumpWidget(app(screenFor(0)));
      await pumpUpdates(tester);
      expect(listed(tester), [assetId]);

      await tester.pumpWidget(app(screenFor(1)));
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(listed(tester), isEmpty);
      expect(find.text('Retry'), findsNothing);

      await tester.pumpWidget(app(screenFor(2)));
      await pumpUpdates(tester);

      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(listed(tester), isEmpty);
      expect(find.text('Sign out'), findsNothing);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets('photos_library_retries_only_failed_request', (tester) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    final reads = <String>[];
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            reads.add(key);
            if (reads.length == 1) throw unavailable;
            return month([key == '2026-07' ? julyId : juneId], key);
          },
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(noteOf(tester, '2026-07'), 'Photos is unavailable');
    expect(listed(tester), [juneId]);
    await tester.tap(retryButton());
    await pumpUpdates(tester);

    expect(indexReads, 1);
    expect(reads, ['2026-07', '2026-06', '2026-07']);
    expect(listed(tester), [julyId, juneId]);
    expect(retryButton(), findsNothing);
  });

  testWidgets('photos_library_screen_revalidates_month_not_found_once', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var julyReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            if (key == '2026-06') return month([juneId], key);
            julyReads++;
            throw missing;
          },
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(julyReads, 2);
    expect(noteOf(tester, '2026-07'), 'Month no longer available');
    expect(retryEnabled(tester), isTrue);
    expect(listed(tester), [juneId]);
  });

  testWidgets('photos_library_screen_discards_results_after_session_loss', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final response = Completer<PhotosTimelineBucketList>();
    var active = true;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          isSessionActive: (_) => active,
          readBuckets: () => response.future,
          readMonth: (key) async => month(const [], key),
        ),
      ),
    );
    await tester.pump();
    active = false;
    response.complete(buckets(['2026-07']));
    await pumpUpdates(tester);

    expect(listedMonths(tester), isEmpty);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
  });

  testWidgets('photos_library_screen_reloads_after_generation_change', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final staleIndex = Completer<PhotosTimelineBucketList>();
    var generation = 1;
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          refreshGeneration: () => generation,
          readBuckets: () {
            indexReads++;
            return indexReads == 1
                ? staleIndex.future
                : Future.value(buckets(['2026-07']));
          },
          readMonth: (key) async => month([
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
          ], key),
        ),
      ),
    );
    await tester.pump();
    generation++;
    staleIndex.complete(buckets(['2026-06']));
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(listedKeys(tester), ['2026-07']);
  });

  testWidgets(
    'photos_library_screen_busy_refresh_waits_and_discards_the_old_index',
    (tester) async {
      final activeSession = await session(tester);
      final oldIndex = Completer<PhotosTimelineBucketList>();
      var indexReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () {
              indexReads++;
              return indexReads == 1
                  ? oldIndex.future
                  : Future.value(buckets(['2026-07']));
            },
            readMonth: (key) async => month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key),
          ),
        ),
      );
      await tester.pump();
      var refreshDone = false;
      final refresh = tester
          .state<RefreshIndicatorState>(find.byType(RefreshIndicator))
          .show()
          .then((_) => refreshDone = true);
      await tester.pump();
      expect(refreshDone, isFalse);

      oldIndex.complete(buckets(['2026-06']));
      await pumpUpdates(tester);
      await tester.pump(const Duration(seconds: 1));
      await refresh;

      expect(indexReads, 2);
      expect(listedKeys(tester), ['2026-07']);
    },
  );

  testWidgets('photos_library_screen_inactive_session_settles_queued_refresh', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final heldIndex = Completer<PhotosTimelineBucketList>();
    var indexReads = 0;
    var active = true;
    Widget view() => app(
      screen(
        session: activeSession,
        isSessionActive: (_) => active,
        readBuckets: () {
          indexReads++;
          return indexReads == 1
              ? heldIndex.future
              : Future.value(buckets(['2026-07']));
        },
        readMonth: (key) async => month(const [], key),
      ),
    );
    await tester.pumpWidget(view());
    await tester.pump();
    var refreshDone = false;
    final refresh = tester
        .state<RefreshIndicatorState>(find.byType(RefreshIndicator))
        .show()
        .then((_) => refreshDone = true);
    await tester.pump();
    expect(refreshDone, isFalse);

    active = false;
    await tester.pumpWidget(view());
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    expect(refreshDone, isTrue);
    expect(indexReads, 1);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);

    heldIndex.complete(buckets(['2026-06']));
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    await refresh;
  });

  testWidgets(
    'photos_library_screen_same_session_loss_clears_and_regain_revalidates',
    (tester) async {
      final activeSession = await session(tester);
      var currentSession = activeSession;
      final restoredIndex = Completer<PhotosTimelineBucketList>();
      final supersededIndex = Completer<PhotosTimelineBucketList>();
      final acceptedAfterSupersession = Completer<PhotosTimelineBucketList>();
      final replacementIndex = Completer<PhotosTimelineBucketList>();
      var active = true;
      var indexReads = 0;
      PhotosLibraryScreen view() => screen(
        session: currentSession,
        isSessionActive: (_) => active,
        readBuckets: () {
          indexReads++;
          return switch (indexReads) {
            1 => Future.value(buckets(['2026-07', '2026-06'])),
            2 => restoredIndex.future,
            3 => supersededIndex.future,
            4 => acceptedAfterSupersession.future,
            _ => replacementIndex.future,
          };
        },
        readMonth: (key) async =>
            month([key == '2026-07' ? julyId : juneId], key),
      );
      await tester.pumpWidget(app(view()));
      await pumpUpdates(tester);
      expect(listed(tester), [julyId, juneId]);

      active = false;
      await tester.pumpWidget(app(view()));
      expect(listed(tester), isEmpty);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);

      active = true;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(indexReads, 2);
      expect(listed(tester), isEmpty);
      expect(find.text('Loading your library'), findsOneWidget);
      restoredIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);

      expect(listed(tester), [julyId, juneId]);

      final firstRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await tester.pump();
      final supersedingRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await pumpUpdates(tester);
      expect(listed(tester), isEmpty);
      expect(listedKeys(tester), ['2026-07', '2026-06']);
      supersededIndex.complete(buckets(['2026-07', '2026-06']));
      acceptedAfterSupersession.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      await firstRefresh;
      await supersedingRefresh;
      expect(listed(tester), [julyId, juneId]);

      final replacementSession = await session(tester);
      currentSession = replacementSession;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(listedMonths(tester), isEmpty);
      expect(find.text('Loading your library'), findsOneWidget);
      replacementIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      expect(listed(tester), [julyId, juneId]);
    },
  );

  testWidgets('photos_library_screen_regain_revalidates_after_retry_after', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    var active = true;
    Widget view() => app(
      screen(
        session: activeSession,
        now: () => now,
        isSessionActive: (_) => active,
        readBuckets: () async {
          indexReads++;
          if (indexReads == 1) {
            throw const StubeProblem(
              type: 'urn:stube:problem:rate-limited',
              title: 'Slow down',
              status: 429,
              retryAfter: Duration(seconds: 30),
            );
          }
          return buckets(['2026-07']);
        },
        readMonth: (key) async => month([
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
        ], key),
      ),
    );
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    expect(indexReads, 1);

    active = false;
    await tester.pumpWidget(view());
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    active = true;
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(find.text('Loading your library'), findsOneWidget);

    now = now.add(const Duration(seconds: 31));
    await tester.pump(const Duration(seconds: 31));
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(listedKeys(tester), ['2026-07']);
  });

  testWidgets(
    'photos_library_screen_resume_clears_inactive_library_before_cooldown',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var active = true;
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          isSessionActive: (_) => active,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            if (key == '2026-07') return month([julyId], key);
            juneReads++;
            if (juneReads == 1) throw slowDown;
            return month([juneId], key);
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(listed(tester), [julyId]);
      expect(juneReads, 1);

      active = false;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(listedMonths(tester), isEmpty);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect((indexReads, juneReads), (1, 1));

      active = true;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(find.text('Loading your library'), findsOneWidget);
      expect(find.text('No photos yet'), findsNothing);
      expect(listedMonths(tester), isEmpty);
      expect(indexReads, 1, reason: 'the server asked to wait');

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (2, 2));
      expect(listed(tester), [julyId, juneId]);
    },
  );

  testWidgets(
    'photos_library_screen_old_and_duplicate_month_retry_callbacks_are_scoped',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      final juneRetry = Completer<PhotosTimelineBucketContents>();
      PhotosLibraryScreen view(int refreshRequest) => screen(
        session: activeSession,
        refreshRequest: refreshRequest,
        readBuckets: () async {
          indexReads++;
          if (indexReads > 1) throw forbidden;
          return buckets(['2026-07', '2026-06']);
        },
        readMonth: (key) {
          if (key == '2026-07') return Future.value(month([julyId], key));
          juneReads++;
          if (juneReads == 1) throw unavailable;
          return juneRetry.future;
        },
      );
      await tester.pumpWidget(app(view(0)));
      await pumpUpdates(tester);
      final retry = listedMonths(tester).last.onRetry!;
      retry();
      retry();
      await tester.pump();
      expect(juneReads, 2, reason: 'one read for both');

      await tester.pumpWidget(app(view(1)));
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      retry();
      juneRetry.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect(juneReads, 2, reason: 'a callback from before the denial');
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(listedMonths(tester), isEmpty);
    },
  );

  testWidgets(
    'photos_library_screen_empty_revalidation_prunes_rows_and_keeps_neighbors_reachable',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      Widget view(int refreshRequest) => app(
        screen(
          session: activeSession,
          refreshRequest: refreshRequest,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            if (key == '2026-06') return month([juneId], key);
            julyReads++;
            return month(julyReads == 1 ? [julyId] : const [], key);
          },
        ),
      );

      await tester.pumpWidget(view(0));
      await pumpUpdates(tester);
      expect(listed(tester), [julyId, juneId]);
      await tester.pumpWidget(view(1));
      await pumpUpdates(tester);

      expect(indexReads, 2);
      expect(listed(tester), [juneId]);
      expect(find.byKey(ValueKey('photos-library-item-$julyId')), findsNothing);
      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('0 items'), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_duplicate_retry_uses_the_rendered_status_intent',
    (tester) async {
      final activeSession = await session(tester);
      final held = Completer<PhotosTimelineBucketList>();
      var indexReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () {
              indexReads++;
              if (indexReads == 1) return Future.error(unavailable);
              return held.future;
            },
            readMonth: (key) async => month([julyId], key),
          ),
        ),
      );
      await pumpUpdates(tester);
      final retry = tester
          .widget<PhotosLibraryStatusView>(find.byType(PhotosLibraryStatusView))
          .onRetry!;
      retry();
      retry();
      await tester.pump();
      expect(find.text('Loading your library'), findsOneWidget);
      expect(indexReads, 2);

      held.complete(buckets(['2026-07']));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(listed(tester), [julyId]);
    },
  );

  testWidgets(
    'photos_library_screen_saved_retry_callback_after_unmount_is_ignored',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      final now = DateTime.utc(2026, 12, 15, 12);
      // A failed index, then a failed month.
      for (final indexFails in [true, false]) {
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              now: () => now,
              readBuckets: () async {
                indexReads++;
                if (indexFails) throw slowDown;
                return buckets(['2026-07', '2026-06']);
              },
              readMonth: (key) async {
                if (key == '2026-07') return month([julyId], key);
                juneReads++;
                throw unavailable;
              },
            ),
          ),
        );
        await pumpUpdates(tester);
        final savedRetry = indexFails
            ? tester
                  .widget<PhotosLibraryStatusView>(
                    find.byType(PhotosLibraryStatusView),
                  )
                  .onRetry!
            : listedMonths(tester).last.onRetry!;
        final reads = (indexReads, juneReads);

        await tester.pumpWidget(const MaterialApp(home: SizedBox.shrink()));
        savedRetry();
        expect((indexReads, juneReads), reads);
        // Widget-test teardown also fails if the callback leaves a timer.
      }
    },
  );

  testWidgets(
    'photos_library_screen_unauthenticated_month_recheck_clears_library',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) throw unauthenticated;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              throw missing;
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(listedMonths(tester), isEmpty);
      expect((indexReads, juneReads), (2, 1));
    },
  );

  testWidgets('photos_library_screen_missing_month_revalidation_is_bounded', (
    tester,
  ) async {
    final activeSession = await session(tester);
    for (final removed in [false, true]) {
      var indexReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1 || !removed
                    ? ['2026-07', '2026-06']
                    : ['2026-07'],
              );
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              throw missing;
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(indexReads, 2, reason: 'removed=$removed');
      expect(juneReads, removed ? 1 : 2, reason: 'removed=$removed');
      expect(listed(tester), [julyId], reason: 'removed=$removed');
      if (removed) {
        expect(listedKeys(tester), ['2026-07']);
      } else {
        expect(noteOf(tester, '2026-06'), 'Month no longer available');
      }
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets(
    'photos_library_screen_missing_month_retry_survives_index_unavailability',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) throw unavailable;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              if (juneReads == 1) throw missing;
              return month([juneId], key);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (2, 1));
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (3, 2));
      expect(find.text('Photos is unavailable'), findsNothing);
      expect(listed(tester), [julyId, juneId]);
    },
  );

  testWidgets(
    'photos_library_screen_index_retry_is_discarded_by_a_new_session_or_return',
    (tester) async {
      final oldSession = await session(tester);
      final newSession = await session(tester);
      for (final replaceSession in [true, false]) {
        var indexReads = 0;
        var juneReads = 0;
        Widget view(AccountSession activeSession, int refreshRequest) => app(
          screen(
            session: activeSession,
            refreshRequest: refreshRequest,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) throw unavailable;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              if (juneReads == 1) throw missing;
              return month([juneId], key);
            },
          ),
        );

        await tester.pumpWidget(view(oldSession, 0));
        await pumpUpdates(tester);
        expect((indexReads, juneReads), (2, 1));
        expect(find.text('Photos is unavailable'), findsOneWidget);

        await tester.pumpWidget(
          replaceSession ? view(newSession, 0) : view(oldSession, 1),
        );
        await pumpUpdates(tester);
        expect(
          (indexReads, juneReads),
          (3, 2),
          reason: 'replaceSession=$replaceSession',
        );
        expect(listed(tester), [julyId, juneId]);
        expect(find.text('Photos is unavailable'), findsNothing);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets('photos_library_screen_kept_photos_end_with_their_session', (
    tester,
  ) async {
    final oldSession = await session(tester);
    final newSession = await session(tester);
    var down = false;
    Widget view(AccountSession activeSession, int refreshRequest) => app(
      screen(
        session: activeSession,
        keepsContent: true,
        refreshRequest: refreshRequest,
        readBuckets: () async =>
            down ? throw unavailable : buckets(['2026-07']),
        readMonth: (key) async => month([julyId], key),
      ),
    );

    await tester.pumpWidget(view(oldSession, 0));
    await pumpUpdates(tester);
    down = true;
    await tester.pumpWidget(view(oldSession, 1));
    await pumpUpdates(tester);
    expect(listed(tester), [julyId]);
    expect(find.text('Try again'), findsOneWidget);

    await tester.pumpWidget(view(newSession, 1));
    await pumpUpdates(tester);
    expect(find.byType(StubeMediaTile), findsNothing);
  });

  testWidgets(
    'photos_library_screen_navigation_refresh_during_a_month_cooldown_waits',
    (tester) async {
      final activeSession = await session(tester);
      for (final refreshAfterDeadline in [false, true]) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var indexReads = 0;
        var juneReads = 0;
        Widget view(int refreshRequest) => app(
          screen(
            session: activeSession,
            now: () => now,
            refreshRequest: refreshRequest,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              if (juneReads == 1) throw slowDown;
              return month([juneId], key);
            },
          ),
        );
        await tester.pumpWidget(view(0));
        await pumpUpdates(tester);
        expect((indexReads, juneReads), (1, 1));

        if (refreshAfterDeadline) now = now.add(const Duration(seconds: 31));
        await tester.pumpWidget(view(1));
        if (!refreshAfterDeadline) {
          await pumpUpdates(tester);
          expect(indexReads, 1, reason: 'during cooldown');
          expect(listed(tester), [julyId], reason: 'nothing is invalidated');
          now = now.add(const Duration(seconds: 31));
          await tester.pump(const Duration(seconds: 31));
        }
        await pumpUpdates(tester);

        expect(
          (indexReads, juneReads),
          (2, 2),
          reason: 'afterDeadline=$refreshAfterDeadline',
        );
        expect(listed(tester), [julyId, juneId]);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_retry_continuation_drops_when_refresh_context_changes',
    (tester) async {
      final activeSession = await session(tester);
      final heldRetryIndex = Completer<PhotosTimelineBucketList>();
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () {
              indexReads++;
              if (indexReads == 2) return Future.error(unavailable);
              if (indexReads == 3) return heldRetryIndex.future;
              return Future.value(buckets(['2026-07', '2026-06']));
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              juneReads++;
              if (juneReads == 1) throw missing;
              return month([juneId], key);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (2, 1));
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (3, 1));
      refreshGeneration++;
      // Stale: it must not replace what is read next.
      heldRetryIndex.complete(buckets(['2026-05']));
      await pumpUpdates(tester);

      expect((indexReads, juneReads), (4, 2));
      expect(listedKeys(tester), ['2026-07', '2026-06']);
      expect(listed(tester), [julyId, juneId]);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets('photos_library_screen_refresh_waiter_settles_on_session_loss', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final index = Completer<PhotosTimelineBucketList>();
    var active = true;
    var refreshSettled = false;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          isSessionActive: (_) => active,
          readBuckets: () => index.future,
          readMonth: (key) async => month(const [], key),
        ),
      ),
    );
    await tester.pump();
    final refresh = tester
        .widget<RefreshIndicator>(find.byType(RefreshIndicator))
        .onRefresh();
    unawaited(refresh.then((_) => refreshSettled = true));
    active = false;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await pumpUpdates(tester);
    expect(refreshSettled, isTrue);

    index.complete(buckets(['2026-07']));
    await pumpUpdates(tester);
    expect(listedMonths(tester), isEmpty);
    expect(find.text('No photos yet'), findsNothing);
  });

  testWidgets('photos_library_screen_pull_refresh_retries_after_deadline', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) throw slowDown;
            return buckets(const []);
          },
          readMonth: (key) async => month(const [], key),
        ),
      ),
    );
    await pumpUpdates(tester);
    now = now.add(const Duration(seconds: 31));
    await pull(tester);
    await pumpUpdates(tester);
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(find.text('No photos yet'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_month_rate_limit_retries_same_month_after_deadline',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      final juneRetry = Completer<PhotosTimelineBucketContents>();
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) throw slowDown;
              return juneRetry.future;
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect((julyReads, juneReads), (1, 1));
      expect(listed(tester), [julyId]);
      expect(noteOf(tester, '2026-06'), 'Too many requests');
      expect(retryEnabled(tester), isFalse);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (1, 1), reason: 'not on its own');
      expect(retryEnabled(tester), isTrue);
      await tester.tap(retryButton());
      await tester.pump();
      expect(juneReads, 2);
      expect(listed(tester), [julyId]);

      juneRetry.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect((julyReads, juneReads), (1, 2));
      expect(listed(tester), [julyId, juneId]);
      expect(retryButton(), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_retry_reads_the_index_first_when_a_refresh_waits',
    (tester) async {
      final activeSession = await session(tester);
      // By Retry, or by the app coming back.
      for (final byRetry in [true, false]) {
        var now = DateTime.utc(2026, 12, 15, 12);
        final order = <String>[];
        Widget view() => app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              order.add('index');
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              order.add('june');
              if (order.length == 2) throw slowDown;
              return month([juneId], key);
            },
          ),
        );
        await tester.pumpWidget(view());
        await pumpUpdates(tester);
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await pumpUpdates(tester);
        expect(order, ['index', 'june']);

        // The clock reaches the deadline before the timer does.
        now = now.add(const Duration(seconds: 31));
        await tester.pumpWidget(view());
        await tester.pump(const Duration(seconds: 1));
        if (byRetry) {
          await tester.tap(retryButton());
        } else {
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
        }
        await pumpUpdates(tester);

        expect(order, ['index', 'june', 'index', 'june'], reason: '$byRetry');
        expect(listed(tester), [julyId, juneId]);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_retry_claims_deferred_refresh_before_timer',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 2) return buckets(['2026-07']);
            if (indexReads == 3) throw slowDown;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            if (key == '2026-07') return month([julyId], key);
            juneReads++;
            if (juneReads == 1) throw slowDown;
            return month([juneId], key);
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (1, 1));
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(retryButton());
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (2, 1), reason: 'June is gone');
      expect(listedKeys(tester), ['2026-07']);

      // A later cooldown gets its own index read, and only one.
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 3);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 3);
      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      await tester.pump(const Duration(seconds: 31));
      expect(indexReads, 4);
      expect(listed(tester), [julyId, juneId]);
    },
  );

  testWidgets(
    'photos_library_screen_deferred_index_continuation_keeps_its_generation',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final indexA = Completer<PhotosTimelineBucketList>();
      Widget view(int refreshRequest) => app(
        screen(
          session: activeSession,
          now: () => now,
          refreshRequest: refreshRequest,
          readBuckets: () {
            indexReads++;
            if (indexReads == 2) return indexA.future;
            return Future.value(buckets(['2026-07', '2026-06']));
          },
          readMonth: (key) async {
            if (key == '2026-07') return month([julyId], key);
            juneReads++;
            if (juneReads == 1) throw slowDown;
            return month([juneId], key);
          },
        ),
      );
      await tester.pumpWidget(view(0));
      await pumpUpdates(tester);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (1, 1));

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      expect(indexReads, 2);

      await tester.pumpWidget(view(1));
      await pumpUpdates(tester);
      indexA.complete(buckets(['2026-05']));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(listedKeys(tester), ['2026-07', '2026-06']);
      expect(listed(tester), [julyId, juneId]);
    },
  );

  testWidgets(
    'photos_library_screen_refresh_drops_a_month_only_if_the_index_does',
    (tester) async {
      final activeSession = await session(tester);
      for (final keepJune in [true, false]) {
        var indexReads = 0;
        var juneReads = 0;
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              readBuckets: () async {
                indexReads++;
                return buckets(
                  indexReads == 1 || keepJune
                      ? ['2026-07', '2026-06']
                      : ['2026-07'],
                );
              },
              readMonth: (key) async {
                if (key == '2026-07') return month([julyId], key);
                juneReads++;
                return month(juneReads == 1 ? [juneId] : const [], key);
              },
            ),
          ),
        );
        await pumpUpdates(tester);
        expect(listed(tester), [julyId, juneId]);

        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await refresh;
        await pumpUpdates(tester);

        expect(indexReads, 2, reason: 'keepJune=$keepJune');
        expect(juneReads, keepJune ? 2 : 1);
        expect(
          listedKeys(tester),
          keepJune ? ['2026-07', '2026-06'] : ['2026-07'],
        );
        expect(listed(tester), [julyId]);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets('photos_library_screen_late_month_does_not_clear_newer_status', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    final juneResponse = Completer<PhotosTimelineBucketContents>();
    Widget view(int refreshRequest) => app(
      screen(
        session: activeSession,
        refreshRequest: refreshRequest,
        readBuckets: () async {
          indexReads++;
          if (indexReads > 1) throw unavailable;
          return buckets(['2026-07', '2026-06']);
        },
        readMonth: (key) => key == '2026-07'
            ? Future.value(month([julyId], key))
            : juneResponse.future,
      ),
    );
    await tester.pumpWidget(view(0));
    await pumpUpdates(tester);

    await tester.pumpWidget(view(1));
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(find.text('Photos is unavailable'), findsOneWidget);

    juneResponse.complete(month([juneId], '2026-06'));
    await pumpUpdates(tester);
    expect(find.text('Photos is unavailable'), findsOneWidget);
    expect(listedMonths(tester), isEmpty);
  });

  testWidgets(
    'photos_library_screen_cooldown_defers_a_refresh_to_a_fresh_index',
    (tester) async {
      final activeSession = await session(tester);
      for (final (label, refreshedKeys, expected) in [
        ('same month', ['2026-07', '2026-06'], [julyId, juneId]),
        ('replacement month', ['2026-07', '2026-05'], [julyId, mayId]),
        ('month removed', ['2026-07'], [julyId]),
      ]) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var indexReads = 0;
        var juneReads = 0;
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              now: () => now,
              readBuckets: () async {
                indexReads++;
                return buckets(
                  indexReads == 1 ? ['2026-07', '2026-06'] : refreshedKeys,
                );
              },
              readMonth: (key) async {
                if (key == '2026-07') return month([julyId], key);
                if (key == '2026-05') return month([mayId], key);
                juneReads++;
                if (juneReads == 1) throw slowDown;
                return month([juneId], key);
              },
            ),
          ),
        );
        await pumpUpdates(tester);
        expect(juneReads, 1, reason: label);
        expect(listed(tester), [julyId], reason: label);

        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await tester.pump();
        expect((indexReads, juneReads), (1, 1), reason: label);

        now = now.add(const Duration(seconds: 31));
        await tester.pump(const Duration(seconds: 31));
        await pumpUpdates(tester);
        await refresh;
        expect(indexReads, 2, reason: label);
        expect(listed(tester), expected, reason: label);
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets('photos_library_real_grid_short_month_supports_pull_to_refresh', (
    tester,
  ) async {
    final activeSession = await session(tester);
    const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        PhotosLibraryScreen(
          session: activeSession,
          createLoader: (session) => PhotosLibraryMonthLoader(
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07']);
            },
            readMonth: (key) async => month([asset], key),
            isSessionCurrent: () => true,
            refreshGeneration: () => 1,
          ),
          isSessionActive: (_) => true,
          createThumbnailLoader: (session, onReauthenticationRequired) =>
              thumbnailLoader(
                session,
                (_) async => http.Response.bytes(
                  _pngWide(1),
                  200,
                  headers: {'content-type': 'image/png'},
                ),
                onReauthenticationRequired: (_) async {},
              ),
        ),
      ),
    );
    await pumpUpdates(tester);
    expect(find.byType(PhotosLibraryTimelineGrid), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);

    final position = tester.state<ScrollableState>(gridScrollable()).position;
    expect(position.maxScrollExtent, 0);
    await tester.drag(gridScrollable(), const Offset(0, 180));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('photos_library_screen_pull_refresh_waits_for_retry_after', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Slow down',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return buckets(const []);
          },
          readMonth: (key) async => month(const [], key),
        ),
      ),
    );
    await pumpUpdates(tester);
    final scroll = find.byType(CustomScrollView);
    final pullStart = tester.getTopLeft(scroll) + const Offset(12, 12);
    await tester.dragFrom(pullStart, const Offset(0, 400));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    expect(indexReads, 1);
  });

  testWidgets(
    'photos_library_pull_during_a_month_cooldown_waits_for_the_deadline',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshGeneration = 1;
      final order = <String>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            refreshGeneration: () => refreshGeneration,
            onRefreshStarted: () => refreshGeneration++,
            readBuckets: () async {
              order.add('index');
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              order.add('june');
              if (order.length == 2) throw slowDown;
              return month([juneId], key);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(order, ['index', 'june']);

      final generationBeforePull = refreshGeneration;
      await pull(tester);
      await pumpUpdates(tester);
      expect(order, ['index', 'june'], reason: 'no early retry');
      expect(
        refreshGeneration,
        generationBeforePull,
        reason: 'a pull inside the cooldown invalidates nothing',
      );
      expect(listed(tester), [julyId]);

      now = now.add(const Duration(seconds: 10));
      await tester.pump(const Duration(seconds: 10));
      await pumpUpdates(tester);
      expect(order, ['index', 'june'], reason: 'still cooling down');

      now = now.add(const Duration(seconds: 21));
      await tester.pump(const Duration(seconds: 21));
      await pumpUpdates(tester);
      expect(order, ['index', 'june', 'index', 'june']);
      expect(listed(tester), [julyId, juneId]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_library_screen_maps_terminal_and_retryable_index_states',
    (tester) async {
      for (final (type, title, retry) in [
        ('urn:stube:problem:not-found', 'Photos is turned off', false),
        ('urn:stube:problem:forbidden', 'No access to Photos', false),
        (
          'urn:stube:problem:photos:library-too-large',
          'Library too large',
          false,
        ),
        ('urn:stube:problem:unavailable', 'Photos is unavailable', true),
      ]) {
        final activeSession = await session(tester);
        var reads = 0;
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              readBuckets: () async {
                reads++;
                if (retry && reads > 1) return buckets(const []);
                final status = switch (type) {
                  'urn:stube:problem:not-found' => 404,
                  'urn:stube:problem:forbidden' => 403,
                  'urn:stube:problem:photos:library-too-large' => 503,
                  _ => 503,
                };
                throw StubeProblem(
                  type: type,
                  title: 'Synthetic error',
                  status: status,
                );
              },
              readMonth: (key) async => month(const [], key),
            ),
          ),
        );
        await pumpUpdates(tester);

        expect(find.text(title), findsOneWidget, reason: type);
        expect(find.text('Retry'), retry ? findsOneWidget : findsNothing);
        if (retry) {
          await tester.tap(find.text('Retry'));
          await pumpUpdates(tester);
          expect(reads, 2);
          expect(find.text('No photos yet'), findsOneWidget);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  String denseId(int index) =>
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${index.toRadixString(16).padLeft(12, '0')}';

  Widget localizedApp(Widget library, Locale locale) => MaterialApp(
    key: ValueKey(locale),
    theme: StubeTheme.light(),
    locale: locale,
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    supportedLocales: const [Locale('en', 'GB'), Locale('fr', 'FR')],
    home: Scaffold(body: library),
  );

  PhotosLibraryScreen realLibrary(
    AccountSession activeSession,
    List<Map<String, Object?>> items, {
    List<String>? requested,
  }) => PhotosLibraryScreen(
    session: activeSession,
    createLoader: (_) => PhotosLibraryMonthLoader(
      readBuckets: () async => buckets(['2026-04']),
      readMonth: (_) async =>
          PhotosTimelineBucketContents.fromJson({'items': items}),
      isSessionCurrent: () => true,
      refreshGeneration: () => 1,
    ),
    isSessionActive: (_) => true,
    createThumbnailLoader: (active, onReauthenticationRequired) =>
        thumbnailLoader(active, (request) async {
          requested?.add(request.url.path);
          return http.Response.bytes(
            _pngWide(1),
            200,
            headers: {'content-type': 'image/png'},
          );
        }, onReauthenticationRequired: onReauthenticationRequired),
  );

  Map<String, Object?> rawItem(int index, String takenLocal) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': denseId(index),
    'kind': 'photo',
    'taken_local': takenLocal,
    'thumb_v': 'synthetic-v1',
  };

  Future<void> drain(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  testWidgets('photos_library_groups_by_localized_day', (tester) async {
    final semantics = tester.ensureSemantics();
    tester.view.physicalSize = const Size(390, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final activeSession = await session(tester);
    final items = [
      rawItem(1, '2026-04-10T23:45:00-11:00'),
      rawItem(2, '2026-04-10T08:30:00'),
      rawItem(3, '2026-04-09T23:59:00Z'),
      rawItem(4, '2026-04-09T00:05:00'),
      rawItem(5, '2026-04-08T12:00:00'),
    ];
    final cases = <(Locale, String, List<(String, String)>)>[
      (
        const Locale('en', 'GB'),
        'April 2026',
        [
          ('10 Apr', 'Friday, 10 April 2026'),
          ('9 Apr', 'Thursday, 9 April 2026'),
          ('8 Apr', 'Wednesday, 8 April 2026'),
        ],
      ),
      (
        const Locale('fr', 'FR'),
        'avril 2026',
        [
          ('10 avr.', 'vendredi 10 avril 2026'),
          ('9 avr.', 'jeudi 9 avril 2026'),
          ('8 avr.', 'mercredi 8 avril 2026'),
        ],
      ),
    ];
    for (final (locale, month, days) in cases) {
      await tester.pumpWidget(
        localizedApp(realLibrary(activeSession, items), locale),
      );
      await drain(tester);

      expect(find.text(month), findsOneWidget);
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('photos-library-month-count')),
            )
            .data,
        '5 items',
      );
      final chips = [
        for (final (compact, _) in days) tester.getTopLeft(find.text(compact)),
      ];
      // Reading order: the days follow each other through the month's rows.
      for (final (earlier, later) in [(0, 1), (1, 2)]) {
        final a = chips[earlier], b = chips[later];
        expect(b.dy > a.dy || (b.dy == a.dy && b.dx > a.dx), isTrue);
      }
      for (final (_, full) in days) {
        expect(find.text(full), findsNothing);
        expect(
          headerLabels(tester).where((label) => label == full),
          hasLength(1),
          reason: 'the full date is read once, as a header',
        );
      }
      final tiles = tester.widgetList<StubeMediaTile>(
        find.byType(StubeMediaTile),
      );
      expect(tiles.map((tile) => tile.item.id), [
        for (var i = 1; i <= 5; i++) denseId(i),
      ]);
      await tester.pumpWidget(const SizedBox.shrink());
    }
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  List<Map<String, Object?>> denseItems() => [
    for (var i = 0; i < 300; i++)
      rawItem(i, '2026-04-10T12:${(i % 60).toString().padLeft(2, '0')}:00'),
  ];

  testWidgets('photos_library_dense_month_keeps_every_row_reachable', (
    tester,
  ) async {
    final activeSession = await session(tester);
    await tester.pumpWidget(
      localizedApp(
        realLibrary(activeSession, denseItems()),
        const Locale('en', 'GB'),
      ),
    );
    await drain(tester);

    final position = tester.state<ScrollableState>(gridScrollable()).position;
    final seen = builtTileIds(tester);
    expect(seen, contains(denseId(0)));
    expect(seen.length, lessThan(300), reason: 'the grid builds lazily');
    while (position.pixels < position.maxScrollExtent) {
      position.jumpTo(
        (position.pixels + 300).clamp(0, position.maxScrollExtent).toDouble(),
      );
      await tester.pump();
      seen.addAll(builtTileIds(tester));
    }

    expect(seen, {for (var i = 0; i < 300; i++) denseId(i)});
    final last = tester.getRect(
      find.byWidgetPredicate(
        (widget) => widget is StubeMediaTile && widget.item.id == denseId(299),
      ),
    );
    expect(
      last.bottom,
      lessThanOrEqualTo(tester.getRect(gridScrollable()).bottom),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('photos_library_dense_month_requests_visible_thumbnails_only', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final activeSession = await session(tester);
    final paths = <String>[];
    await tester.pumpWidget(
      localizedApp(
        realLibrary(activeSession, denseItems(), requested: paths),
        const Locale('en', 'GB'),
      ),
    );

    Future<void> settleRequests() async {
      var stable = 0;
      var last = -1;
      for (var i = 0; i < 40 && stable < 3; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 50));
        stable = paths.length == last ? stable + 1 : 0;
        last = paths.length;
      }
    }

    Set<String> requestedIds() => {
      for (var i = 0; i < 300; i++)
        if (paths.any(
          (path) => path.contains(i.toRadixString(16).padLeft(12, '0')),
        ))
          denseId(i),
    };
    await settleRequests();

    final visible = visibleTileIds(tester);

    final builtOffscreen = builtTileIds(tester).difference(visible);
    expect(visible, isNotEmpty);
    expect(builtOffscreen, isNotEmpty, reason: 'the cache extent builds more');
    expect(requestedIds(), visible);
    final before = requestedIds();

    final position = tester.state<ScrollableState>(gridScrollable()).position;
    position.jumpTo(position.maxScrollExtent / 2);
    await tester.pump();
    await settleRequests();

    final nowVisible = visibleTileIds(tester);
    final stillOffscreen = builtTileIds(tester)
        .difference(nowVisible)
        .difference(before);
    expect(nowVisible.intersection(visible), isEmpty);
    expect(stillOffscreen, isNotEmpty);
    expect(requestedIds().difference(before), nowVisible);
    expect(requestedIds().intersection(stillOffscreen), isEmpty);
    expect(tester.takeException(), isNull);
  });
}

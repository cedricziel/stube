import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/library_grid_viewport.dart';
import 'support/semantics_labels.dart';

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
    PhotosLibraryMonthRenderer? renderMonth,
    PhotosLibraryThumbnailLoaderFactory? createThumbnailLoader,
    bool Function(AccountSession)? isSessionActive,
    int Function()? refreshGeneration,
    DateTime Function()? now,
    int refreshRequest = 0,
    VoidCallback? onRefreshStarted,
    ValueChanged<bool>? onDestinationVisibilityChanged,
  }) => PhotosLibraryScreen(
    session: session,
    createLoader: (activeSession) => PhotosLibraryMonthLoader(
      readBuckets: readBuckets,
      readMonth: readMonth,
      isSessionCurrent: () => (isSessionActive ?? (_) => true)(activeSession),
      refreshGeneration: refreshGeneration ?? () => 1,
    ),
    isSessionActive: isSessionActive ?? (_) => true,
    renderMonth: renderMonth,
    createThumbnailLoader: createThumbnailLoader,
    now: now,
    refreshRequest: refreshRequest,
    onRefreshStarted: onRefreshStarted,
    onDestinationVisibilityChanged: onDestinationVisibilityChanged,
  );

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
      for (var i = 0; i < 10 && requests.length < 3; i++) {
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
      expect(requests, hasLength(3));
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
      expect(find.byType(RawImage), findsNWidgets(3));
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

      await tester.tap(
        find.byKey(const ValueKey('photos-library-older-action')),
      );
      await pumpUpdates(tester);
      for (var i = 0; i < 10 && requests.length < 4; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await pumpUpdates(tester);
      expect(requests, hasLength(4));
      expect(monthReads, ['2026-07', '2026-06']);
      expect(
        tester
            .widget<PhotosLibraryMonthGrid>(find.byType(PhotosLibraryMonthGrid))
            .onLoadOlder,
        isNull,
        reason: 'the oldest month has no Older action',
      );
      expect(
        find.byKey(const ValueKey('photos-library-older-action')),
        findsNothing,
      );

      denyAfterRefresh = true;
      await tester.pumpWidget(app(screenFor(1)));
      await pumpUpdates(tester);
      for (var i = 0; i < 10 && requests.length < 6; i++) {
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

      expect(requests, hasLength(5));
      expect(monthReads, ['2026-07', '2026-06', '2026-06']);
      expect(find.byType(PhotosLibraryMonthThumbnails), findsNothing);
      expect(find.byType(RawImage), findsNothing);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(find.text('No accessible photos in this month'), findsOneWidget);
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
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final secondStarted = Zone.root.run(Completer<void>.new);
      final heldSecond = Zone.root.run(Completer<http.Response>.new);
      var requests = 0;
      late PhotosLibraryMonthLoader monthLoader;
      final screen = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async => month([asset], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnailLoader(active, (_) {
              requests++;
              if (requests == 1) {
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
              }
              if (requests == 2) {
                secondStarted.complete();
                return heldSecond.future;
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

      try {
        await tester.pumpWidget(app(screen));
        await pumpUpdates(tester);
        for (
          var i = 0;
          i < 30 &&
              !find
                  .text('No accessible photos in this month')
                  .evaluate()
                  .isNotEmpty;
          i++
        ) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        expect(monthLoader.loadedMonths['2026-07'], isEmpty);
        await tester.tap(find.text('Older'));
        await pumpUpdates(tester);
        for (var i = 0; i < 30 && requests < 2; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        expect(requests, 2);
        await tester.runAsync(
          () => secondStarted.future.timeout(const Duration(seconds: 2)),
        );
        expect(monthLoader.activeMonthKey, '2026-06');
        expect(monthLoader.loadedMonths['2026-06']!.map((item) => item.id), [
          asset,
        ]);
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
    'photos_library_does_not_show_old_month_image_while_same_asset_refetches',
    (tester) async {
      final activeSession = await session(tester);
      const asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final secondStarted = Zone.root.run(Completer<void>.new);
      final heldSecond = Zone.root.run(Completer<http.Response>.new);
      var requests = 0;
      late PhotosLibraryMonthLoader monthLoader;
      final screen = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async => month([asset], key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnailLoader(active, (_) {
              requests++;
              if (requests == 1) {
                return Future.value(
                  http.Response.bytes(
                    _pngWide(1),
                    200,
                    headers: {'content-type': 'image/png'},
                  ),
                );
              }
              secondStarted.complete();
              return heldSecond.future;
            }, onReauthenticationRequired: onReauthenticationRequired),
      );

      try {
        await tester.pumpWidget(app(screen));
        await pumpUpdates(tester);
        for (var i = 0; i < 30 && requests < 1; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await pumpUpdates(tester);
        for (
          var i = 0;
          i < 30 && find.byType(RawImage).evaluate().isEmpty;
          i++
        ) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        expect(find.byType(RawImage), findsOneWidget);
        expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 1);

        final older = find.byKey(const ValueKey('photos-library-older-action'));
        await tester.ensureVisible(older);
        await tester.tap(older);
        await pumpUpdates(tester);
        for (var i = 0; i < 30 && requests < 2; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        await tester.runAsync(
          () => secondStarted.future.timeout(const Duration(seconds: 2)),
        );
        expect(monthLoader.activeMonthKey, '2026-06');
        expect(find.byType(StubeMediaTile), findsOneWidget);
        expect(find.byType(RawImage), findsNothing);

        heldSecond.complete(
          http.Response.bytes(
            _pngWide(2),
            200,
            headers: {'content-type': 'image/png'},
          ),
        );
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await pumpUpdates(tester);
        for (
          var i = 0;
          i < 30 && find.byType(RawImage).evaluate().isEmpty;
          i++
        ) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.pump();
        }
        expect(find.byType(RawImage), findsOneWidget);
        expect(tester.widget<RawImage>(find.byType(RawImage)).image!.width, 2);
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
    'photos_library_removed_thumbnail_updates_an_inactive_retained_month',
    (tester) async {
      final activeSession = await session(tester);
      const denied = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const sibling = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const june = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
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
            return month(key == '2026-07' ? [denied, sibling] : [june], key);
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
                if (id == denied.split(':').last) {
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
      final siblingImage = thumbnails.imageFor(
        month([sibling], '2026-07').items.single,
        scope: acceptedJuly,
        ownerGeneration: 1,
      );
      expect(siblingImage, isNotNull);
      expect(_cached(siblingImage!), isTrue);
      await tester.tap(
        find.byKey(const ValueKey('photos-library-older-action')),
      );
      await pumpUpdates(tester);
      expect(monthReads, ['2026-07', '2026-06']);
      expect(monthLoader.loadedMonths['2026-07']!.map((i) => i.id), [
        denied,
        sibling,
      ]);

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

      expect(monthLoader.loadedMonths['2026-07']!.map((i) => i.id), [sibling]);
      expect(monthLoader.loadedMonths['2026-06']!.map((i) => i.id), [june]);
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(
        identical(
          thumbnails.imageFor(
            month([sibling], '2026-07').items.single,
            scope: acceptedJuly,
            ownerGeneration: 1,
          ),
          siblingImage,
        ),
        isTrue,
      );
      expect(_cached(siblingImage), isTrue);
      expect(reauthentications, 0);
      expect(monthReads, ['2026-07', '2026-06']);
    },
  );

  testWidgets(
    'photos_library_screen_older_dense_month_shows_heading_and_first_row',
    (tester) async {
      final activeSession = await session(tester);
      String assetId(int index) =>
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${index.toRadixString(16).padLeft(12, '0')}';
      final july = List.generate(24, assetId);
      final june = List.generate(24, (index) => assetId(index + 100));
      late PhotosLibraryMonthLoader monthLoader;
      final view = PhotosLibraryScreen(
        session: activeSession,
        createLoader: (_) => monthLoader = PhotosLibraryMonthLoader(
          readBuckets: () async => buckets(['2026-07', '2026-06']),
          readMonth: (key) async => month(key == '2026-07' ? july : june, key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        ),
        isSessionActive: (_) => true,
        createThumbnailLoader: (active, onReauthenticationRequired) =>
            thumbnailLoader(
              active,
              (_) async => http.Response.bytes(
                _pngWide(1),
                200,
                headers: {'content-type': 'image/png'},
              ),
              onReauthenticationRequired: onReauthenticationRequired,
            ),
      );
      await tester.pumpWidget(app(view));
      await pumpUpdates(tester);

      expect(find.text('July 2026'), findsOneWidget);
      final scrollable = find.descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable.first).position;
      position.jumpTo(position.maxScrollExtent);
      await pumpUpdates(tester);
      final older = find.byKey(const ValueKey('photos-library-older-action'));
      expect(older, findsOneWidget);
      await tester.ensureVisible(older);
      await tester.tap(older);
      for (var i = 0; i < 30 && monthLoader.activeMonthKey != '2026-06'; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      await pumpUpdates(tester);

      expect(monthLoader.activeMonthKey, '2026-06');
      expect(find.text('June 2026'), findsOneWidget);
      final heading = tester.getRect(
        find.byKey(const ValueKey('photos-library-month-heading')),
      );
      final viewport = tester.getRect(
        find
            .descendant(
              of: find.byType(PhotosLibraryMonthGrid),
              matching: find.byType(Scrollable),
            )
            .first,
      );
      final visibleIds = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .map((tile) => tile.item.id)
          .toSet();
      expect(visibleIds, containsAll(june.take(3)));
      final firstRow = find.byWidgetPredicate(
        (widget) =>
            widget is StubeMediaTile && june.take(3).contains(widget.item.id),
      );
      expect(firstRow, findsNWidgets(3));
      expect(heading.top, greaterThanOrEqualTo(viewport.top));
      for (final tile in tester.widgetList<StubeMediaTile>(firstRow)) {
        final rect = tester.getRect(find.byWidget(tile));
        expect(rect.top, greaterThanOrEqualTo(viewport.top));
        expect(rect.bottom, lessThanOrEqualTo(viewport.bottom));
      }
      expect(tester.takeException(), isNull);
    },
  );

  group('photos_library_screen_newer', () {
    const older = ValueKey('photos-library-older-action');
    const newer = ValueKey('photos-library-newer-action');
    String assetId(int index) =>
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-${index.toRadixString(16).padLeft(12, '0')}';
    final bodies = {
      '2026-07': List.generate(60, assetId),
      '2026-06': List.generate(60, (index) => assetId(index + 100)),
      '2026-04': List.generate(60, (index) => assetId(index + 300)),
    };
    late PhotosLibraryMonthLoader months;

    Future<void> settle(WidgetTester tester) async {
      for (var i = 0; i < 30; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    var refreshes = 0;

    Finder grid() => find
        .descendant(
          of: find.byType(PhotosLibraryMonthGrid),
          matching: find.byType(Scrollable),
        )
        .first;
    ScrollPosition position(WidgetTester tester) =>
        tester.state<ScrollableState>(grid()).position;

    Future<void> mount(
      WidgetTester tester, {
      List<String> keys = const ['2026-07', '2026-06'],
      Future<PhotosTimelineBucketContents> Function(String key)? read,
      Widget Function(Widget library)? frame,
    }) async {
      final activeSession = await session(tester);
      await tester.pumpWidget(
        (frame ?? app)(
          PhotosLibraryScreen(
            session: activeSession,
            createLoader: (_) => months = PhotosLibraryMonthLoader(
              readBuckets: () async => buckets(keys),
              readMonth: read ?? (key) async => month(bodies[key]!, key),
              isSessionCurrent: () => true,
              refreshGeneration: () => refreshes,
            ),
            onRefreshStarted: () => refreshes++,
            // Offers Select; no test here opens a photo.
            createPreviewClient: ({required session, required isCurrent}) =>
                throw UnimplementedError(),
            isSessionActive: (_) => true,
            createThumbnailLoader: (active, onReauthenticationRequired) =>
                thumbnailLoader(
                  active,
                  (_) async => http.Response.bytes(
                    _pngWide(1),
                    200,
                    headers: {'content-type': 'image/png'},
                  ),
                  onReauthenticationRequired: onReauthenticationRequired,
                ),
          ),
        ),
      );
      await settle(tester);
    }

    Future<void> openOlder(WidgetTester tester) async {
      final at = position(tester);
      at.jumpTo(at.maxScrollExtent);
      await settle(tester);
      await tester.ensureVisible(find.byKey(older));
      await tester.tap(find.byKey(older));
      await settle(tester);
    }

    void expectEndOf(WidgetTester tester, String key) {
      expect(months.activeMonthKey, key);
      expect(position(tester).extentAfter, 0);
      final shown = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .map((tile) => tile.item.id);
      expect(shown, contains(bodies[key]!.last));
      expect(shown, isNot(contains(bodies[key]!.first)));
    }

    testWidgets('scrolling_up_past_the_top_opens_it_at_its_end', (
      tester,
    ) async {
      await mount(tester);
      expect(find.byKey(newer), findsNothing);
      await openOlder(tester);
      expect(months.activeMonthKey, '2026-06');
      expect(find.byKey(newer).hitTestable(), findsOneWidget);

      await tester.drag(grid(), const Offset(0, 120));
      await settle(tester);
      expectEndOf(tester, '2026-07');

      // From there, scrolling on goes up through the month and stays in it.
      position(tester).jumpTo(200);
      await tester.pump();
      await tester.drag(grid(), const Offset(0, 400));
      await settle(tester);
      expect(months.activeMonthKey, '2026-07');
      expect(position(tester).pixels, 0);
      expect(find.byKey(newer), findsNothing);
    });

    testWidgets('its_button_opens_it_at_its_end_and_loads_it_when_needed', (
      tester,
    ) async {
      await mount(tester);
      await openOlder(tester);
      // A refresh keeps only the open month.
      await months.loadLatest();
      await settle(tester);
      await tester.tap(find.byKey(newer));
      await settle(tester);
      expectEndOf(tester, '2026-07');
      expect(tester.takeException(), isNull);
    });

    testWidgets('a_pull_refreshes_only_in_the_newest_month', (tester) async {
      await mount(tester);
      final before = refreshes;
      await tester.drag(grid(), const Offset(0, 300));
      await settle(tester);
      expect(refreshes, before + 1);

      await openOlder(tester);
      await tester.drag(grid(), const Offset(0, 300));
      await settle(tester);
      expect(refreshes, before + 1);
      expect(months.activeMonthKey, '2026-07');
    });

    Widget tabs(Widget library) => app(
      PhotosLibraryNavigation(
        library: library,
        albums: const Text('Albums slot'),
        accountName: 'Alex',
        onAccount: () {},
      ),
    );
    Future<void> tapLibrary(WidgetTester tester) async {
      await tester.tap(find.widgetWithText(NavigationDestination, 'Library'));
      await settle(tester);
    }

    void phone(WidgetTester tester) {
      tester.view.physicalSize = const Size(390, 800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
    }

    testWidgets('the_library_tab_goes_to_the_top_then_to_the_newest_month', (
      tester,
    ) async {
      phone(tester);
      await mount(tester, keys: ['2026-07', '2026-06', '2026-04'], frame: tabs);
      await openOlder(tester);
      await openOlder(tester);
      expect(months.activeMonthKey, '2026-04');
      final before = refreshes;
      position(tester).jumpTo(position(tester).maxScrollExtent);
      await tester.pump();

      await tapLibrary(tester);
      expect(months.activeMonthKey, '2026-04');
      expect(position(tester).pixels, 0);

      await tapLibrary(tester);
      expect(months.activeMonthKey, '2026-07');
      expect(position(tester).pixels, 0);

      await tapLibrary(tester);
      expect(months.activeMonthKey, '2026-07');
      expect(refreshes, before);
    });

    testWidgets('the_library_tab_keeps_the_month_while_selecting', (
      tester,
    ) async {
      phone(tester);
      await mount(tester, frame: tabs);
      await openOlder(tester);
      await tester.tap(find.text('Select'));
      await settle(tester);
      expect(find.byKey(newer), findsNothing);
      await tapLibrary(tester);
      expect(months.activeMonthKey, '2026-06');
    });

    for (final platform in [TargetPlatform.android, TargetPlatform.iOS]) {
      testWidgets('only_a_deliberate_pull_changes_the_month_$platform', (
        tester,
      ) async {
        await mount(tester, keys: ['2026-07', '2026-06', '2026-04']);
        // The finger moves in steps, as a real one does.
        Future<void> pull(List<double> steps) async {
          final finger = await tester.startGesture(tester.getCenter(grid()));
          // Starts the drag; the list does not move with it yet.
          await finger.moveBy(Offset(0, steps.first.sign * 20));
          for (final step in steps) {
            await finger.moveBy(Offset(0, step));
            await tester.pump(const Duration(milliseconds: 16));
          }
          await finger.up();
          await settle(tester);
        }

        Future<void> toEnd() async {
          position(tester).jumpTo(position(tester).maxScrollExtent);
          await settle(tester);
        }

        await toEnd();
        await pull([-20, -20]);
        expect(months.activeMonthKey, '2026-07');
        await toEnd();
        await pull([-20, -20]);
        expect(months.activeMonthKey, '2026-07', reason: 'pulls do not add up');
        await toEnd();
        // Far past the distance, still one month.
        await pull([for (var i = 0; i < 12; i++) -20]);
        expect(months.activeMonthKey, '2026-06');

        await pull([20, 20]);
        expect(months.activeMonthKey, '2026-06');
        expect(position(tester).pixels, 0);
        await toEnd();
        position(tester).jumpTo(100);
        await tester.pump();
        // The way to the top does not count; what goes on past it does.
        await pull([50, 50, 20, 20]);
        expect(months.activeMonthKey, '2026-06');
        position(tester).jumpTo(100);
        await tester.pump();
        await pull([50, 50, 20, 20, 20, 20]);
        expect(months.activeMonthKey, '2026-07');
      }, variant: TargetPlatformVariant.only(platform));
    }

    testWidgets('the_bar_names_the_month_while_its_heading_is_out_of_view', (
      tester,
    ) async {
      phone(tester);
      await mount(tester, frame: tabs);
      Finder inBar(String text) =>
          find.descendant(of: find.byType(AppBar), matching: find.text(text));
      expect(inBar('Library'), findsOneWidget);
      expect(inBar('July 2026'), findsNothing);

      position(tester).jumpTo(position(tester).maxScrollExtent);
      await settle(tester);
      expect(inBar('Library'), findsOneWidget);
      expect(inBar('July 2026'), findsOneWidget);

      await openOlder(tester);
      expect(inBar('July 2026'), findsNothing);
      expect(inBar('June 2026'), findsNothing);
      expect(find.text('June 2026').hitTestable(), findsOneWidget);

      // The newer month opens at its end, far from its heading.
      await tester.tap(find.byKey(newer));
      await settle(tester);
      expect(inBar('July 2026'), findsOneWidget);
      await tapLibrary(tester);
      expect(inBar('July 2026'), findsNothing);
      expect(tester.takeException(), isNull);

      // Signing out takes the bar and the grid away together.
      position(tester).jumpTo(position(tester).maxScrollExtent);
      await settle(tester);
      expect(inBar('July 2026'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
      await tester.pump();
      expect(tester.takeException(), isNull);
    });

    testWidgets('a_change_of_month_is_announced_once', (tester) async {
      await mount(tester);
      expect(tester.takeAnnouncements(), isEmpty);
      await openOlder(tester);
      expect(tester.takeAnnouncements().map((a) => a.message), ['June 2026']);
      await tester.tap(find.byKey(newer));
      await settle(tester);
      expect(tester.takeAnnouncements().map((a) => a.message), ['July 2026']);

      await months.loadLatest();
      await settle(tester);
      expect(tester.takeAnnouncements(), isEmpty, reason: 'the same month');
    });

    testWidgets('it_leaves_a_failed_older_month_behind', (tester) async {
      await mount(
        tester,
        keys: ['2026-07', '2026-06', '2026-04'],
        read: (key) async => key == '2026-04'
            ? throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Unavailable',
                status: 503,
              )
            : month(bodies[key]!, key),
      );
      await openOlder(tester);
      await openOlder(tester);
      expect(months.activeMonthKey, '2026-06');
      expect(find.text('Retry'), findsOneWidget);

      position(tester).jumpTo(0);
      await tester.pump();
      await tester.tap(find.byKey(newer));
      await settle(tester);
      expectEndOf(tester, '2026-07');
      expect(find.text('Retry'), findsNothing);
    });
  });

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
          readMonth: (key) async => month([assetsByMonth[key]!], key),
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
      for (final expected in ['2026-06', '2026-05', '2026-04']) {
        await tester.tap(
          find.byKey(const ValueKey('photos-library-older-action')),
        );
        await pumpUpdates(tester);
        expect(monthLoader.activeMonthKey, expected);
      }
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
      expect(monthLoader.activeMonthKey, '2026-04');
      expect(find.text('Sign in again to view your library.'), findsNothing);
    },
  );

  Future<void> retryAfterOlderRecheckFailure(
    WidgetTester tester, {
    required bool repopulateJuneOnRetry,
  }) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var juneReads = 0;
    var mayReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05']);
          },
          readMonth: (key) {
            if (key == '2026-07') return Future.value(month([julyId], key));
            if (key == '2026-06') {
              juneReads++;
              if (juneReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Month unavailable',
                  status: 503,
                );
              }
              if (juneReads == 3 && repopulateJuneOnRetry) {
                return Future.value(month([juneId], key));
              }
              return Future.value(month(const [], key));
            }
            mayReads++;
            return Future.value(month([mayId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    callbacks.last();
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(juneReads, 2);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    if (repopulateJuneOnRetry) {
      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
    } else {
      expect(indexReads, 3);
      expect(juneReads, 4);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    }
    expect(find.text('Retry'), findsNothing);
  }

  Future<void> retryAfterOlderCandidateFailure(
    WidgetTester tester, {
    required bool repopulateMayOnRetry,
  }) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var mayReads = 0;
    var aprilReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05', '2026-04']);
          },
          readMonth: (key) {
            if (key == '2026-07') return Future.value(month([julyId], key));
            if (key == '2026-06') return Future.value(month(const [], key));
            if (key == '2026-05') {
              mayReads++;
              if (mayReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Month unavailable',
                  status: 503,
                );
              }
              if (mayReads == 2 && repopulateMayOnRetry) {
                return Future.value(month([mayId], key));
              }
              return Future.value(month(const [], key));
            }
            aprilReads++;
            return Future.value(month([aprilId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    callbacks.last();
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(mayReads, 1);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    if (repopulateMayOnRetry) {
      expect(indexReads, 2);
      expect(mayReads, 2);
      expect(aprilReads, 0);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    } else {
      expect(indexReads, 3);
      expect(mayReads, 3);
      expect(aprilReads, 1);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);
    }
  }

  Future<void> exhaustedTraversalRetryCase(
    WidgetTester tester, {
    required bool discovery,
    required bool repopulateCandidate,
    required bool tryFreshOlder,
  }) async {
    final activeSession = await session(tester);
    final reads = <String, int>{};
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
    const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4dc';
    const februaryId =
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4db';
    final retryMonth = discovery ? '2026-04' : '2026-03';
    final retryId = discovery ? aprilId : marchId;
    var indexReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets([
              '2026-07',
              '2026-06',
              '2026-05',
              '2026-04',
              '2026-03',
              '2026-02',
            ]);
          },
          readMonth: (key) {
            final count = reads.update(
              key,
              (value) => value + 1,
              ifAbsent: () => 1,
            );
            switch (key) {
              case '2026-07':
                return Future.value(
                  month(discovery ? const [] : [julyId], key),
                );
              case '2026-06':
              case '2026-05':
                return Future.value(month(const [], key));
              case '2026-04':
                if (!discovery) return Future.value(month(const [], key));
                if (count == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(
                  month(repopulateCandidate ? [retryId] : const [], key),
                );
              case '2026-03':
                if (!discovery && count == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(
                  month(
                    !discovery && repopulateCandidate ? [retryId] : const [],
                    key,
                  ),
                );
              default:
                return Future.value(month([februaryId], key));
            }
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    if (!discovery) {
      callbacks.last();
      await pumpUpdates(tester);
    }

    expect(indexReads, 4);
    expect(reads[retryMonth], 1);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    expect(indexReads, 4);
    expect(reads[retryMonth], 2);
    if (repopulateCandidate) {
      expect(find.text('Rendered $retryMonth'), findsOneWidget);
      expect(find.text(retryId), findsOneWidget);
      if (!discovery) expect(reads['2026-02'], isNull);
    } else {
      expect(find.text('No photos in this month'), findsOneWidget);
      if (tryFreshOlder) {
        await tester.tap(find.text('Older'));
        await pumpUpdates(tester);
        expect(indexReads, discovery ? 5 : 4);
        expect(reads['2026-02'], 1);
        expect(find.text('Rendered 2026-02'), findsOneWidget);
        expect(find.text(februaryId), findsOneWidget);
      }
    }
  }

  Future<void> retryAfterRemovedJuneCase(
    WidgetTester tester, {
    required bool changeGeneration,
  }) async {
    final activeSession = await session(tester);
    var refreshGeneration = 1;
    var indexReads = 0;
    var julyReads = 0;
    var juneReads = 0;
    var mayReads = 0;
    const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          refreshGeneration: () => refreshGeneration,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 3) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(
              indexReads >= 4
                  ? ['2026-07', '2026-05']
                  : ['2026-07', '2026-06', '2026-05'],
            );
          },
          readMonth: (key) {
            switch (key) {
              case '2026-07':
                julyReads++;
                return Future.value(month(const [], key));
              case '2026-06':
                juneReads++;
                return Future.value(month(const [], key));
              default:
                mayReads++;
                return Future.value(month([mayId], key));
            }
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      ),
    );
    await pumpUpdates(tester);
    expect(indexReads, 3);
    expect(julyReads, 2);
    expect(juneReads, 1);
    expect(mayReads, 0);
    expect(find.text('Photos is unavailable'), findsOneWidget);

    if (changeGeneration) refreshGeneration++;
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(julyReads, 3);
    expect(juneReads, 1);
    expect(mayReads, 0);
    expect(find.text('No photos in this month'), findsOneWidget);
    expect(find.text('Older'), findsOneWidget);
    expect(find.text('Rendered 2026-05'), findsNothing);

    await tester.tap(find.text('Older'));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(mayReads, 1);
    expect(find.text('Rendered 2026-05'), findsOneWidget);
    expect(find.text(mayId), findsOneWidget);
  }

  Future<void> exhaustedFirstReadCase(
    WidgetTester tester, {
    required bool discovery,
    required bool olderAvailable,
  }) async {
    final activeSession = await session(tester);
    final heldMonth = Completer<PhotosTimelineBucketContents>();
    final reads = <String, int>{};
    final callbacks = <VoidCallback>[];
    var indexReads = 0;
    final finalMonth = discovery ? '2026-04' : '2026-03';
    final olderMonth = discovery ? '2026-03' : '2026-02';
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
    const februaryId =
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4db';
    final monthKeys = olderAvailable
        ? ['2026-07', '2026-06', '2026-05', '2026-04', '2026-03', '2026-02']
        : ['2026-07', '2026-06', '2026-05', '2026-04'];
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(monthKeys);
          },
          readMonth: (key) {
            reads.update(key, (value) => value + 1, ifAbsent: () => 1);
            if (key == finalMonth) return heldMonth.future;
            if (key == '2026-07') {
              return Future.value(month(discovery ? const [] : [julyId], key));
            }
            if (key == '2026-03') {
              return Future.value(month([marchId], key));
            }
            if (key == '2026-02') {
              return Future.value(month([februaryId], key));
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      ),
    );
    await pumpUpdates(tester);
    if (!discovery) {
      callbacks.last();
      await pumpUpdates(tester);
    }
    expect(indexReads, 4);
    expect(reads[finalMonth], 1);
    expect(find.text('Loading your library'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);

    heldMonth.complete(month(const [], finalMonth));
    await pumpUpdates(tester);
    expect(indexReads, 4);
    expect(reads[finalMonth], 1);
    expect(reads[olderMonth], isNull);
    expect(find.text('No photos in this month'), findsOneWidget);
    expect(find.text('Older'), olderAvailable ? findsOneWidget : findsNothing);

    if (olderAvailable) {
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads[olderMonth], 1);
      expect(find.text('Rendered $olderMonth'), findsOneWidget);
      expect(find.text(discovery ? marchId : februaryId), findsOneWidget);
    }
  }

  testWidgets(
    'photos_library_screen_loads_newest_server_ordered_granted_items',
    (tester) async {
      final activeSession = await session(tester);
      final ids = <String>[];
      final monthKeys = <String>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(['2026-07', '2026-06']),
            readMonth: (key) async => month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key),
            renderMonth: (context, key, items, loadOlder) {
              monthKeys.add(key);
              ids
                ..clear()
                ..addAll(items.map((item) => item.id));
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final id in ids) Text(id),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(monthKeys.last, '2026-07');
      expect(ids, [
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7',
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
      ]);
    },
  );

  testWidgets(
    'photos_library_screen_empty_month_with_neighbors_is_not_library_empty',
    (tester) async {
      final activeSession = await session(tester);
      var renderedKey = '';
      var renderedCount = -1;
      final readKeys = <String>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async => buckets(['2026-07', '2026-06']),
            readMonth: (key) async {
              readKeys.add(key);
              return month(const [], key);
            },
            renderMonth: (context, key, items, loadOlder) {
              renderedKey = key;
              renderedCount = items.length;
              return ListView(children: [Text('Month $key: ${items.length}')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(readKeys, contains('2026-06'));
      expect(find.text('Older'), findsNothing);
      expect(renderedKey, isEmpty);
      expect(renderedCount, -1);
    },
  );

  testWidgets('photos_library_screen_empty_requires_an_empty_index', (
    tester,
  ) async {
    final activeSession = await session(tester);
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async => buckets(const []),
          readMonth: (key) async => month([
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
          ], key),
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(find.text('No photos yet'), findsOneWidget);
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
        renderMonth: (_, key, items, _) => ListView(
          children: [
            Text('Month $key'),
            for (final item in items) Text(item.id),
          ],
        ),
      );
      await tester.pumpWidget(app(screenFor(0)));
      await pumpUpdates(tester);
      expect(find.text(assetId), findsOneWidget);

      await tester.pumpWidget(app(screenFor(1)));
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(find.text(assetId), findsNothing);
      expect(find.text('Retry'), findsNothing);

      await tester.pumpWidget(app(screenFor(2)));
      await pumpUpdates(tester);

      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(find.text(assetId), findsNothing);
      expect(find.text('Sign out'), findsNothing);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets('photos_library_retries_only_failed_request', (tester) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            monthReads++;
            if (monthReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Synthetic month outage',
                status: 503,
              );
            }
            return month([
              'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
            ], key);
          },
          renderMonth: (context, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
            ],
          ),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(find.text('Photos is unavailable'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await pumpUpdates(tester);

    expect(indexReads, 1);
    expect(monthReads, 2);
    expect(find.text('Rendered 2026-07'), findsOneWidget);
  });

  testWidgets('photos_library_screen_revalidates_month_not_found_once', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) async {
            monthReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Synthetic missing month',
              status: 404,
            );
          },
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(monthReads, 2);
    expect(find.text('Month no longer available'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
  });

  testWidgets('photos_library_screen_discards_results_after_session_loss', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final response = Completer<PhotosTimelineBucketList>();
    var active = true;
    var rendered = false;
    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          isSessionActive: (_) => active,
          readBuckets: () => response.future,
          readMonth: (key) async => month(const [], key),
          renderMonth: (_, _, _, _) {
            rendered = true;
            return const SizedBox.shrink();
          },
        ),
      ),
    );
    await tester.pump();
    active = false;
    response.complete(buckets(['2026-07']));
    await pumpUpdates(tester);

    expect(rendered, isFalse);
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
          renderMonth: (context, key, items, loadOlder) => ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
            ],
          ),
        ),
      ),
    );
    await tester.pump();
    generation++;
    staleIndex.complete(buckets(['2026-06']));
    await pumpUpdates(tester);

    expect(indexReads, 2);
    expect(find.text('Rendered 2026-06'), findsNothing);
    expect(find.text('Rendered 2026-07'), findsOneWidget);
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
            renderMonth: (_, key, items, _) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
              ],
            ),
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
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Rendered 2026-06'), findsNothing);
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
        renderMonth: (_, _, _, _) => const SizedBox.shrink(),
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
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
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
        renderMonth: (_, key, items, loadOlder) {
          callbacks.add(loadOlder);
          return ListView(
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          );
        },
      );
      await tester.pumpWidget(app(view()));
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Rendered 2026-06'), findsOneWidget);

      active = false;
      await tester.pumpWidget(app(view()));
      expect(find.text(juneId), findsNothing);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);

      active = true;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(indexReads, 2);
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      restoredIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);

      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text(julyId), findsNothing);

      final firstRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await tester.pump();
      final supersedingRefresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await pumpUpdates(tester);
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      supersededIndex.complete(buckets(['2026-07', '2026-06']));
      acceptedAfterSupersession.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      await firstRefresh;
      await supersedingRefresh;
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);

      final replacementSession = await session(tester);
      currentSession = replacementSession;
      await tester.pumpWidget(app(view()));
      await tester.pump();
      expect(find.text(juneId), findsNothing);
      expect(find.text('Loading your library'), findsOneWidget);
      replacementIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text(juneId), findsNothing);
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
        renderMonth: (_, key, _, _) => ListView(children: [Text(key)]),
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
    expect(find.text('2026-07'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_resume_clears_inactive_library_before_cooldown',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var active = true;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          isSessionActive: (_) => active,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Slow down',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text(julyId), findsOneWidget);
      expect(juneReads, 1);

      active = false;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(find.text(julyId), findsNothing);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      savedOlder();
      await pumpUpdates(tester);
      expect(juneReads, 1);
      expect(indexReads, 1);

      active = true;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(find.text('Loading your library'), findsOneWidget);
      expect(find.text('No photos yet'), findsNothing);
      expect(find.text(julyId), findsNothing);
      expect(indexReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_old_and_duplicate_older_callbacks_are_scoped',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      final juneBody = Completer<PhotosTimelineBucketContents>();
      final callbacks = <VoidCallback>[];
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads <= 2) {
                return buckets(['2026-07', '2026-06', '2026-05']);
              }
              throw const StubeProblem(
                type: 'urn:stube:problem:forbidden',
                title: 'No access to Photos',
                status: 403,
              );
            },
            readMonth: (key) {
              if (key == '2026-06') {
                juneReads++;
                return juneBody.future;
              }
              return Future.value(
                month([
                  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
                ], key),
              );
            },
            renderMonth: (_, key, _, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(children: [Text('Rendered $key')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final stale = callbacks.last;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshRequest: 1,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                return buckets(['2026-07', '2026-06', '2026-05']);
              }
              throw const StubeProblem(
                type: 'urn:stube:problem:forbidden',
                title: 'No access to Photos',
                status: 403,
              );
            },
            readMonth: (key) async => month(const [], key),
            renderMonth: (_, key, _, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(children: [Text('Rendered $key')]);
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      stale();
      await tester.pump();
      expect(juneReads, 0);

      final current = callbacks.last;
      current();
      current();
      await tester.pump();
      expect(juneReads, 1);
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshRequest: 2,
            readBuckets: () async => throw const StubeProblem(
              type: 'urn:stube:problem:forbidden',
              title: 'No access to Photos',
              status: 403,
            ),
            readMonth: (key) async => month(const [], key),
            renderMonth: (_, _, _, _) => const SizedBox.shrink(),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      juneBody.complete(month(const [], '2026-06'));
      await pumpUpdates(tester);
      expect(find.text('No access to Photos'), findsOneWidget);
      expect(find.text('Sign in again to view your library.'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_empty_revalidation_prunes_rows_and_keeps_neighbors_reachable',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var olderLoads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Future<void> start(WidgetTester tester, int refreshRequest) async {
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              refreshRequest: refreshRequest,
              readBuckets: () async {
                indexReads++;
                return buckets(['2026-07', '2026-06']);
              },
              readMonth: (key) async {
                if (key == '2026-07') {
                  julyReads++;
                  return month(julyReads == 1 ? [julyId] : const [], key);
                }
                olderLoads++;
                return month([juneId], key);
              },
              renderMonth: (_, key, items, loadOlder) => ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              ),
            ),
          ),
        );
        await pumpUpdates(tester);
      }

      await start(tester, 0);
      expect(find.text(julyId), findsOneWidget);
      await start(tester, 1);
      expect(indexReads, 2);
      expect(find.text(julyId), findsNothing);
      expect(find.text('No photos yet'), findsNothing);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Older'), findsOneWidget);
      expect(olderLoads, 0);
    },
  );

  testWidgets('photos_library_screen_empty_success_revalidates_index_once', (
    tester,
  ) async {
    final activeSession = await session(tester);
    final cases = <(String, List<String>, List<String>, String)>[
      (
        'newest month removed',
        ['2026-07', '2026-06'],
        ['2026-06'],
        'Rendered 2026-06',
      ),
      ('all months removed', ['2026-07'], [], 'No photos yet'),
      (
        'index unchanged',
        ['2026-07', '2026-06'],
        ['2026-07', '2026-06'],
        'Rendered 2026-06',
      ),
      (
        'sole empty bucket',
        ['2026-07'],
        ['2026-07'],
        'No photos in this month',
      ),
    ];
    for (final (label, initialKeys, refreshedKeys, expected) in cases) {
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(indexReads == 1 ? initialKeys : refreshedKeys);
            },
            readMonth: (key) async {
              if (key == '2026-07') {
                julyReads++;
                return month(const [], key);
              }
              juneReads++;
              return month([
                'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
              ], key);
            },
            renderMonth: (_, key, _, _) =>
                ListView(children: [Text('Rendered $key')]),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 2, reason: label);
      expect(find.text(expected), findsOneWidget, reason: label);
      if (label == 'index unchanged') {
        expect(julyReads, 2, reason: label);
        expect(juneReads, 1, reason: label);
      } else if (label == 'sole empty bucket') {
        expect(find.text('Older'), findsNothing, reason: label);
        expect(
          find.textContaining('Browse older'),
          findsNothing,
          reason: label,
        );
      }
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets(
    'photos_library_screen_discovery_404_replacement_skips_only_rechecked_empty_months',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : ['2026-06', '2026-05'],
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                throw const StubeProblem(
                  type: 'urn:stube:problem:not-found',
                  title: 'Month missing',
                  status: 404,
                );
              }
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);

      expect(indexReads, 3);
      expect(julyReads, 1);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_empty_retry_keeps_bounded_advance_intent',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month(const [], key));
              }
              juneReads++;
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(julyReads, 2);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_retry_obeys_exhausted_empty_budget',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: true,
      repopulateCandidate: false,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_older_retry_obeys_exhausted_empty_budget_and_allows_fresh_action',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: false,
      repopulateCandidate: false,
      tryFreshOlder: true,
    ),
  );

  testWidgets(
    'photos_library_screen_discovery_retry_keeps_repopulated_exhausted_month',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: true,
      repopulateCandidate: true,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_exhausted_month',
    (tester) => exhaustedTraversalRetryCase(
      tester,
      discovery: false,
      repopulateCandidate: true,
      tryFreshOlder: false,
    ),
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_retry_renders_after_body_settles',
    (tester) async {
      final activeSession = await session(tester);
      final heldApril = Completer<PhotosTimelineBucketContents>();
      final reads = <String, int>{};
      var indexReads = 0;
      const marchId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4da';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
              ]);
            },
            readMonth: (key) {
              final count = reads.update(
                key,
                (value) => value + 1,
                ifAbsent: () => 1,
              );
              switch (key) {
                case '2026-07':
                case '2026-06':
                case '2026-05':
                  return Future.value(month(const [], key));
                case '2026-04':
                  if (count == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:unavailable',
                      title: 'Month unavailable',
                      status: 503,
                    );
                  }
                  return heldApril.future;
                default:
                  return Future.value(month([marchId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 1);
      expect(find.text('Retry'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(find.text('Loading your library'), findsOneWidget);
      expect(reads['2026-04'], 2);

      heldApril.complete(month(const [], '2026-04'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Older'), findsOneWidget);

      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-03'], 1);
      expect(find.text('Rendered 2026-03'), findsOneWidget);
      expect(find.text(marchId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_first_read_renders_after_body_settles',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: true, olderAvailable: true),
  );

  testWidgets(
    'photos_library_screen_manual_exhausted_empty_first_read_renders_after_body_settles',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: false, olderAvailable: true),
  );

  testWidgets(
    'photos_library_screen_exhausted_empty_last_month_renders_without_older',
    (tester) =>
        exhaustedFirstReadCase(tester, discovery: true, olderAvailable: false),
  );

  testWidgets(
    'photos_library_screen_duplicate_retry_uses_the_rendered_month_intent',
    (tester) async {
      final activeSession = await session(tester);
      final heldApril = Completer<PhotosTimelineBucketContents>();
      final reads = <String, int>{};
      var indexReads = 0;
      const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4dc';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
              ]);
            },
            readMonth: (key) {
              final count = reads.update(
                key,
                (value) => value + 1,
                ifAbsent: () => 1,
              );
              switch (key) {
                case '2026-07':
                case '2026-06':
                case '2026-05':
                  return Future.value(month(const [], key));
                case '2026-04':
                  if (count == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:unavailable',
                      title: 'Month unavailable',
                      status: 503,
                    );
                  }
                  if (count == 2) return heldApril.future;
                  return Future.value(month([aprilId], key));
                default:
                  return Future.value(month(const [], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 1);

      final retry = tester
          .widget<PhotosLibraryStatusView>(find.byType(PhotosLibraryStatusView))
          .onRetry!;
      retry();
      retry();
      await tester.pump();
      expect(find.text('Loading your library'), findsOneWidget);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);

      heldApril.complete(month([aprilId], '2026-04'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(reads['2026-04'], 2);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);

      final refresh = tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh;
      final refreshFuture = refresh();
      await pumpUpdates(tester);
      await refreshFuture;
      expect(indexReads, 5);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_saved_retry_callback_after_unmount_is_ignored',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      final now = DateTime.utc(2026, 12, 15, 12);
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
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);
      expect(indexReads, 1);
      expect(julyReads, 1);
      expect(juneReads, 1);
      final savedRetry = tester
          .widget<PhotosLibraryStatusView>(find.byType(PhotosLibraryStatusView))
          .onRetry!;

      await tester.pumpWidget(const MaterialApp(home: SizedBox.shrink()));
      savedRetry();
      expect(indexReads, 1);
      expect(julyReads, 1);
      expect(juneReads, 1);
      // Widget-test teardown also fails if the saved callback leaves a timer.
    },
  );

  testWidgets(
    'photos_library_screen_discovery_retry_drops_visited_months_when_june_disappears',
    (tester) => retryAfterRemovedJuneCase(tester, changeGeneration: false),
  );

  testWidgets(
    'photos_library_screen_discovery_generation_change_drops_visited_months_before_retry',
    (tester) => retryAfterRemovedJuneCase(tester, changeGeneration: true),
  );

  testWidgets(
    'photos_library_screen_older_generation_change_cannot_rebind_404_retry',
    (tester) async {
      final activeSession = await session(tester);
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:not-found',
                    title: 'Month missing',
                    status: 404,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);

      refreshGeneration++;
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Rendered 2026-05'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_external_refresh_retires_stale_empty_traversal',
    (tester) async {
      final activeSession = await session(tester);
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Month unavailable',
                    status: 503,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      refreshGeneration++;
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 2);
      expect(find.text('Retry'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('No photos in this month'), findsOneWidget);
      expect(find.text('Rendered 2026-05'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_older_recheck_404_recovers_empty_candidate_then_advances',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 2) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:not-found',
                    title: 'Month missing',
                    status: 404,
                  );
                }
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);

      expect(indexReads, 4);
      expect(juneReads, 4);
      expect(mayReads, 1);
      expect(find.text('Retry'), findsNothing);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_resumes_after_index_unavailable',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_after_recheck_body_failure_stays_or_advances',
    (tester) async {
      await retryAfterOlderRecheckFailure(tester, repopulateJuneOnRetry: false);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_recheck_month',
    (tester) async {
      await retryAfterOlderRecheckFailure(tester, repopulateJuneOnRetry: true);
    },
  );

  testWidgets(
    'photos_library_screen_duplicate_older_callbacks_share_one_held_candidate',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      final juneRead = Completer<PhotosTimelineBucketContents>();
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return juneReads == 1
                    ? juneRead.future
                    : Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final older = callbacks.last;
      older();
      older();
      await tester.pump();
      expect(juneReads, 1);

      juneRead.complete(month(const [], '2026-06'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_older_retry_of_empty_may_advances_with_same_budget',
    (tester) =>
        retryAfterOlderCandidateFailure(tester, repopulateMayOnRetry: false),
  );

  testWidgets(
    'photos_library_screen_older_retry_keeps_repopulated_may_candidate',
    (tester) =>
        retryAfterOlderCandidateFailure(tester, repopulateMayOnRetry: true),
  );

  testWidgets(
    'photos_library_screen_unauthenticated_older_recheck_clears_continuation',
    (tester) async {
      final activeSession = await session(tester);
      const accountIsActive = true;
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            isSessionActive: (_) => accountIsActive,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unauthenticated',
                  title: 'Sign in required',
                  status: 401,
                );
              }
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month(const [], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final staleOlder = callbacks.last;
      expect(find.text(julyId), findsOneWidget);
      staleOlder();
      await pumpUpdates(tester);
      expect(accountIsActive, isTrue);
      expect(find.text('Sign in again to view your library.'), findsOneWidget);
      expect(find.text(julyId), findsNothing);
      expect(mayReads, 0);

      staleOlder();
      await pumpUpdates(tester);
      expect(accountIsActive, isTrue);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(mayReads, 0);
    },
  );

  testWidgets(
    'photos_library_screen_discovery_and_fresh_older_each_get_own_empty_month_budget',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      var aprilReads = 0;
      var marchReads = 0;
      var februaryReads = 0;
      var januaryReads = 0;
      final callbacks = <VoidCallback>[];
      const aprilId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
      const januaryId =
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d9';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets([
                '2026-07',
                '2026-06',
                '2026-05',
                '2026-04',
                '2026-03',
                '2026-02',
                '2026-01',
              ]);
            },
            readMonth: (key) {
              switch (key) {
                case '2026-07':
                  julyReads++;
                  return Future.value(month(const [], key));
                case '2026-06':
                  juneReads++;
                  return Future.value(month(const [], key));
                case '2026-05':
                  mayReads++;
                  return Future.value(month(const [], key));
                case '2026-04':
                  aprilReads++;
                  return Future.value(month([aprilId], key));
                case '2026-03':
                  marchReads++;
                  return Future.value(month(const [], key));
                case '2026-02':
                  februaryReads++;
                  return Future.value(month(const [], key));
                default:
                  januaryReads++;
                  return Future.value(month([januaryId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(julyReads, 2);
      expect(juneReads, 2);
      expect(mayReads, 2);
      expect(aprilReads, 1);
      expect(find.text('Rendered 2026-04'), findsOneWidget);
      expect(find.text(aprilId), findsOneWidget);

      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 6);
      expect(marchReads, 2);
      expect(februaryReads, 2);
      expect(januaryReads, 1);
      expect(find.text('Rendered 2026-01'), findsOneWidget);
      expect(find.text(januaryId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_empty_recheck_falls_back_when_month_is_removed',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => DateTime.utc(2026, 12, 15, 12),
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : ['2026-07', '2026-05'],
              );
            },
            readMonth: (key) {
              switch (key) {
                case '2026-07':
                  julyReads++;
                  return Future.value(month([julyId], key));
                case '2026-06':
                  juneReads++;
                  if (juneReads == 1) {
                    throw const StubeProblem(
                      type: 'urn:stube:problem:rate-limited',
                      title: 'Month cooldown',
                      status: 429,
                      retryAfter: Duration(seconds: 30),
                    );
                  }
                  return Future.value(month(const [], key));
                default:
                  mayReads++;
                  return Future.value(month([mayId], key));
              }
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => DateTime.utc(2026, 12, 15, 12, 0, 31),
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                return Future.value(month(const [], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                ],
              );
            },
          ),
        ),
      );
      callbacks.last();
      await pumpUpdates(tester);

      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(julyReads, 2);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  testWidgets('photos_library_screen_missing_month_revalidation_is_bounded', (
    tester,
  ) async {
    final activeSession = await session(tester);
    for (final removed in [false, true]) {
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1 || !removed
                    ? ['2026-07', '2026-06']
                    : ['2026-07', '2026-05'],
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              juneReads++;
              throw const StubeProblem(
                type: 'urn:stube:problem:not-found',
                title: 'Month missing',
                status: 404,
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);

      expect(indexReads, 2, reason: 'removed=$removed');
      expect(juneReads, removed ? 1 : 2, reason: 'removed=$removed');
      if (removed) {
        expect(find.text('Rendered 2026-07'), findsOneWidget);
        expect(find.text('Photos is unavailable'), findsNothing);
      } else {
        expect(find.text('Month no longer available'), findsOneWidget);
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
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              if (indexReads == 2) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:unavailable',
                  title: 'Index unavailable',
                  status: 503,
                );
              }
              return buckets(['2026-07', '2026-06']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:not-found',
                  title: 'Month missing',
                  status: 404,
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(
        indexReads,
        3,
        reason: 'one initial, one failed refresh and one retry',
      );
      expect(juneReads, 2);
      expect(find.text('Photos is unavailable'), findsNothing);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_index_continuation_is_discarded_on_session_replace',
    (tester) async {
      final oldSession = await session(tester);
      final newSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view(AccountSession activeSession) => app(
        screen(
          session: activeSession,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 2) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Month missing',
              status: 404,
            );
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      );

      await tester.pumpWidget(view(oldSession));
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.pumpWidget(view(newSession));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_navigation_return_discards_settled_index_retry',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      var juneReads = 0;
      var refreshRequest = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          refreshRequest: refreshRequest,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 2) {
              throw const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                title: 'Index unavailable',
                status: 503,
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            throw const StubeProblem(
              type: 'urn:stube:problem:not-found',
              title: 'Month missing',
              status: 404,
            );
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      );

      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text('Photos is unavailable'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_navigation_refresh_discards_deferred_older_during_and_after_cooldown',
    (tester) async {
      final activeSession = await session(tester);
      for (final refreshAfterDeadline in [false, true]) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var refreshRequest = 0;
        var indexReads = 0;
        var julyReads = 0;
        var juneReads = 0;
        final callbacks = <VoidCallback>[];
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        Widget view() => app(
          screen(
            session: activeSession,
            now: () => now,
            refreshRequest: refreshRequest,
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
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        );
        await tester.pumpWidget(view());
        await pumpUpdates(tester);
        callbacks.last();
        await pumpUpdates(tester);
        callbacks.last(); // Queue Older while June is rate limited.
        await pumpUpdates(tester);
        expect(indexReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(juneReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');

        if (refreshAfterDeadline) {
          now = now.add(const Duration(seconds: 31));
        }
        refreshRequest++;
        await tester.pumpWidget(view());
        if (!refreshAfterDeadline) {
          expect(indexReads, 1, reason: 'during cooldown');
          now = now.add(const Duration(seconds: 31));
          await tester.pump(const Duration(seconds: 31));
        }
        await pumpUpdates(tester);

        expect(indexReads, 2, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(julyReads, 2, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(juneReads, 1, reason: 'afterDeadline=$refreshAfterDeadline');
        expect(find.text('Rendered 2026-07'), findsOneWidget);
        expect(find.text(julyId), findsOneWidget);
        expect(find.text(juneId), findsNothing);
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
      var julyReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            refreshGeneration: () => refreshGeneration,
            readBuckets: () {
              indexReads++;
              if (indexReads == 2) {
                return Future.error(
                  const StubeProblem(
                    type: 'urn:stube:problem:unavailable',
                    title: 'Index unavailable',
                    status: 503,
                  ),
                );
              }
              if (indexReads == 3) return heldRetryIndex.future;
              return Future.value(buckets(['2026-07', '2026-06']));
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              juneReads++;
              throw const StubeProblem(
                type: 'urn:stube:problem:not-found',
                title: 'Month missing',
                status: 404,
              );
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      refreshGeneration++;
      heldRetryIndex.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);

      expect(indexReads, 4);
      expect(juneReads, 1);
      expect(julyReads, 2);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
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
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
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
    expect(find.text('No photos in this month'), findsNothing);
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
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
        ),
      ),
    );
    await pumpUpdates(tester);
    final scroll = find.byType(CustomScrollView);
    final pullStart = tester.getTopLeft(scroll) + const Offset(12, 12);
    now = now.add(const Duration(seconds: 31));
    await tester.dragFrom(pullStart, const Offset(0, 400));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    await pumpUpdates(tester);
    expect(indexReads, 2);
    expect(find.text('No photos yet'), findsOneWidget);
  });

  testWidgets(
    'photos_library_screen_older_month_rate_limit_retries_same_month_after_deadline',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var julyReads = 0;
      var juneReads = 0;
      final juneRetry = Completer<PhotosTimelineBucketContents>();
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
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
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Slow down',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return juneRetry.future;
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(julyReads, 1);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);
      expect(find.text('Retry'), findsOneWidget);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(juneReads, 2);
      expect(find.text(julyId), findsOneWidget);

      juneRetry.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect(juneReads, 2);
      expect(find.text(julyId), findsNothing);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_retry_revalidates_before_retrying_retained_month',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      savedOlder();
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_incoming_refresh_joins_deferred_month_retry',
    (tester) async {
      final activeSession = await session(tester);
      final initialNow = DateTime.utc(2026, 12, 15, 12);
      var now = initialNow;
      var indexReads = 0;
      var juneReads = 0;
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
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
                return Future.value(month([julyId], key));
              }
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month([juneId], key));
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = initialNow.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Retry'), findsOneWidget);
      now = initialNow.add(const Duration(seconds: 29));
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = initialNow.add(const Duration(seconds: 31));
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
    },
  );

  testWidgets(
    'photos_library_screen_retry_claims_deferred_refresh_before_timer',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) return buckets(['2026-07', '2026-06']);
            if (indexReads == 2) return buckets(['2026-07']);
            if (indexReads == 3) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Index cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month(const [], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);

      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(juneReads, 1);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      // Queue index revalidation and the source month, but leave the fake
      // timer pending while wall-clock time reaches its deadline.
      savedOlder();
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Retry'), findsOneWidget);
      await tester.tap(find.text('Retry'));
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);

      // A later cooldown gets only its own index intent; the consumed older
      // target cannot trigger June when the index is restored.
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 3);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect(indexReads, 4);
      expect(juneReads, 1);
      expect(find.text(julyId), findsOneWidget);
    },
  );

  Future<void> olderSuccessAfterCooldown(
    WidgetTester tester, {
    required bool useSavedCallback,
  }) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var indexReads = 0;
    var juneReads = 0;
    final callbacks = <VoidCallback>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    Widget view() => app(
      screen(
        session: activeSession,
        now: () => now,
        readBuckets: () async {
          indexReads++;
          return buckets(['2026-07', '2026-06']);
        },
        readMonth: (key) {
          if (key == '2026-07') {
            return Future.value(month([julyId], key));
          }
          juneReads++;
          if (juneReads == 1) {
            throw const StubeProblem(
              type: 'urn:stube:problem:rate-limited',
              title: 'Month cooldown',
              status: 429,
              retryAfter: Duration(seconds: 30),
            );
          }
          return Future.value(month([juneId], key));
        },
        renderMonth: (_, key, items, loadOlder) {
          callbacks.add(loadOlder);
          return ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          );
        },
      ),
    );
    await tester.pumpWidget(view());
    await pumpUpdates(tester);
    final savedOlder = callbacks.last;
    savedOlder();
    await pumpUpdates(tester);
    expect(juneReads, 1);
    expect(find.text('Retry in 30 s'), findsOneWidget);

    now = now.add(const Duration(seconds: 31));
    await tester.pumpWidget(view());
    final older = useSavedCallback ? savedOlder : callbacks.last;
    older();
    await pumpUpdates(tester);
    expect(indexReads, 1);
    expect(juneReads, 2);
    expect(find.text(julyId), findsNothing);
    expect(find.text(juneId), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Retry in 30 s'), findsNothing);
  }

  testWidgets(
    'photos_library_screen_deferred_index_continuation_keeps_its_generation',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshRequest = 0;
      var indexReads = 0;
      var juneReads = 0;
      final indexA = Completer<PhotosTimelineBucketList>();
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          refreshRequest: refreshRequest,
          readBuckets: () {
            indexReads++;
            if (indexReads == 1) {
              return Future.value(buckets(['2026-07', '2026-06']));
            }
            if (indexReads == 2) return indexA.future;
            return Future.value(buckets(['2026-07', '2026-06']));
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      expect(indexReads, 2);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 3);
      indexA.complete(buckets(['2026-07', '2026-06']));
      await pumpUpdates(tester);
      expect(indexReads, 3);
      expect(juneReads, 1);
      expect(find.text('Rendered 2026-07'), findsOneWidget);
      expect(find.text(julyId), findsOneWidget);
      expect(find.text(juneId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_incoming_older_joins_deferred_refresh_only',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return Future.value(month([juneId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await pumpUpdates(tester);
      expect(indexReads, 1);
      expect(juneReads, 1);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      await tester.pump(const Duration(seconds: 1));
      callbacks.last();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 2);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_saved_older_success_clears_expired_retry_status',
    (tester) => olderSuccessAfterCooldown(tester, useSavedCallback: true),
  );

  testWidgets(
    'photos_library_screen_live_older_success_clears_expired_retry_status',
    (tester) => olderSuccessAfterCooldown(tester, useSavedCallback: false),
  );

  testWidgets(
    'photos_library_screen_empty_retried_older_month_revalidates_to_may',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          readBuckets: () async {
            indexReads++;
            return buckets(['2026-07', '2026-06', '2026-05']);
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            if (key == '2026-06') {
              juneReads++;
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return Future.value(month(const [], key));
            }
            mayReads++;
            return Future.value(month([mayId], key));
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      final savedOlder = callbacks.last;
      savedOlder();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      savedOlder();
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 1);
      expect(find.text('Rendered 2026-05'), findsOneWidget);
      expect(find.text(mayId), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      expect(find.text('Retry in 30 s'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_empty_retried_older_month_stays_when_recheck_populates_it',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var indexReads = 0;
      var juneReads = 0;
      var mayReads = 0;
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') {
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:rate-limited',
                    title: 'Month cooldown',
                    status: 429,
                    retryAfter: Duration(seconds: 30),
                  );
                }
                return Future.value(
                  month(juneReads == 2 ? const [] : [juneId], key),
                );
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      await pumpUpdates(tester);
      final older = callbacks.last;
      older();
      await pumpUpdates(tester);
      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) {
              if (key == '2026-07') return Future.value(month([julyId], key));
              if (key == '2026-06') {
                juneReads++;
                return Future.value(
                  month(juneReads == 2 ? const [] : [juneId], key),
                );
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        ),
      );
      older();
      await pumpUpdates(tester);

      expect(indexReads, 2);
      expect(juneReads, 3);
      expect(mayReads, 0);
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
      expect(find.text(mayId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_pull_refresh_restores_selected_month_only_if_indexed',
    (tester) async {
      final activeSession = await session(tester);
      for (final keepJune in [true, false]) {
        var indexReads = 0;
        var juneReads = 0;
        var julyReads = 0;
        var mayReads = 0;
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
        await tester.pumpWidget(
          app(
            screen(
              session: activeSession,
              readBuckets: () async {
                indexReads++;
                return buckets(
                  indexReads == 1 || keepJune
                      ? ['2026-07', '2026-06', '2026-05']
                      : ['2026-07', '2026-05'],
                );
              },
              readMonth: (key) {
                if (key == '2026-07') {
                  julyReads++;
                  return Future.value(month([julyId], key));
                }
                if (key == '2026-06') {
                  juneReads++;
                  return Future.value(
                    month(juneReads == 1 ? [juneId] : const [], key),
                  );
                }
                mayReads++;
                return Future.value(month([mayId], key));
              },
              renderMonth: (_, key, items, loadOlder) => ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              ),
            ),
          ),
        );
        await pumpUpdates(tester);
        await tester.tap(find.text('Older'));
        await pumpUpdates(tester);
        expect(find.text('Rendered 2026-06'), findsOneWidget);

        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await refresh;
        await pumpUpdates(tester);
        expect(indexReads, 2, reason: 'keepJune=$keepJune');
        if (keepJune) {
          expect(juneReads, 2);
          expect(find.text('No photos in this month'), findsOneWidget);
          expect(find.text('Older'), findsOneWidget);
          expect(find.text(julyId), findsNothing);
        } else {
          expect(juneReads, 1);
          expect(julyReads, 2);
          expect(mayReads, 0);
          expect(find.text('Rendered 2026-07'), findsOneWidget);
          expect(find.text(julyId), findsOneWidget);
          expect(find.text(juneId), findsNothing);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_older_success_does_not_clear_newer_status',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshRequest = 0;
      var indexReads = 0;
      var juneReads = 0;
      final juneResponse = Completer<PhotosTimelineBucketContents>();
      final callbacks = <VoidCallback>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
      Widget view() => app(
        screen(
          session: activeSession,
          now: () => now,
          refreshRequest: refreshRequest,
          readBuckets: () async {
            indexReads++;
            if (indexReads == 1) return buckets(['2026-07', '2026-06']);
            throw const StubeProblem(
              type: 'urn:stube:problem:unavailable',
              title: 'Newer index failure',
              status: 503,
            );
          },
          readMonth: (key) {
            if (key == '2026-07') {
              return Future.value(month([julyId], key));
            }
            juneReads++;
            if (juneReads == 1) {
              throw const StubeProblem(
                type: 'urn:stube:problem:rate-limited',
                title: 'Month cooldown',
                status: 429,
                retryAfter: Duration(seconds: 30),
              );
            }
            return juneResponse.future;
          },
          renderMonth: (_, key, items, loadOlder) {
            callbacks.add(loadOlder);
            return ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            );
          },
        ),
      );
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      callbacks.last();
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pumpWidget(view());
      callbacks.last();
      await pumpUpdates(tester);
      expect(juneReads, 2);

      refreshRequest++;
      await tester.pumpWidget(view());
      await pumpUpdates(tester);
      expect(indexReads, 2);
      expect(find.text('Photos is unavailable'), findsOneWidget);

      juneResponse.complete(month([juneId], '2026-06'));
      await pumpUpdates(tester);
      expect(find.text('Photos is unavailable'), findsOneWidget);
      expect(find.text(juneId), findsNothing);
    },
  );

  testWidgets(
    'photos_library_screen_cooldown_defers_older_navigation_to_fresh_index',
    (tester) async {
      final activeSession = await session(tester);
      final cases = <(String, List<String>, String?)>[
        ('same target', ['2026-07', '2026-06'], '2026-06'),
        ('replacement target', ['2026-07', '2026-05'], '2026-05'),
        ('target removed', ['2026-07'], null),
      ];
      for (final (label, refreshedKeys, expectedMonth) in cases) {
        var now = DateTime.utc(2026, 12, 15, 12);
        var indexReads = 0;
        var julyReads = 0;
        var juneReads = 0;
        var mayReads = 0;
        final callbacks = <VoidCallback>[];
        const julyId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
        const juneId =
            'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
        const mayId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
        Widget view() => app(
          screen(
            session: activeSession,
            now: () => now,
            readBuckets: () async {
              indexReads++;
              return buckets(
                indexReads == 1
                    ? ['2026-07', '2026-06', '2026-05']
                    : refreshedKeys,
              );
            },
            readMonth: (key) {
              if (key == '2026-07') {
                julyReads++;
                return Future.value(month([julyId], key));
              }
              if (key == '2026-06') {
                juneReads++;
                if (juneReads == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:rate-limited',
                    title: 'Slow down',
                    status: 429,
                    retryAfter: Duration(seconds: 30),
                  );
                }
                return Future.value(month([juneId], key));
              }
              mayReads++;
              return Future.value(month([mayId], key));
            },
            renderMonth: (_, key, items, loadOlder) {
              callbacks.add(loadOlder);
              return ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text('Rendered $key'),
                  for (final item in items) Text(item.id),
                  TextButton(onPressed: loadOlder, child: const Text('Older')),
                ],
              );
            },
          ),
        );
        await tester.pumpWidget(view());
        await pumpUpdates(tester);
        final savedOlder = callbacks.last;
        savedOlder();
        await pumpUpdates(tester);
        expect(juneReads, 1, reason: label);
        expect(find.text(julyId), findsOneWidget, reason: label);
        expect(find.text('Retry in 30 s'), findsOneWidget, reason: label);

        callbacks.last();
        final refresh = tester
            .widget<RefreshIndicator>(find.byType(RefreshIndicator))
            .onRefresh();
        await tester.pump();
        expect(indexReads, 1, reason: label);
        expect(juneReads, 1, reason: label);

        now = now.add(const Duration(seconds: 31));
        await tester.pump(const Duration(seconds: 31));
        await pumpUpdates(tester);
        await refresh;
        expect(indexReads, 2, reason: label);
        expect(julyReads, 2, reason: label);
        switch (expectedMonth) {
          case '2026-06':
            expect(juneReads, 2, reason: label);
            expect(find.text(juneId), findsOneWidget, reason: label);
          case '2026-05':
            expect(juneReads, 1, reason: label);
            expect(mayReads, 1, reason: label);
            expect(find.text(mayId), findsOneWidget, reason: label);
          case null:
            expect(juneReads, 1, reason: label);
            expect(mayReads, 0, reason: label);
            expect(find.text(julyId), findsOneWidget, reason: label);
        }
        await tester.pumpWidget(const SizedBox.shrink());
      }
    },
  );

  testWidgets(
    'photos_library_screen_loaded_short_month_supports_pull_to_refresh',
    (tester) async {
      final activeSession = await session(tester);
      var indexReads = 0;
      const assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            readBuckets: () async {
              indexReads++;
              return buckets(['2026-07']);
            },
            readMonth: (key) async => month([assetId], key),
            renderMonth: (_, key, items, _) => ListView(
              // Short loaded months need this for RefreshIndicator overscroll.
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      expect(find.text(assetId), findsOneWidget);
      final scroll = find.byType(ListView);
      final start = tester.getTopLeft(scroll) + const Offset(12, 12);
      await tester.dragFrom(start, const Offset(0, 400));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await pumpUpdates(tester);
      expect(indexReads, 2);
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
    expect(find.byType(PhotosLibraryMonthGrid), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);

    final scrollable = find.descendant(
      of: find.byType(PhotosLibraryMonthGrid),
      matching: find.byType(Scrollable),
    );
    final position = tester.state<ScrollableState>(scrollable.first).position;
    expect(position.maxScrollExtent, 0);
    await tester.drag(scrollable.first, const Offset(0, 180));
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
          renderMonth: (_, _, _, _) => const SizedBox.shrink(),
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
    'photos_library_pull_during_older_retry_keeps_source_until_deadline_recheck',
    (tester) async {
      final activeSession = await session(tester);
      var now = DateTime.utc(2026, 12, 15, 12);
      var refreshGeneration = 1;
      var indexReads = 0;
      var juneReads = 0;
      final order = <String>[];
      const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';

      await tester.pumpWidget(
        app(
          screen(
            session: activeSession,
            now: () => now,
            refreshGeneration: () => refreshGeneration,
            onRefreshStarted: () => refreshGeneration++,
            readBuckets: () async {
              indexReads++;
              order.add('index:$indexReads');
              return buckets(['2026-07', '2026-06', '2026-05']);
            },
            readMonth: (key) async {
              if (key == '2026-07') return month([julyId], key);
              if (key == '2026-06') {
                juneReads++;
                order.add('june:$juneReads');
                if (juneReads == 1) {
                  throw const StubeProblem(
                    type: 'urn:stube:problem:rate-limited',
                    title: 'Month cooldown',
                    status: 429,
                    retryAfter: Duration(seconds: 30),
                  );
                }
                return month([juneId], key);
              }
              return month(const [], key);
            },
            renderMonth: (_, key, items, loadOlder) => ListView(
              physics: const AlwaysScrollableScrollPhysics(),
              children: [
                Text('Rendered $key'),
                for (final item in items) Text(item.id),
                TextButton(onPressed: loadOlder, child: const Text('Older')),
              ],
            ),
          ),
        ),
      );
      await pumpUpdates(tester);
      await tester.tap(find.text('Older'));
      await pumpUpdates(tester);
      expect(find.text('Retry in 30 s'), findsOneWidget);
      expect((indexReads, juneReads), (1, 1));

      final scroll = find.byType(Scrollable).first;
      await tester.dragFrom(
        tester.getTopLeft(scroll) + const Offset(12, 12),
        const Offset(0, 360),
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (1, 1), reason: 'no early retry');
      expect(find.text('Retry in 30 s'), findsOneWidget);

      now = now.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 31));
      await pumpUpdates(tester);
      expect((indexReads, juneReads), (2, 2));
      expect(order.indexOf('index:2'), lessThan(order.indexOf('june:2')));
      expect(find.text('Rendered 2026-06'), findsOneWidget);
      expect(find.text(juneId), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('photos_library_pull_after_queued_older_retry_keeps_the_target', (
    tester,
  ) async {
    final activeSession = await session(tester);
    var now = DateTime.utc(2026, 12, 15, 12);
    var refreshGeneration = 1;
    var indexReads = 0;
    var juneReads = 0;
    final order = <String>[];
    const julyId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const juneId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';

    await tester.pumpWidget(
      app(
        screen(
          session: activeSession,
          now: () => now,
          refreshGeneration: () => refreshGeneration,
          onRefreshStarted: () => refreshGeneration++,
          readBuckets: () async {
            indexReads++;
            order.add('index:$indexReads');
            return buckets(['2026-07', '2026-06', '2026-05']);
          },
          readMonth: (key) async {
            if (key == '2026-07') return month([julyId], key);
            if (key == '2026-06') {
              juneReads++;
              order.add('june:$juneReads');
              if (juneReads == 1) {
                throw const StubeProblem(
                  type: 'urn:stube:problem:rate-limited',
                  title: 'Month cooldown',
                  status: 429,
                  retryAfter: Duration(seconds: 30),
                );
              }
              return month([juneId], key);
            }
            return month(const [], key);
          },
          renderMonth: (_, key, items, loadOlder) => ListView(
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              Text('Rendered $key'),
              for (final item in items) Text(item.id),
              TextButton(onPressed: loadOlder, child: const Text('Older')),
            ],
          ),
        ),
      ),
    );
    await pumpUpdates(tester);
    await tester.tap(find.text('Older'));
    await pumpUpdates(tester);
    expect(find.text('Retry in 30 s'), findsOneWidget);
    expect((indexReads, juneReads), (1, 1));
    await tester.tap(find.text('Retry in 30 s'));
    await tester.pump();
    expect((indexReads, juneReads), (1, 1), reason: 'queued, not early');

    final generationBeforePull = refreshGeneration;
    final scroll = find.byType(Scrollable).first;
    await tester.dragFrom(
      tester.getTopLeft(scroll) + const Offset(12, 12),
      const Offset(0, 360),
    );
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await pumpUpdates(tester);
    expect((indexReads, juneReads), (1, 1), reason: 'no early retry');
    expect(find.text('Retry in 30 s'), findsOneWidget);
    expect(
      refreshGeneration,
      generationBeforePull,
      reason: 'a pull inside the cooldown invalidates nothing',
    );
    expect(find.text('Rendered 2026-07'), findsOneWidget);
    expect(find.text(julyId), findsOneWidget);

    now = now.add(const Duration(seconds: 10));
    await tester.pump(const Duration(seconds: 10));
    await pumpUpdates(tester);
    expect((indexReads, juneReads), (1, 1), reason: 'still cooling down');
    expect(find.text('Rendered 2026-07'), findsOneWidget);
    expect(find.text(julyId), findsOneWidget);

    now = now.add(const Duration(seconds: 21));
    await tester.pump(const Duration(seconds: 21));
    await pumpUpdates(tester);
    expect((indexReads, juneReads), (2, 2));
    expect(order.indexOf('index:2'), lessThan(order.indexOf('june:2')));
    expect(find.text('Rendered 2026-06'), findsOneWidget);
    expect(find.text(juneId), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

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
              renderMonth: (_, _, _, _) => const SizedBox.shrink(),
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
          ('Fri 10 Apr', 'Friday, 10 April 2026'),
          ('Thu 9 Apr', 'Thursday, 9 April 2026'),
          ('Wed 8 Apr', 'Wednesday, 8 April 2026'),
        ],
      ),
      (
        const Locale('fr', 'FR'),
        'avril 2026',
        [
          ('ven. 10 avr.', 'vendredi 10 avril 2026'),
          ('jeu. 9 avr.', 'jeudi 9 avril 2026'),
          ('mer. 8 avr.', 'mercredi 8 avril 2026'),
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
      final tops = [
        for (final (compact, _) in days)
          tester.getTopLeft(find.text(compact)).dy,
      ];
      expect(tops[0], lessThan(tops[1]));
      expect(tops[1], lessThan(tops[2]));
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

  Finder gridScrollable() => find
      .descendant(
        of: find.byType(PhotosLibraryMonthGrid),
        matching: find.byType(Scrollable),
      )
      .first;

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

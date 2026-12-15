import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
});

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

class _Session extends Fake implements AccountSession {}

/// One preview call: answered by the test, or cancelled by the viewer.
class _Call {
  _Call(this.id, this.transfer);
  final String id;
  final ThumbnailTransfer? transfer;
  final reply = Completer<Stream<List<int>>>();
  bool get inFlight => !reply.isCompleted && !(transfer?.isCancelled ?? false);
}

class _Client extends Fake implements OwnerAlbumContentsClient {
  final calls = <_Call>[];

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
    expect(variant, 'preview', reason: 'only the preview rendition is read');
    final call = _Call(assetId, transfer);
    calls.add(call);
    return call.reply.future;
  }

  List<String> get requested => [for (final call in calls) call.id];
  int get inFlight => calls.where((call) => call.inFlight).length;

  void body(PhotosTimelineBucketItem item) => calls
      .lastWhere((call) => call.id == item.id && !call.reply.isCompleted)
      .reply
      .complete(Stream.value(Uint8List.fromList(_png)));
}

/// A viewer whose item the test moves by rebuilding it, as the Library does.
class _Host {
  _Host(this._tester);

  final WidgetTester _tester;
  final client = _Client();
  final current = ValueNotifier<PhotosTimelineBucketItem?>(null);
  final ownership = ValueNotifier<int>(0);

  Future<void> open(PhotosTimelineBucketItem first) async {
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: const Scaffold(body: Text('Library')),
      ),
    );
    await push(first);
  }

  Future<void> push(PhotosTimelineBucketItem first) async {
    current.value = first;
    final route = MaterialPageRoute<void>(
      builder: (_) => ValueListenableBuilder<PhotosTimelineBucketItem?>(
        valueListenable: current,
        builder: (_, item, _) => PhotosLibraryStillPreview(
          session: _Session(),
          item: item!,
          isSessionActive: (_) => true,
          isCurrent: () => current.value == item,
          ownershipChanges: ownership,
          createClient: ({required session, required isCurrent}) => client,
          onAssetDenied: () => ownership.value++,
          onReauthenticationRequired: () {},
          retryDeadline: () => null,
          onRetryAfter: (_) {},
        ),
      ),
    );
    unawaited(
      _tester.state<NavigatorState>(find.byType(Navigator)).push<void>(route),
    );
    await _tester.pump();
    await _tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> moveTo(PhotosTimelineBucketItem item) async {
    current.value = item;
    await _tester.pump();
  }

  /// Answers [item]'s held call and builds the decoded image.
  Future<ImageProvider> show(PhotosTimelineBucketItem item) async {
    client.body(item);
    await _tester.pump();
    await _tester.pump();
    final image = find.byType(Image);
    final provider = _tester.widget<Image>(image).image;
    final decoded = Completer<void>();
    final stream = provider.resolve(
      createLocalImageConfiguration(_tester.element(image)),
    );
    final listener = ImageStreamListener(
      (_, _) => decoded.isCompleted ? null : decoded.complete(),
      onError: (error, _) => decoded.completeError(error),
    );
    stream.addListener(listener);
    for (var i = 0; i < 20 && !decoded.isCompleted; i++) {
      await _tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await _tester.pump(const Duration(milliseconds: 50));
    }
    await decoded.future;
    stream.removeListener(listener);
    await _tester.pump();
    return provider;
  }

  void dispose() {
    current.dispose();
    ownership.dispose();
  }
}

ImageCache get _cache => PaintingBinding.instance.imageCache;

void main() {
  final a = _item(1);
  final b = _item(2);
  final c = _item(3);
  late _Host host;

  Future<_Host> open(WidgetTester tester) async {
    _cache
      ..clear()
      ..clearLiveImages();
    host = _Host(tester);
    addTearDown(host.dispose);
    await host.open(a);
    return host;
  }

  testWidgets('photos_library_still_move_keeps_one_request_in_flight', (
    tester,
  ) async {
    await open(tester);
    expect(host.client.inFlight, 1);
    await host.moveTo(b);
    await host.moveTo(c);
    await host.moveTo(a);
    await host.moveTo(c);
    expect(host.client.requested, [a.id, b.id, c.id, a.id, c.id]);
    expect(host.client.inFlight, 1, reason: 'each move cancels the last call');
    expect(
      [for (final call in host.client.calls) call.transfer!.isCancelled],
      [true, true, true, true, false],
    );
    await host.show(c);
    expect(host.client.inFlight, 0);
    expect(find.byType(Image), findsOneWidget);
  });

  testWidgets('photos_library_still_move_does_not_prefetch', (tester) async {
    await open(tester);
    await host.show(a);
    await tester.pump(const Duration(seconds: 5));
    expect(host.client.requested, [a.id], reason: 'no neighbor is read ahead');
    await host.moveTo(b);
    expect(host.client.requested, [a.id, b.id]);
    await host.show(b);
    await tester.pump(const Duration(seconds: 5));
    expect(host.client.requested, [a.id, b.id], reason: 'still no read-ahead');
  });

  testWidgets('photos_library_still_move_evicts_previous_decoded_entry', (
    tester,
  ) async {
    await open(tester);
    final first = await host.show(a);
    expect(_cache.containsKey(first), isTrue, reason: 'A is decoded and kept');
    await host.moveTo(b);
    expect(_cache.containsKey(first), isFalse);
    final second = await host.show(b);
    expect(_cache.containsKey(second), isTrue);
    expect(_cache.containsKey(first), isFalse);
    await host.moveTo(c);
    expect(_cache.containsKey(second), isFalse);
  });

  testWidgets('photos_library_still_zero_completed_entries_while_loading', (
    tester,
  ) async {
    await open(tester);
    await host.show(a);
    expect(_cache.currentSize, 1);
    await host.moveTo(b);
    expect(host.client.inFlight, 1, reason: 'only the in-flight body is live');
    expect(find.byType(Image), findsNothing);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);
    expect(_cache.pendingImageCount, 0);
  });

  testWidgets('photos_library_still_denial_and_disposal_drop_memory_to_zero', (
    tester,
  ) async {
    await open(tester);
    final denied = await host.show(a);
    expect(_cache.containsKey(denied), isTrue);
    host.ownership.value++;
    await tester.pumpAndSettle();
    expect(find.text('Still preview'), findsNothing);
    expect(_cache.containsKey(denied), isFalse);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);

    await host.push(b);
    final left = await host.show(b);
    expect(_cache.containsKey(left), isTrue);
    await tester.tap(find.byTooltip('Back to Library'));
    await tester.pumpAndSettle();
    expect(_cache.containsKey(left), isFalse);
    expect(_cache.currentSize, 0);
    expect(_cache.liveImageCount, 0);
  });

  testWidgets('photos_library_still_is_memory_only', (tester) async {
    final touched = <String>[];
    await IOOverrides.runZoned(
      () async {
        await open(tester);
        await host.show(a);
        await host.moveTo(b);
        await host.show(b);
        await tester.tap(find.byTooltip('Back to Library'));
        await tester.pumpAndSettle();
      },
      createFile: (path) {
        touched.add(path);
        return IOOverrides.current?.createFile(path) ?? File(path);
      },
      createDirectory: (path) {
        touched.add(path);
        return Directory(path);
      },
      createLink: (path) {
        touched.add(path);
        return Link(path);
      },
    );
    expect(host.client.requested, [a.id, b.id]);
    expect(touched, isEmpty, reason: 'bytes and decoded images stay in memory');
  });

  late _Screen screen;

  Future<void> openScreen(WidgetTester tester) async {
    final locks = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('photos-still-fetch'),
    ))!;
    addTearDown(() => tester.runAsync(() => locks.delete(recursive: true)));
    screen = _Screen(tester, await _session(tester, locks));
    addTearDown(screen.close);
    await screen.open();
  }

  testWidgets(
    'photos_library_still_429_holds_viewer_preview_requests_until_retry_after',
    (tester) async {
      await openScreen(tester);
      await screen.openPreview(a);
      screen.client.answer(a, 429);
      await settle(
        tester,
        done: () => find.text('Retry in 30 s').evaluate().isNotEmpty,
      );

      expect(screen.move(PhotosLibraryStillDirection.next), isTrue);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('Retry in 30 s'), findsOneWidget, reason: 'B is held');
      expect(screen.client.requestedIds, [a.id], reason: 'no request for B');

      screen.clock = screen.clock.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 1));
      expect(screen.client.requestedIds, [a.id]);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(screen.client.requestedIds, [a.id, b.id], reason: 'exactly one');
    },
  );

  testWidgets(
    'photos_library_still_429_on_a_then_back_then_fresh_open_of_b_requests_b_while_a_stays_held',
    (tester) async {
      await openScreen(tester);
      await screen.openPreview(a);
      screen.client.answer(a, 429);
      await settle(
        tester,
        done: () => find.text('Retry in 30 s').evaluate().isNotEmpty,
      );
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();

      await screen.openPreview(b);
      expect(screen.client.requestedIds, [a.id, b.id], reason: 'B is not held');

      expect(screen.move(PhotosLibraryStillDirection.previous), isTrue);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('Retry in 30 s'), findsOneWidget, reason: 'A is held');
      expect(screen.client.requestedIds, [a.id, b.id], reason: 'none for A');

      screen.clock = screen.clock.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 1));
      expect(screen.client.requestedIds, [a.id, b.id]);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(screen.client.requestedIds, [a.id, b.id, a.id]);
    },
  );

  testWidgets(
    'photos_library_still_driver_move_then_late_429_for_a_does_not_hold_b',
    (tester) async {
      await openScreen(tester);
      await screen.openPreview(a);
      screen.move(PhotosLibraryStillDirection.next);
      await settle(tester, done: () => screen.client.requested(b));
      screen.client.answer(a, 429);
      await settle(tester);
      expect(find.textContaining('Retry in'), findsNothing);
      expect(find.text('Still preview'), findsOneWidget);

      screen.client.answer(b, 200);
      await settle(
        tester,
        done: () => find.byType(Image).evaluate().isNotEmpty,
      );
      expect(find.byType(Image), findsOneWidget);
      expect(screen.move(PhotosLibraryStillDirection.next), isTrue);
      await tester.pump();
      expect(screen.client.requestedIds, [a.id, b.id, c.id], reason: 'no hold');
      expect(find.textContaining('Retry in'), findsNothing);
    },
  );

  testWidgets(
    'photos_library_still_move_then_b_429_then_back_and_reopen_b_stays_held',
    (tester) async {
      await openScreen(tester);
      await screen.openPreview(a);
      screen.move(PhotosLibraryStillDirection.next);
      await settle(tester, done: () => screen.client.requested(b));
      screen.client.answer(b, 429);
      await settle(
        tester,
        done: () => find.text('Retry in 30 s').evaluate().isNotEmpty,
      );
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(ValueKey('photos-library-item-${b.id}')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.text('Retry in 30 s'), findsOneWidget, reason: 'B is held');
      expect(screen.client.requestedIds, [a.id, b.id], reason: 'none for B');

      screen.clock = screen.clock.add(const Duration(seconds: 31));
      await tester.pump(const Duration(seconds: 1));
      expect(screen.client.requestedIds, [a.id, b.id]);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(screen.client.requestedIds, [a.id, b.id, b.id]);
    },
  );
}

Future<AccountSession> _session(WidgetTester tester, Directory locks) async {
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
        sessionId: 'fetch-session',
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

/// Holds each preview request until the test answers it, keyed by asset.
class _HeldHttp extends http.BaseClient {
  final requestedIds = <String>[];
  final _held = <String, Completer<http.StreamedResponse>>{};

  bool requested(PhotosTimelineBucketItem item) =>
      requestedIds.contains(item.id);

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final local = request.url.path.split('/assets/').last.split('/').first;
    final id = 'stube:photos:asset:$local';
    requestedIds.add(id);
    return (_held[id] = Completer<http.StreamedResponse>()).future;
  }

  void answer(PhotosTimelineBucketItem item, int status) {
    _held[item.id]!.complete(switch (status) {
      200 => http.StreamedResponse(Stream.value(_png), 200),
      _ => http.StreamedResponse(
        Stream.value(
          utf8.encode(
            jsonEncode({
              'type': 'urn:stube:problem:rate-limited',
              'title': 'Slow down',
              'status': status,
            }),
          ),
        ),
        status,
        headers: const {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      ),
    });
  }

  @override
  void close() {}
}

class _Screen {
  _Screen(this._tester, this.session);

  final WidgetTester _tester;
  final AccountSession session;
  final client = _HeldHttp();
  final driver = PhotosLibraryStillPreviewDriver();
  var clock = DateTime.utc(2026, 7, 5, 12);

  bool move(PhotosLibraryStillDirection direction) =>
      driver.debugMoveStillPreview(direction);

  Future<void> open() async {
    final items = [for (var n = 1; n <= 3; n++) _item(n)];
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosLibraryScreen(
            session: session,
            now: () => clock,
            createLoader: (active) => PhotosLibraryMonthLoader(
              readBuckets: () async => PhotosTimelineBucketList.fromJson({
                'buckets': [
                  {'count': 3, 'etag': 'april', 'key': '2026-04'},
                ],
              }),
              readMonth: (_) async => PhotosTimelineBucketContents.fromJson({
                'items': [
                  for (final item in items)
                    {
                      'archived': false,
                      'favourite': false,
                      'has_motion': false,
                      'id': item.id,
                      'kind': 'photo',
                      'taken_local': item.takenLocal,
                      'thumb_v': item.thumbV,
                    },
                ],
              }),
              isSessionCurrent: () => true,
              refreshGeneration: () => 1,
            ),
            isSessionActive: (_) => true,
            createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
              accountKey: active.record.accountId,
              fetch: ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) async => Stream<List<int>>.value(_png),
            ),
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
            stillPreviewDriver: driver,
          ),
        ),
      ),
    );
    await settle(
      _tester,
      done: () => find
          .byKey(ValueKey('photos-library-item-${_item(1).id}'))
          .evaluate()
          .isNotEmpty,
    );
  }

  Future<void> openPreview(PhotosTimelineBucketItem item) async {
    final before = client.requestedIds.length;
    await _tester.tap(find.byKey(ValueKey('photos-library-item-${item.id}')));
    await settle(_tester, done: () => client.requestedIds.length > before);
  }

  void close() => client.close();
}

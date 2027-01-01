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

final _pixel = Uint8List.fromList(
  base64.decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j/a0AAAAASUVORK5CYII=',
  ),
);

PhotosTimelineBucketItem _item(
  int n, {
  String kind = 'photo',
  bool motion = false,
}) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': motion,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': kind,
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
});

String _uuid(PhotosTimelineBucketItem item) => item.id.split(':').last;

PhotosTimelineBucketList _buckets() => PhotosTimelineBucketList.fromJson({
  'buckets': [
    {'count': 12, 'etag': 'etag-april', 'key': '2026-04'},
  ],
});

PhotosTimelineBucketContents _month(List<PhotosTimelineBucketItem> items) =>
    PhotosTimelineBucketContents.fromJson({
      'items': [
        for (final item in items)
          {
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'id': item.id,
            'kind': item.kind,
            'taken_local': item.takenLocal,
            'thumb_v': item.thumbV,
          },
      ],
    });

base class _RecordingIO extends IOOverrides {
  final created = <String>[];

  @override
  File createFile(String path) {
    created.add('file $path');
    return super.createFile(path);
  }

  @override
  Directory createDirectory(String path) {
    created.add('directory $path');
    return super.createDirectory(path);
  }

  @override
  Link createLink(String path) {
    created.add('link $path');
    return super.createLink(path);
  }
}

List<String> _interactiveLabels(WidgetTester tester) {
  const actions = [
    SemanticsAction.tap,
    SemanticsAction.longPress,
    SemanticsAction.scrollLeft,
    SemanticsAction.scrollRight,
    SemanticsAction.scrollUp,
    SemanticsAction.scrollDown,
    SemanticsAction.increase,
    SemanticsAction.decrease,
    SemanticsAction.customAction,
  ];
  final labels = <String>[];
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    if (!node.isMergedIntoParent && actions.any(data.hasAction)) {
      labels.add(data.label.isEmpty ? data.tooltip : data.label);
    }
    node.visitChildren((SemanticsNode child) {
      visit(child);
      return true;
    });
  }

  visit(
    tester.binding.renderViews.first.owner!.semanticsOwner!.rootSemanticsNode!,
  );
  return labels;
}

class _HeldPreviewClient extends http.BaseClient {
  final started = Completer<http.BaseRequest>();
  final body = StreamController<List<int>>();
  var cancelled = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (!started.isCompleted) started.complete(request);
    final stream = StreamController<List<int>>(
      onListen: () {},
      onCancel: () => cancelled = true,
    );
    body.stream.listen(stream.add, onDone: stream.close);
    return http.StreamedResponse(stream.stream, 200);
  }

  @override
  void close() {
    unawaited(body.close());
  }
}

class _HeldHeadersPreviewClient extends http.BaseClient {
  final response = Completer<http.StreamedResponse>();
  final started = Completer<http.BaseRequest>();
  final requests = <http.BaseRequest>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    requests.add(request);
    if (!started.isCompleted) started.complete(request);
    return response.future;
  }

  @override
  void close() {}
}

/// Asked beside the picture: whether faces are recognised.
bool _asksForFaces(http.BaseRequest request) =>
    request.url.path == '/api/photos/v1/status';

/// The viewer's question whether the photo may be passed on, which these tests do not count.
bool _asksToShare(http.BaseRequest request) =>
    request.url.path == '/api/v1/authz/check';

http.Response _mayNot() => http.Response('{"allowed":false}', 200);

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-preview');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<AccountSession> session(
    WidgetTester tester, {
    http.Client? tokenClient,
    FakeSecrets? secrets,
  }) async {
    final server = serverAt(home);
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: subject,
      secrets: secrets ?? FakeSecrets(),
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
          sessionId: 'preview-session',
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

  Widget app(PhotosLibraryScreen screen) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(body: screen),
  );

  PhotosLibraryScreen screen({
    required AccountSession session,
    required List<PhotosTimelineBucketItem> items,
    required PhotosLibraryPreviewClientFactory createPreviewClient,
    required int Function() bucketReads,
    int Function()? monthReads,
    bool Function(AccountSession)? isSessionActive,
  }) => PhotosLibraryScreen(
    session: session,
    createLoader: (active) => PhotosLibraryMonthLoader(
      readBuckets: () async {
        bucketReads();
        return _buckets();
      },
      readMonth: (_) async {
        monthReads?.call();
        return _month(items);
      },
      isSessionCurrent: () => (isSessionActive ?? (_) => true)(active),
      refreshGeneration: () => 1,
    ),
    isSessionActive: isSessionActive ?? (_) => true,
    createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch: ({
        required assetId,
        required thumbV,
        required transfer,
        required canSendRequest,
      }) async => Stream<List<int>>.value(_pixel),
    ),
    createPreviewClient: createPreviewClient,
  );

  Future<void> openPreview(
    WidgetTester tester,
    PhotosTimelineBucketItem item,
  ) async {
    await tester.tap(find.byKey(ValueKey('photos-library-item-${item.id}')));
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  testWidgets('photos_library_still_preview_reuses_album_preview_contract', (
    tester,
  ) async {
    final active = await session(tester);
    final item = _item(1);
    final video = _item(2, kind: 'video');
    final requests = <http.Request>[];
    final failures = <int>[];
    final httpClient = MockClient((request) async {
      if (_asksToShare(request)) return _mayNot();
      if (_asksForFaces(request)) return http.Response('{}', 200);
      requests.add(request);
      return http.Response.bytes(_pixel, 200);
    });
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: active,
          items: [video, item],
          bucketReads: () => indexReads++,
          monthReads: () => monthReads++,
          createPreviewClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: httpClient,
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async => failures.add(1),
                endSessionOnAuthenticationFailure: false,
              ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await openPreview(tester, item);

    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(requests, hasLength(1));
    expect(
      requests.single.url.path,
      '/api/photos/v1/assets/${_uuid(item)}/thumbnail/preview',
    );
    expect(requests.single.url.queryParameters, {'v': item.thumbV});
    expect(requests.single.headers['authorization'], 'Bearer $accessToken');
    expect(failures, isEmpty);
    expect(indexReads, 1);
    expect(monthReads, 1);
  });

  testWidgets('photos_library_preview_back_retains_scroll_and_month_data', (
    tester,
  ) async {
    final active = await session(tester);
    final items = List.generate(40, _item);
    final item = items.last;
    final client = MockClient((_) async => http.Response.bytes(_pixel, 200));
    var indexReads = 0;
    var monthReads = 0;
    await tester.pumpWidget(
      app(
        screen(
          session: active,
          items: items,
          bucketReads: () => indexReads++,
          monthReads: () => monthReads++,
          createPreviewClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: client,
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async {},
                endSessionOnAuthenticationFailure: false,
              ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -5000));
    await tester.pumpAndSettle();
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsOneWidget,
    );

    await openPreview(tester, item);
    await tester.tap(find.byTooltip('Back to Library'));
    await tester.pumpAndSettle();

    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(indexReads, 1);
    expect(monthReads, 1);
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsOneWidget,
    );
  });

  testWidgets('photos_library_preview_access_loss_quarantines_only_asset', (
    tester,
  ) async {
    final active = await session(
      tester,
      tokenClient: MockClient(
        (_) async => http.Response(
          jsonEncode({'error': 'invalid_grant'}),
          400,
          headers: {'content-type': 'application/json'},
        ),
      ),
    );
    final denied = _item(1, motion: true);
    final retained = _item(2);
    final accountActive = true;
    var signOutCalls = 0;
    var previewCalls = 0;
    final freshnessChecks = <bool>[];
    final client = MockClient((request) async {
      previewCalls++;
      final status = previewCalls == 1 ? 403 : 401;
      final type = previewCalls == 1
          ? 'urn:stube:problem:forbidden'
          : 'urn:stube:problem:unauthenticated';
      return http.Response(
        jsonEncode({'type': type, 'title': 'Denied', 'status': status}),
        status,
        headers: {'content-type': 'application/problem+json'},
      );
    });
    await tester.pumpWidget(
      app(
        screen(
          session: active,
          items: [denied, retained],
          bucketReads: () => 0,
          isSessionActive: (_) => accountActive,
          createPreviewClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: client,
                isCurrent: () {
                  final current = isCurrent();
                  freshnessChecks.add(current);
                  return current;
                },
                onAuthenticationFailure: (_) async => signOutCalls++,
                endSessionOnAuthenticationFailure: false,
              ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await openPreview(tester, denied);
    await tester.pumpAndSettle();

    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(
      find.byKey(ValueKey('photos-library-item-${denied.id}')),
      findsNothing,
    );
    expect(
      find.byKey(ValueKey('photos-library-item-${retained.id}')),
      findsOneWidget,
    );
    expect(accountActive, isTrue);
    expect(signOutCalls, 0);

    await openPreview(tester, retained);
    await settle(tester);
    await tester.pumpAndSettle();
    expect(freshnessChecks, isNotEmpty);
    expect(freshnessChecks, everyElement(isTrue));
    expect(previewCalls, 2);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(find.text('Sign in again to view your library.'), findsOneWidget);
    expect(
      find.byKey(ValueKey('photos-library-item-${retained.id}')),
      findsNothing,
    );
    expect(accountActive, isTrue);
    expect(signOutCalls, 0);
  });

  testWidgets('photos_library_preview_late_body_after_back_is_discarded', (
    tester,
  ) async {
    final active = await session(tester);
    final item = _item(1);
    final client = _HeldPreviewClient();
    await tester.pumpWidget(
      app(
        screen(
          session: active,
          items: [item],
          bucketReads: () => 0,
          createPreviewClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: client,
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async {},
                endSessionOnAuthenticationFailure: false,
              ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await openPreview(tester, item);
    await client.started.future;
    await tester.tap(find.byTooltip('Back to Library'));
    expect(client.cancelled, isTrue);
    client.body.add(_pixel);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    await tester.pumpAndSettle();
    await client.body.close();

    expect(client.cancelled, isTrue);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(find.byType(Image), findsNothing);
    expect(
      find.byKey(ValueKey('photos-library-item-${item.id}')),
      findsOneWidget,
    );
    client.close();
  });

  testWidgets('photos_library_preview_is_memory_only', (tester) async {
    final secrets = FakeSecrets();
    final active = await session(tester, secrets: secrets);
    final item = _item(1);
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      if (_asksToShare(request)) return _mayNot();
      if (_asksForFaces(request)) return http.Response('{}', 200);
      requests.add(request);
      return http.Response.bytes(_pixel, 200);
    });
    final channels = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, handler, message) async {
      channels.add(channel);
      return handler?.call(message);
    };
    addTearDown(() => messenger.allMessagesHandler = null);
    Set<String> lockFiles() =>
        locks.listSync(recursive: true).map((entity) => entity.path).toSet();
    final storedBefore = Map.of(secrets.values);
    final filesBefore = lockFiles();
    final io = _RecordingIO();
    final cache = PaintingBinding.instance.imageCache;
    final path = '/api/photos/v1/assets/${_uuid(item)}/thumbnail/preview';

    await IOOverrides.runWithIOOverrides(() async {
      await tester.pumpWidget(
        app(
          screen(
            session: active,
            items: [item],
            bucketReads: () => 0,
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await openPreview(tester, item);
      final shown = find.descendant(
        of: find.byType(PhotosLibraryStillPreview),
        matching: find.byType(Image),
      );
      final provider = tester.widget<Image>(shown).image;
      expect(provider, isA<MemoryImage>());
      expect(cache.statusForKey(provider).tracked, isTrue);
      expect(secrets.values, storedBefore);

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(cache.statusForKey(provider).tracked, isFalse);
      expect(
        find.byKey(ValueKey('photos-library-item-${item.id}')),
        findsOneWidget,
      );
      expect(requests, hasLength(1));

      await openPreview(tester, item);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(requests, hasLength(2));
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
    }, io);

    for (final request in requests) {
      expect(request.url.path, path);
      expect(request.headers['authorization'], 'Bearer $accessToken');
    }
    expect(io.created, isEmpty);
    expect(channels.where((name) => !name.startsWith('flutter/')), isEmpty);
    expect(secrets.values, storedBefore);
    expect(lockFiles(), filesBefore);
  });

  testWidgets(
    'photos_library_preview_offers_back_and_navigation_only_when_siblings_exist',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final active = await session(tester);
      final item = _item(1);
      var requests = 0;
      final client = MockClient((request) async {
        if (_asksToShare(request)) return _mayNot();
        if (_asksForFaces(request)) return http.Response('{}', 200);
        requests++;
        return http.Response.bytes(_pixel, 200);
      });
      await tester.pumpWidget(
        app(
          screen(
            session: active,
            items: [item],
            bucketReads: () => 0,
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await openPreview(tester, item);
      final preview = find.byType(PhotosLibraryStillPreview);
      final shown = find.descendant(of: preview, matching: find.byType(Image));
      expect(shown, findsOneWidget);
      expect(find.bySemanticsLabel('Photo preview'), findsOneWidget);

      expect(_interactiveLabels(tester), [
        'Back to Library',
        'Photo info',
        'Add to album',
      ]);
      bool interactive(Widget widget) =>
          widget is ButtonStyleButton ||
          widget is IconButton ||
          widget is InkResponse ||
          widget is PageView ||
          widget is Dismissible ||
          widget is InteractiveViewer ||
          (widget is Scrollable && widget.axis == Axis.horizontal) ||
          (widget is GestureDetector &&
              (widget.onTap != null ||
                  widget.onLongPress != null ||
                  widget.onHorizontalDragUpdate != null ||
                  widget.onPanUpdate != null));
      final inPreview = find
          .descendant(
            of: preview,
            matching: find.byWidgetPredicate(interactive),
          )
          .evaluate()
          .toSet();
      final insideButtons = find
          .descendant(
            of: find.byType(IconButton),
            matching: find.byWidgetPredicate(interactive),
          )
          .evaluate()
          .toSet();
      expect(inPreview.difference(insideButtons).map((e) => e.widget), [
        isA<IconButton>(),
        isA<IconButton>(),
        isA<IconButton>(),
      ]);
      final tooltips = find.descendant(
        of: preview,
        matching: find.byType(Tooltip),
      );
      expect(tester.widgetList<Tooltip>(tooltips).map((t) => t.message), [
        'Back to Library',
        'Photo info',
        'Add to album',
      ]);
      expect(find.byType(ProgressIndicator), findsNothing);
      expect(
        find.byWidgetPredicate(
          (widget) => RegExp(
            'video|player',
            caseSensitive: false,
          ).hasMatch(widget.runtimeType.toString()),
        ),
        findsNothing,
      );
      final texts = find.descendant(of: preview, matching: find.byType(Text));
      expect(tester.widgetList<Text>(texts).map((text) => text.data), [
        'Apr 5, 2026',
        '11:30 PM',
      ]);

      final before = tester.widget<Image>(shown).image;
      await tester.pumpAndSettle();
      final at = tester.getCenter(shown);
      final previewBox = tester.renderObject(preview);
      final reachesPreview = tester.hitTestOnBinding(at).path.any((entry) {
        final target = entry.target;
        if (target is! RenderObject) return false;
        for (RenderObject? node = target; node != null; node = node.parent) {
          if (identical(node, previewBox)) return true;
        }
        return false;
      });
      expect(reachesPreview, isTrue);
      await tester.dragFrom(at, const Offset(-300, 0));
      await tester.pumpAndSettle();
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(tester.widget<Image>(shown).image, same(before));
      expect(requests, 1);

      await tester.pumpWidget(const SizedBox());
      final sibling = _item(2);
      await tester.pumpWidget(
        app(
          screen(
            session: active,
            items: [item, sibling],
            bucketReads: () => 0,
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await openPreview(tester, item);
      expect(_interactiveLabels(tester), [
        'Back to Library',
        'Photo info',
        'Add to album',
        'Next photo',
      ], reason: 'the swipe adds no inert scroll actions to the image');
      semantics.dispose();
    },
  );

  for (final status in [401, 403]) {
    testWidgets('photos_library_preview_late_${status}_after_back_is_inert', (
      tester,
    ) async {
      final active = await session(tester);
      final item = _item(status);
      final client = _HeldHeadersPreviewClient();
      var signOutCalls = 0;
      await tester.pumpWidget(
        app(
          PhotosLibraryScreen(
            session: active,
            createLoader: (owner) => PhotosLibraryMonthLoader(
              readBuckets: () async => _buckets(),
              readMonth: (_) async => _month([item]),
              isSessionCurrent: () => true,
              refreshGeneration: () => 1,
            ),
            isSessionActive: (_) => true,
            createThumbnailLoader: (owner, _) => PhotosLibraryThumbnailLoader(
              accountKey: owner.record.accountId,
              fetch: ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) async => Stream<List<int>>.value(_pixel),
            ),
            createPreviewClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: client,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async => signOutCalls++,
                  endSessionOnAuthenticationFailure: false,
                ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await openPreview(tester, item);
      await client.started.future;

      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pump(const Duration(milliseconds: 80));
      client.response.complete(
        http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': status == 401
                    ? 'urn:stube:problem:unauthenticated'
                    : 'urn:stube:problem:forbidden',
                'title': 'Late response',
                'status': status,
              }),
            ),
          ),
          status,
          headers: const {'content-type': 'application/problem+json'},
        ),
      );
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pumpAndSettle();

      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(
        find.byKey(ValueKey('photos-library-item-${item.id}')),
        findsOneWidget,
      );
      expect(find.text('Sign in again to view your library.'), findsNothing);
      expect(signOutCalls, 0);
      expect(client.requests, hasLength(1));
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}

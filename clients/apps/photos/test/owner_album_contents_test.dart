import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  Finder tileFor(String id) =>
      find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == id);

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('owner-contents');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<AccountSession> session(
    WidgetTester tester,
    String account, {
    http.Client? tokenClient,
  }) async {
    final server = serverAt(home);
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: account,
      secrets: FakeSecrets(),
      httpClient:
          tokenClient ?? MockClient((_) async => http.Response('{}', 500)),
      tokenEndpoint: server.metadata!.tokenEndpoint,
      clientId: 'stube-app-photos',
      lockDirectory: locks,
    );
    await tester.runAsync(
      () => tokens.adopt(
        TokenSet(
          accessToken: account == subject ? accessToken : 'access-$account',
          refreshToken: 'refresh-$account',
          expiresAt: DateTime.now().add(const Duration(hours: 1)),
          scopes: const ['photos:read'],
        ),
        SignedInAccount(subject: account, sessionId: 'session-$account'),
        server: server.origin,
      ),
    );
    return AccountSession(
      record: AccountRecord(
        server: Uri.parse(home),
        accountId: account,
        name: account.split(':').last,
      ),
      server: server,
      tokens: tokens,
    );
  }

  Future<void> pump(
    WidgetTester tester,
    AccountSession active,
    http.Client client, {
    bool Function(AccountSession)? isActive,
    Future<void> Function(AccountSession)? onAuthenticationFailure,
    DateTime? Function(AccountSession)? retryDeadline,
    void Function(AccountSession, DateTime)? onRetryAfter,
    DateTime Function()? now,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInScreen(
        session: active,
        httpClient: client,
        isSessionActive: isActive ?? (_) => true,
        onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
        retryDeadline: retryDeadline,
        onRetryAfter: onRetryAfter,
        now: now,
      ),
    ),
  );

  Map<String, Object?> album(String id, String title) => {
    'count': 2,
    'description': '',
    'id': 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4$id',
    'role': 'owner',
    'shared': false,
    'title': title,
    'updated_at': '2026-01-01T00:00:00Z',
  };

  Map<String, Object?> asset(
    String id, {
    String? thumbhash,
    String thumbV = 'v1',
  }) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': _assetId(id),
    'kind': 'photo',
    'taken_local': '2026-01-01T00:00:00',
    'thumb_v': thumbV,
    'thumbhash': ?thumbhash,
  };

  http.Response page(List<Map<String, Object?>> items, {String? cursor}) =>
      http.Response(
        jsonEncode({'items': items, 'next_cursor': cursor}),
        200,
        headers: {'content-type': 'application/json'},
      );

  Future<void> openAlbum(WidgetTester tester, String title) async {
    await tapAndSettle(tester, find.text('Load albums'));
    await settle(tester);
    await tapAndSettle(tester, find.text(title));
    await settle(tester);
  }

  List<StubeMediaItem> mediaItems(WidgetTester tester) => tester
      .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
      .sections
      .single
      .items;

  Future<void> verifyDenialSurvivesContentsAccessLoss(
    WidgetTester tester,
  ) async {
    final deniedThumbnail = Completer<http.Response>();
    final deniedThumbnailRequested = Completer<void>();
    final heldThumbnail = Completer<http.Response>();
    final heldThumbnailRequested = Completer<void>();
    var contentsCalls = 0;
    var deniedThumbnailCalls = 0;
    final deniedPath =
        '/assets/${_assetId('two').split(':').last}/thumbnail/thumb';
    final active = await session(tester, subject);
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        contentsCalls++;
        if (contentsCalls == 1) {
          return page([
            asset('two', thumbhash: 'AQID'),
            asset('sibling', thumbhash: 'BAUG'),
          ]);
        }
        if (contentsCalls == 2) {
          return http.Response(
            '{"type":"urn:stube:problem:forbidden","title":"Album unavailable","status":403}',
            403,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return page([
          asset('two', thumbhash: 'AQID'),
          asset('sibling', thumbhash: 'BAUG'),
        ]);
      }
      if (request.url.path.endsWith(deniedPath)) {
        deniedThumbnailCalls++;
        if (deniedThumbnailCalls == 1) {
          deniedThumbnailRequested.complete();
          return deniedThumbnail.future;
        }
        heldThumbnailRequested.complete();
        return heldThumbnail.future;
      }
      return http.Response.bytes([1, 2, 3], 200);
    });
    await pump(tester, active, client);
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => deniedThumbnailRequested.future);
    deniedThumbnail.complete(
      http.Response(
        '{"type":"about:blank","title":"Not found","status":404}',
        404,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(find.text(_assetId('two')), findsNothing);
    expect(tileFor(_assetId('two')), findsNothing);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await settle(tester);
    expect(find.text('Album unavailable'), findsOneWidget);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await settle(tester);
    await tester.runAsync(() => heldThumbnailRequested.future);
    expect(find.text(_assetId('two')), findsNothing);
    expect(tileFor(_assetId('two')), findsNothing);
    var rendered = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items;
    expect(rendered.map((item) => item.id), [_assetId('sibling')]);
    expect(rendered.single.thumbhash, 'BAUG');

    heldThumbnail.complete(http.Response.bytes([1, 2, 3], 200));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    rendered = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items;
    expect(rendered.map((item) => item.id), [
      _assetId('two'),
      _assetId('sibling'),
    ]);
    expect(rendered.first.thumbhash, 'AQID');
    expect(rendered.first.thumb, isNotNull);
    expect(tileFor(_assetId('two')), findsOneWidget);
    client.close();
  }

  testWidgets('thumbnail_denial_history_survives_contents_access_loss', (
    tester,
  ) async {
    await verifyDenialSurvivesContentsAccessLoss(tester);
  });

  testWidgets('owner_album_contents_loads_first_page_with_sdk_auth', (
    tester,
  ) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        return page([asset('one')]);
      }
      return http.Response.bytes([1, 2, 3], 200);
    });
    final active = await session(tester, subject);
    await pump(tester, active, client);
    await openAlbum(tester, 'Family');

    expect(find.byType(StubeMediaGrid), findsOneWidget);
    final firstContents = requests.singleWhere(
      (r) => r.url.path.endsWith('/assets'),
    );
    expect(
      firstContents.url.path,
      '/api/photos/v1/albums/018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1/assets',
    );
    expect(
      firstContents.headers['authorization'],
      'Bearer ${active.tokens.accessToken}',
    );
    expect(tileFor(_assetId('one')), findsOneWidget);
    expect(firstContents.url.queryParameters['cursor'], isNull);
    expect(firstContents.headers, isNot(contains('if-none-match')));
    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));
    expect(tileFor(_assetId('one')), findsOneWidget);
    final refreshed = requests
        .where((r) => r.url.path.endsWith('/assets'))
        .last;
    expect(refreshed.url.queryParameters['cursor'], isNull);
    expect(refreshed.headers, isNot(contains('if-none-match')));
    expect(
      refreshed.headers['authorization'],
      'Bearer ${active.tokens.accessToken}',
    );
    client.close();
  });

  testWidgets('derivative_unavailable_keeps_authorized_tile', (tester) async {
    final thumbnailRequested = Completer<void>();
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        return page([asset('one', thumbhash: 'AQID')]);
      }
      thumbnailRequested.complete();
      return http.Response(
        '{"type":"urn:stube:problem:derivative-unavailable",'
        '"title":"Thumbnail pending","status":404}',
        404,
        headers: {'content-type': 'application/problem+json'},
      );
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => thumbnailRequested.future);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();

    expect(tileFor(_assetId('one')), findsOneWidget);
    expect(find.text('Thumbnail pending'), findsNothing);
    expect(
      mediaItems(tester).single.thumbhash,
      'AQID',
      reason: 'A pending derivative is not an authorization denial.',
    );
    client.close();
  });

  testWidgets('thumbnail_dispatch_waits_for_shared_retry_after', (
    tester,
  ) async {
    var now = DateTime(2026, 1, 1);
    DateTime? deadline;
    final firstThumbnailRequested = Completer<void>();
    final firstThumbnailResponse = Completer<http.Response>();
    final secondPageResponse = Completer<http.Response>();
    final secondThumbnailRequested = Completer<void>();
    var secondThumbnailCalls = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        return request.url.queryParameters['cursor'] == null
            ? page([asset('one')], cursor: 'page-2')
            : secondPageResponse.future;
      }
      if (request.url.path.endsWith(
        '/${_assetId('one').split(':').last}/thumbnail/thumb',
      )) {
        firstThumbnailRequested.complete();
        return firstThumbnailResponse.future;
      }
      if (request.url.path.endsWith(
        '/${_assetId('two').split(':').last}/thumbnail/thumb',
      )) {
        secondThumbnailCalls++;
        secondThumbnailRequested.complete();
        return http.Response.bytes([1, 2, 3], 200);
      }
      return http.Response.bytes([1, 2, 3], 200);
    });
    await pump(
      tester,
      await session(tester, subject),
      client,
      now: () => now,
      retryDeadline: (_) => deadline,
      onRetryAfter: (_, value) => deadline = value,
    );
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => firstThumbnailRequested.future);
    final loadMore = find.text('Load more album contents');
    await tester.ensureVisible(loadMore);
    await tester.pump();
    await tester.tap(loadMore);
    await tester.pump();

    firstThumbnailResponse.complete(
      http.Response(
        '{"type":"urn:stube:problem:unavailable",'
        '"title":"Try again","status":429}',
        429,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(deadline, isNotNull);

    secondPageResponse.complete(page([asset('two')]));
    await settle(tester);
    expect(secondThumbnailCalls, 0);

    now = deadline!.add(const Duration(seconds: 2));
    await tester.pump(const Duration(seconds: 31));
    await tester.runAsync(() => secondThumbnailRequested.future);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(secondThumbnailCalls, 1);
    expect(
      mediaItems(tester)
          .singleWhere((item) => item.id == _assetId('two'))
          .thumb,
      isNotNull,
    );
    client.close();
  });

  testWidgets('thumbnail_deadline_expiry_during_watcher_setup_drains_once', (
    tester,
  ) async {
    final now = DateTime(2026, 1, 1);
    DateTime? deadline;
    var expireDuringWatcherSetup = false;
    var clockReads = 0;
    final firstThumbnailRequested = Completer<void>();
    final firstThumbnailResponse = Completer<http.Response>();
    final secondPageResponse = Completer<http.Response>();
    var secondThumbnailCalls = 0;
    final secondThumbnailRequested = Completer<void>();
    final active = await session(tester, subject);
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        return request.url.queryParameters['cursor'] == null
            ? page([asset('one')], cursor: 'page-2')
            : secondPageResponse.future;
      }
      if (request.url.path.endsWith(
        '/${_assetId('one').split(':').last}/thumbnail/thumb',
      )) {
        firstThumbnailRequested.complete();
        return firstThumbnailResponse.future;
      }
      if (request.url.path.endsWith(
        '/${_assetId('two').split(':').last}/thumbnail/thumb',
      )) {
        secondThumbnailCalls++;
        secondThumbnailRequested.complete();
        return http.Response.bytes([1, 2, 3], 200);
      }
      return http.Response.bytes([1, 2, 3], 200);
    });
    await pump(
      tester,
      active,
      client,
      now: () {
        if (!expireDuringWatcherSetup) return now;
        clockReads++;
        return clockReads <= 4
            ? now
            : deadline!.add(const Duration(seconds: 2));
      },
      retryDeadline: (_) => deadline,
      onRetryAfter: (_, value) => deadline = value,
    );
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => firstThumbnailRequested.future);
    await tester.ensureVisible(find.text('Load more album contents'));
    await tester.pump();
    await tester.tap(find.text('Load more album contents'));
    await tester.pump();

    firstThumbnailResponse.complete(
      http.Response(
        '{"type":"urn:stube:problem:unavailable",'
        '"title":"Try again","status":429}',
        429,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(deadline, isNotNull);

    expireDuringWatcherSetup = true;
    secondPageResponse.complete(page([asset('two')]));
    await settle(tester);
    expect(clockReads, greaterThanOrEqualTo(5));
    expect(secondThumbnailCalls, 1);
    await tester.runAsync(() => secondThumbnailRequested.future);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();

    expect(secondThumbnailCalls, 1);
    expect(
      mediaItems(tester)
          .singleWhere((item) => item.id == _assetId('two'))
          .thumb,
      isNotNull,
    );
    client.close();
  });

  testWidgets('owner_album_contents_loads_cursor_pages_with_sdk_auth', (
    tester,
  ) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        return request.url.queryParameters['cursor'] == null
            ? page([asset('one')], cursor: 'assets-2')
            : page([asset('two'), asset('one')]);
      }
      return http.Response.bytes([1, 2, 3], 200);
    });
    final active = await session(tester, subject);
    await pump(tester, active, client);
    await openAlbum(tester, 'Family');

    expect(tileFor(_assetId('one')), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));

    final pages = requests
        .where((request) => request.url.path.endsWith('/assets'))
        .toList();
    expect(pages, hasLength(2));
    expect(
      pages.first.url.path,
      '/api/photos/v1/albums/018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1/assets',
    );
    expect(pages.first.url.queryParameters['cursor'], isNull);
    expect(pages.last.url.queryParameters['cursor'], 'assets-2');
    expect(
      pages.every(
        (request) =>
            request.headers['authorization'] ==
            'Bearer ${active.tokens.accessToken}',
      ),
      isTrue,
    );
    expect(mediaItems(tester).map((item) => item.id), [
      _assetId('one'),
      _assetId('two'),
    ]);
    client.close();
  });

  testWidgets('owner_album_contents_retry_retains_pages_and_reuses_cursor', (
    tester,
  ) async {
    var now = DateTime(2026, 1, 1);
    DateTime? deadline;
    var contentCalls = 0;
    final cursors = <String?>[];
    final firstThumbnailRequested = Completer<void>();
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        contentCalls++;
        final cursor = request.url.queryParameters['cursor'];
        cursors.add(cursor);
        return switch (contentCalls) {
          1 => page([asset('one')], cursor: 'page-2'),
          2 => http.Response(
            '{"type":"urn:stube:problem:unavailable","title":"Try again","status":503}',
            503,
            headers: {
              'content-type': 'application/problem+json',
              'retry-after': '30',
            },
          ),
          3 => page([asset('one'), asset('two')], cursor: 'page-3'),
          _ => page([asset('old')]),
        };
      }
      firstThumbnailRequested.complete();
      return http.Response.bytes([1, 2, 3], 200);
    });
    await pump(
      tester,
      await session(tester, subject),
      client,
      now: () => now,
      retryDeadline: (_) => deadline,
      onRetryAfter: (_, value) => deadline = value,
    );
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => firstThumbnailRequested.future);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    final retainedThumbnail = mediaItems(tester).single.thumb;
    expect(retainedThumbnail, isNotNull);

    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Load more album contents'), findsNothing);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );
    expect(
      tester.widget<IconButton>(find.byType(IconButton).first).onPressed,
      isNull,
    );
    expect(mediaItems(tester).map((item) => item.id), [_assetId('one')]);
    expect(
      identical(mediaItems(tester).single.thumb, retainedThumbnail),
      isTrue,
    );

    now = deadline!.add(const Duration(seconds: 2));
    await tester.pump(const Duration(seconds: 31));
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNotNull,
    );
    expect(
      tester.widget<IconButton>(find.byType(IconButton).first).onPressed,
      isNull,
    );
    await tapAndSettle(tester, find.text('Retry'));
    expect(cursors, [null, 'page-2', 'page-2']);
    expect(mediaItems(tester).map((item) => item.id), [
      _assetId('one'),
      _assetId('two'),
    ]);
    expect(
      identical(mediaItems(tester).first.thumb, retainedThumbnail),
      isTrue,
    );

    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(cursors, [null, 'page-2', 'page-2', 'page-3']);
    expect(mediaItems(tester).map((item) => item.id), [
      _assetId('one'),
      _assetId('two'),
      _assetId('old'),
    ]);
    client.close();
  });

  testWidgets('owner_album_contents_empty_state', (tester) async {
    final client = MockClient(
      (request) async => request.url.path.endsWith('/assets')
          ? page([])
          : page([album('a1', 'Family')]),
    );
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');

    expect(find.text('No photos in this album'), findsOneWidget);
    expect(find.text('Back to Albums'), findsOneWidget);
    expect(find.byType(StubeMediaGrid), findsNothing);
    client.close();
  });

  testWidgets('owner_album_contents_denied_shows_back_without_thumbnails', (
    tester,
  ) async {
    final requests = <http.Request>[];
    final client = MockClient((request) async {
      requests.add(request);
      return request.url.path.endsWith('/assets')
          ? http.Response(
              '{"type":"urn:stube:problem:forbidden","title":"Album unavailable","status":403}',
              403,
              headers: {'content-type': 'application/problem+json'},
            )
          : page([album('a1', 'Family')]);
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');

    expect(find.text('Album unavailable'), findsOneWidget);
    expect(find.text('Back to Albums'), findsOneWidget);
    expect(
      requests.where((request) => request.url.path.contains('thumbnail')),
      isEmpty,
    );
    client.close();
  });

  testWidgets('owner_album_refresh_retry_retains_contents', (tester) async {
    final requests = <http.Request>[];
    final cursors = <String?>[];
    var contentsCall = 0;
    final client = MockClient((request) async {
      requests.add(request);
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.contains('thumbnail')) {
        return http.Response.bytes([1], 200);
      }
      contentsCall++;
      cursors.add(request.url.queryParameters['cursor']);
      return switch (contentsCall) {
        1 => page([asset('one')], cursor: 'old-next'),
        2 => http.Response(
          '{"type":"urn:stube:problem:unavailable","title":"Try again","status":503}',
          503,
          headers: {'content-type': 'application/problem+json'},
        ),
        3 => page([asset('two')], cursor: 'fresh-next'),
        _ => page([asset('old')]),
      };
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));

    expect(tileFor(_assetId('one')), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Load more album contents'), findsNothing);
    await tapAndSettle(tester, find.text('Retry'));
    final retry = requests.lastWhere((r) => r.url.path.endsWith('/assets'));
    expect(retry.url.queryParameters['cursor'], isNull);
    expect(tileFor(_assetId('two')), findsOneWidget);
    expect(tileFor(_assetId('one')), findsNothing);
    expect(find.text('Load more album contents'), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(cursors, [null, null, null, 'fresh-next']);
    expect(tileFor(_assetId('old')), findsOneWidget);
    client.close();
  });

  testWidgets('thumbnail_denials_remove_only_assets_during_refresh', (
    tester,
  ) async {
    final refreshing = Completer<http.Response>();
    final oneRequested = Completer<void>();
    final twoRequested = Completer<void>();
    final oneDenied = Completer<http.Response>();
    final twoDenied = Completer<http.Response>();
    final repeatedDenial = Completer<http.Response>();
    final repeatedDenialRequested = Completer<void>();
    final recoveryThumbnail = Completer<http.Response>();
    final recoveryRequested = Completer<void>();
    var contentsCalls = 0;
    var twoThumbnailCalls = 0;
    final onePath =
        '/assets/${_assetId('one').split(':').last}/thumbnail/thumb';
    final twoPath =
        '/assets/${_assetId('two').split(':').last}/thumbnail/thumb';
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        contentsCalls++;
        if (contentsCalls == 1) {
          return page([asset('one'), asset('two'), asset('sibling')]);
        }
        if (contentsCalls == 2) return refreshing.future;
        return page([
          asset('two', thumbhash: 'AQID'),
          asset('sibling'),
          asset('new'),
        ]);
      }
      if (request.url.path.endsWith(onePath)) {
        oneRequested.complete();
        return oneDenied.future;
      }
      if (request.url.path.endsWith(twoPath)) {
        twoThumbnailCalls++;
        if (twoThumbnailCalls == 1) {
          twoRequested.complete();
          return twoDenied.future;
        }
        if (twoThumbnailCalls == 2) {
          repeatedDenialRequested.complete();
          return repeatedDenial.future;
        }
        recoveryRequested.complete();
        return recoveryThumbnail.future;
      }
      return http.Response.bytes([1], 200);
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    await tester.runAsync(
      () => Future.wait([oneRequested.future, twoRequested.future]),
    );
    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    oneDenied.complete(
      http.Response(
        '{"type":"urn:stube:problem:forbidden","title":"Unavailable","status":403}',
        403,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    twoDenied.complete(
      http.Response(
        '{"type":"about:blank","title":"Not found","status":404}',
        404,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();

    expect(tileFor(_assetId('one')), findsNothing);
    expect(tileFor(_assetId('two')), findsNothing);
    expect(tileFor(_assetId('sibling')), findsOneWidget);
    expect(find.text('Refreshing album contents'), findsOneWidget);

    refreshing.complete(
      page([asset('two', thumbhash: 'AQID'), asset('sibling'), asset('new')]),
    );
    await settle(tester);
    expect(tileFor(_assetId('sibling')), findsOneWidget);
    expect(tileFor(_assetId('new')), findsOneWidget);
    expect(tileFor(_assetId('one')), findsNothing);
    expect(tileFor(_assetId('two')), findsNothing);
    expect(find.byType(StubeLoading), findsNothing);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await settle(tester);
    await tester.runAsync(() => repeatedDenialRequested.future);
    final rendered = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items
        .map((item) => item.id)
        .toList();
    expect(rendered, [_assetId('sibling'), _assetId('new')]);
    expect(tileFor(_assetId('two')), findsNothing);
    repeatedDenial.complete(
      http.Response(
        '{"type":"urn:stube:problem:derivative-unavailable",'
        '"title":"Thumbnail pending","status":404}',
        404,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(tileFor(_assetId('two')), findsNothing);
    expect(tileFor(_assetId('sibling')), findsOneWidget);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await settle(tester);
    await tester.runAsync(() => recoveryRequested.future);
    expect(tileFor(_assetId('two')), findsNothing);
    final withheld = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items
        .map((item) => item.id)
        .toList();
    expect(withheld, [_assetId('sibling'), _assetId('new')]);
    recoveryThumbnail.complete(http.Response.bytes([1, 2, 3], 200));
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();
    final authorized = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items;
    expect(authorized.map((item) => item.id), [
      _assetId('two'),
      _assetId('sibling'),
      _assetId('new'),
    ]);
    expect(authorized.first.thumbhash, 'AQID');
    expect(authorized.first.thumb, isNotNull);
    client.close();
  });

  testWidgets('owner_album_contents_back_returns_to_albums', (tester) async {
    var contentsRequests = 0;
    final client = MockClient((request) async {
      if (request.url.path.endsWith('/assets')) {
        contentsRequests++;
        return page([asset('one')]);
      }
      return page([album('a1', 'Family')]);
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    await tapAndSettle(tester, find.text('Back to Albums'));

    expect(find.text('Family'), findsOneWidget);
    expect(contentsRequests, 1);
    expect(find.byType(StubeMediaGrid), findsNothing);
    client.close();
  });

  testWidgets('album_open_during_refresh_keeps_list_completion_and_rows', (
    tester,
  ) async {
    final refreshing = Completer<http.Response>();
    var listCalls = 0;
    final cursors = <String?>[];
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        listCalls++;
        cursors.add(request.url.queryParameters['cursor']);
        return listCalls == 1
            ? page([album('a1', 'Family')])
            : refreshing.future;
      }
      return page([asset('one')]);
    });
    await pump(tester, await session(tester, subject), client);
    await tapAndSettle(tester, find.text('Load albums'));
    await tester.tap(find.byTooltip('Refresh albums'));
    await tester.pump();
    await tester.tap(find.text('Family'));
    await tester.pump();
    await settle(tester);

    refreshing.complete(page([album('a2', 'Updated')], cursor: 'fresh-2'));
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tapAndSettle(tester, find.text('Back to Albums'));

    expect(find.text('Updated'), findsOneWidget);
    expect(find.byType(StubeLoading), findsNothing);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(listCalls, 3);
    expect(cursors, [null, null, 'fresh-2']);
    client.close();
  });

  testWidgets('album_open_during_pagination_keeps_page_and_cursor', (
    tester,
  ) async {
    final nextPage = Completer<http.Response>();
    final cursors = <String?>[];
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        final cursor = request.url.queryParameters['cursor'];
        cursors.add(cursor);
        if (cursor == null) {
          return page([album('a1', 'Family')], cursor: 'page-2');
        }
        if (cursor == 'page-2') return nextPage.future;
        return page([album('a3', 'Third')]);
      }
      return page([asset('one')]);
    });
    await pump(tester, await session(tester, subject), client);
    await tapAndSettle(tester, find.text('Load albums'));
    await tester.tap(find.text('Load more albums'));
    await tester.pump();
    await tester.tap(find.text('Family'));
    await tester.pump();
    await settle(tester);

    nextPage.complete(page([album('a2', 'Second')], cursor: 'page-3'));
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tapAndSettle(tester, find.text('Back to Albums'));

    expect(find.text('Family'), findsOneWidget);
    expect(find.text('Second'), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more albums'));
    expect(cursors, [null, 'page-2', 'page-3']);
    expect(find.text('Third'), findsOneWidget);
    client.close();
  });

  testWidgets('owner_album_contents_access_loss_clears_content', (
    tester,
  ) async {
    var contentsCall = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.contains('thumbnail')) {
        return http.Response.bytes([1], 200);
      }
      contentsCall++;
      return contentsCall == 1
          ? page([asset('one')], cursor: 'page-2')
          : http.Response(
              '{"type":"urn:stube:problem:not-found","title":"Album unavailable","status":404}',
              404,
              headers: {'content-type': 'application/problem+json'},
            );
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    expect(tileFor(_assetId('one')), findsOneWidget);
    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));

    expect(find.text('Album unavailable'), findsOneWidget);
    expect(tileFor(_assetId('one')), findsNothing);
    expect(find.byType(StubeMediaGrid), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    client.close();
  });

  testWidgets(
    'retained_grid_callback_cannot_open_after_contents_access_loss_and_back',
    (tester) async {
      final requests = <http.Request>[];
      var contentsCalls = 0;
      final client = MockClient((request) async {
        requests.add(request);
        if (request.url.path == '/api/photos/v1/albums') {
          return page([album('a1', 'Family')]);
        }
        if (request.url.path.endsWith('/assets')) {
          contentsCalls++;
          return contentsCalls == 1
              ? page([asset('one')])
              : http.Response(
                  '{"type":"urn:stube:problem:forbidden","title":"Album unavailable","status":403}',
                  403,
                  headers: {'content-type': 'application/problem+json'},
                );
        }
        if (request.url.path.contains('/thumbnail/')) {
          return http.Response.bytes([1, 2, 3], 200);
        }
        return http.Response('{}', 200);
      });
      await pump(tester, await session(tester, subject), client);
      await openAlbum(tester, 'Family');
      final retainedGrid = tester.widget<StubeMediaGrid>(
        find.byType(StubeMediaGrid),
      );
      final retainedOnOpen = retainedGrid.onOpen!;

      await tapAndSettle(tester, find.byTooltip('Refresh album contents'));
      expect(find.text('Album unavailable'), findsOneWidget);
      expect(find.byType(StubeMediaGrid), findsNothing);
      retainedOnOpen(StubeMediaItem(id: _assetId('one')));
      await tester.pump();
      expect(
        requests.where(
          (request) => request.url.path.endsWith('/thumbnail/preview'),
        ),
        isEmpty,
      );
      await tapAndSettle(tester, find.text('Back to Albums'));
      retainedOnOpen(StubeMediaItem(id: _assetId('one')));
      await tester.pump();

      expect(
        requests.where(
          (request) => request.url.path.endsWith('/thumbnail/preview'),
        ),
        isEmpty,
      );
      client.close();
    },
  );

  testWidgets('thumbnail_401_clears_pagination_and_refresh_recovers', (
    tester,
  ) async {
    final oldPage = Completer<http.Response>();
    final firstThumbnail = Completer<http.Response>();
    final thumbnailRequested = Completer<void>();
    final cursors = <String?>[];
    var contentsCalls = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        final cursor = request.url.queryParameters['cursor'];
        cursors.add(cursor);
        contentsCalls++;
        if (contentsCalls == 1) {
          return page([asset('one')], cursor: 'page-2');
        }
        if (cursor == 'page-2') return oldPage.future;
        if (contentsCalls == 3) {
          return page([asset('new')], cursor: 'fresh-next');
        }
        return page([asset('old')]);
      }
      if (request.url.path.contains('thumbnail')) {
        if (request.url.path.contains(_assetId('one').split(':').last)) {
          thumbnailRequested.complete();
          return firstThumbnail.future;
        }
        return http.Response.bytes([1], 200);
      }
      return http.Response.bytes([1], 200);
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => thumbnailRequested.future);

    final loadMore = find.text('Load more album contents');
    await tester.ensureVisible(loadMore);
    await tester.pump();
    await tester.tap(loadMore);
    await tester.pump();
    expect(find.text('Loading more album contents'), findsOneWidget);

    firstThumbnail.complete(
      http.Response(
        '{"type":"urn:stube:problem:step-up-required",'
        '"title":"Sign-in step-up required","status":401}',
        401,
        headers: {'content-type': 'application/problem+json'},
      ),
    );
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(find.text('Sign-in step-up required'), findsOneWidget);
    expect(find.text('Loading more album contents'), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    expect(tileFor(_assetId('one')), findsNothing);

    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));
    expect(tileFor(_assetId('new')), findsOneWidget);
    oldPage.complete(page([asset('stale')], cursor: 'stale-next'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(tileFor(_assetId('new')), findsOneWidget);
    expect(tileFor(_assetId('stale')), findsNothing);
    expect(find.text('Load more album contents'), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(cursors, [null, 'page-2', null, 'fresh-next']);
    expect(tileFor(_assetId('old')), findsOneWidget);
    client.close();
  });

  testWidgets('inherited_retry_after_waits_then_enables_contents_retry', (
    tester,
  ) async {
    var now = DateTime(2026, 1, 1);
    DateTime? deadline;
    var contentsCalls = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) {
        contentsCalls++;
        return page([]);
      }
      return http.Response.bytes([1], 200);
    });
    await pump(
      tester,
      await session(tester, subject),
      client,
      now: () => now,
      retryDeadline: (_) => deadline,
    );
    await tapAndSettle(tester, find.text('Load albums'));
    deadline = now.add(const Duration(seconds: 30));
    await tester.tap(find.text('Family'));
    await tester.pump();
    await settle(tester);

    expect(contentsCalls, 0);
    expect(find.text('Try again later'), findsOneWidget);
    expect(find.text('No photos in this album'), findsNothing);
    final retry = find.widgetWithText(TextButton, 'Retry');
    expect(tester.widget<TextButton>(retry).onPressed, isNull);

    now = deadline.add(const Duration(seconds: 2));
    await tester.pump(const Duration(seconds: 31));
    expect(tester.widget<TextButton>(retry).onPressed, isNotNull);
    await tapAndSettle(tester, find.text('Retry'));
    expect(contentsCalls, 1);
    expect(find.text('No photos in this album'), findsOneWidget);
    client.close();
  });

  testWidgets('back_during_inherited_retry_wait_disposes_contents_timer', (
    tester,
  ) async {
    var now = DateTime(2026, 1, 1);
    DateTime? deadline;
    var contentsCalls = 0;
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (request.url.path.endsWith('/assets')) contentsCalls++;
      return page([]);
    });
    await pump(
      tester,
      await session(tester, subject),
      client,
      now: () => now,
      retryDeadline: (_) => deadline,
    );
    await tapAndSettle(tester, find.text('Load albums'));
    deadline = now.add(const Duration(seconds: 30));
    await tester.tap(find.text('Family'));
    await tester.pump();
    await settle(tester);
    await tapAndSettle(tester, find.text('Back to Albums'));
    now = deadline.add(const Duration(seconds: 2));
    await tester.pump(const Duration(seconds: 31));

    expect(find.text('Family'), findsOneWidget);
    expect(contentsCalls, 0);
    expect(tester.takeException(), isNull);
    client.close();
  });

  testWidgets(
    'album_change_clears_contents_before_first_page_and_ignores_late_results',
    (tester) async {
      final laterPage = Completer<http.StreamedResponse>();
      final oldThumbnailRequested = Completer<void>();
      final oldThumbnailCanceled = Completer<void>();
      final oldThumbnailBody = StreamController<List<int>>(
        onCancel: () => oldThumbnailCanceled.complete(),
      );
      var firstAlbumPage = true;
      final client = _StreamingClient((request) async {
        if (request.url.path == '/api/photos/v1/albums') {
          return _stream(page([album('a1', 'Family'), album('a2', 'Travel')]));
        }
        if (request.url.path.endsWith('/assets')) {
          if (request.url.pathSegments.contains(
            '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a2',
          )) {
            return _stream(page([asset('new')]));
          }
          if (firstAlbumPage) {
            firstAlbumPage = false;
            return _stream(page([asset('old')], cursor: 'old-next'));
          }
          return laterPage.future;
        }
        if (request.url.path.endsWith(
          '/${_assetId('old').split(':').last}/thumbnail/thumb',
        )) {
          oldThumbnailRequested.complete();
          return http.StreamedResponse(oldThumbnailBody.stream, 200);
        }
        return _stream(http.Response.bytes([1], 200));
      });
      await pump(tester, await session(tester, subject), client);
      await openAlbum(tester, 'Family');
      await tester.runAsync(() => oldThumbnailRequested.future);
      final loadMore = find.text('Load more album contents');
      await tester.ensureVisible(loadMore);
      await tester.pump();
      await tester.tap(loadMore);
      await tester.pump();
      expect(find.text('Loading more album contents'), findsOneWidget);

      await tapAndSettle(tester, find.text('Back to Albums'));
      await tapAndSettle(tester, find.text('Travel'));
      expect(tileFor(_assetId('old')), findsNothing);
      expect(tileFor(_assetId('new')), findsOneWidget);

      laterPage.complete(
        _stream(
          http.Response(
            '{"type":"urn:stube:problem:unavailable",'
            '"title":"Stale album error","status":503}',
            503,
            headers: {'content-type': 'application/problem+json'},
          ),
        ),
      );
      oldThumbnailBody.add([9, 8, 7]);
      await oldThumbnailBody.close();
      await tester.runAsync(() => oldThumbnailCanceled.future);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 25)),
      );
      await settle(tester);

      expect(tileFor(_assetId('new')), findsOneWidget);
      expect(tileFor(_assetId('old')), findsNothing);
      expect(tileFor(_assetId('stale')), findsNothing);
      expect(find.text('Stale album error'), findsNothing);
      expect(mediaItems(tester).map((item) => item.id), [_assetId('new')]);
      client.close();
    },
  );

  testWidgets('old_family_page_success_is_ignored_while_travel_loads', (
    tester,
  ) async {
    final oldFamilyPage = Completer<http.Response>();
    final travelPage = Completer<http.Response>();
    final oldFamilyPageRequested = Completer<void>();
    final travelPageRequested = Completer<void>();
    final oldCursors = <String?>[];
    final client = MockClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family'), album('a2', 'Travel')]);
      }
      if (request.url.path.endsWith('/assets')) {
        final cursor = request.url.queryParameters['cursor'];
        if (request.url.pathSegments.contains(
          '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a2',
        )) {
          travelPageRequested.complete();
          return travelPage.future;
        }
        oldCursors.add(cursor);
        if (cursor == null) {
          return page([asset('old')], cursor: 'family-next');
        }
        oldFamilyPageRequested.complete();
        return oldFamilyPage.future;
      }
      return http.Response.bytes([1], 200);
    });
    await pump(tester, await session(tester, subject), client);
    await openAlbum(tester, 'Family');

    final loadMore = find.text('Load more album contents');
    await tester.ensureVisible(loadMore);
    await tester.pump();
    await tester.tap(loadMore);
    await tester.pump();
    await tester.runAsync(() => oldFamilyPageRequested.future);
    await tapAndSettle(tester, find.text('Back to Albums'));
    await tester.ensureVisible(find.text('Travel'));
    await tester.pump();
    await tester.tap(find.text('Travel'));
    await tester.pump();
    await tester.runAsync(() => travelPageRequested.future);

    oldFamilyPage.complete(page([asset('stale')], cursor: 'stale-next'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(find.text('Loading album contents'), findsOneWidget);
    expect(tileFor(_assetId('old')), findsNothing);
    expect(tileFor(_assetId('stale')), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    expect(oldCursors, [null, 'family-next']);

    travelPage.complete(page([asset('new')], cursor: 'travel-next'));
    await settle(tester);
    expect(tileFor(_assetId('new')), findsOneWidget);
    expect(tileFor(_assetId('old')), findsNothing);
    expect(tileFor(_assetId('stale')), findsNothing);
    expect(find.text('Load more album contents'), findsOneWidget);
    client.close();
  });

  testWidgets(
    'session_switch_discards_album_returns_to_new_owner_list_without_auto_open',
    (tester) async {
      final firstResponse = Completer<http.Response>();
      var selected = await session(tester, subject);
      final second = await session(tester, 'stube:identity:account:sam');
      var authFailures = 0;
      final requests = <http.Request>[];
      final client = MockClient((request) async {
        requests.add(request);
        if (request.url.path == '/api/photos/v1/albums') {
          return page([album('a1', 'Family')]);
        }
        if (request.url.path.endsWith('/assets')) return firstResponse.future;
        return http.Response.bytes([1], 200);
      });
      await pump(
        tester,
        selected,
        client,
        isActive: (session) => identical(session, selected),
        onAuthenticationFailure: (_) async => authFailures++,
      );
      await tapAndSettle(tester, find.text('Load albums'));
      await settle(tester);
      await tester.tap(find.text('Family'));
      await tester.pump();
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      selected = second;
      await pump(
        tester,
        second,
        client,
        isActive: (session) => identical(session, selected),
      );
      firstResponse.complete(page([asset('stale')]));
      await tester.pump();

      expect(find.text('Load albums'), findsOneWidget);
      expect(tileFor(_assetId('stale')), findsNothing);
      expect(
        requests.where((r) => r.url.path.endsWith('/assets')),
        hasLength(1),
      );
      expect(authFailures, 0);
      client.close();
    },
  );

  testWidgets('late_thumbnail_after_album_or_session_change_is_ignored', (
    tester,
  ) async {
    final thumbnailRequested = Completer<void>();
    final canceled = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () => canceled.complete(),
    );
    var active = await session(tester, subject);
    final replacement = await session(tester, 'stube:identity:account:sam');
    final client = _StreamingClient((request) async {
      if (request.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (request.url.path.endsWith('/assets')) {
        return _stream(page([asset('one')]));
      }
      thumbnailRequested.complete();
      return http.StreamedResponse(body.stream, 200, request: request);
    });
    await pump(
      tester,
      active,
      client,
      isActive: (session) => identical(session, active),
    );
    await openAlbum(tester, 'Family');
    await tester.runAsync(() => thumbnailRequested.future);
    active = replacement;
    await pump(
      tester,
      replacement,
      client,
      isActive: (session) => identical(session, active),
    );
    await tester.pump();
    body.add([1, 2, 3]);
    await body.close();
    await tester.runAsync(() => canceled.future);
    await tester.pump();
    await tester.pump();

    expect(tileFor(_assetId('one')), findsNothing);
    expect(find.byType(StubeMediaGrid), findsNothing);
    client.close();
  });

  const previewPng =
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEX/AAAZ4gk3AAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==';
  http.Response previewImage() =>
      http.Response.bytes(base64Decode(previewPng), 200);
  http.Response previewProblem(String type, String title, int status) =>
      http.Response(
        jsonEncode({'type': type, 'title': title, 'status': status}),
        status,
        headers: {'content-type': 'application/problem+json'},
      );
  Image previewWidget(WidgetTester t) => t.widget<Image>(
    find.byWidgetPredicate(
      (w) => w is Image && w.semanticLabel == 'Photo preview',
    ),
  );
  Future<void> openPreview(WidgetTester t, [String key = 'one']) async =>
      tapAndSettle(t, tileFor(_assetId(key)));
  List<Map<String, Object?>> scrollAssets(int first, int count) =>
      List.generate(count, (index) => asset('scroll-${first + index}'));
  http.Client previewClient({
    FutureOr<http.Response> Function(int)? contents,
    FutureOr<http.Response> Function(int)? preview,
    List<http.Request>? requests,
    String Function()? title,
  }) {
    var pageCall = 0, previewCall = 0;
    return MockClient((r) async {
      requests?.add(r);
      if (r.url.path == '/api/photos/v1/albums') {
        return page([album('a1', title?.call() ?? 'Family')]);
      }
      if (r.url.path.endsWith('/assets')) {
        return await contents?.call(++pageCall) ?? page([asset('one')]);
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        return await preview?.call(++previewCall) ?? previewImage();
      }
      return previewImage();
    });
  }

  Future<void> startPreviewTest(WidgetTester t, http.Client client) async {
    await pump(t, await session(t, subject), client);
    await openAlbum(t, 'Family');
  }

  Future<void> siblingThumbnailStepUpInvalidatesPreview(
    WidgetTester t, {
    required bool holdPreview,
  }) async {
    final stepUp = Completer<http.StreamedResponse>();
    final stepUpRequested = Completer<void>();
    final previewStarted = Completer<void>();
    final previewCanceled = Completer<void>();
    final previewBody = StreamController<List<int>>(
      onCancel: () {
        if (!previewCanceled.isCompleted) previewCanceled.complete();
      },
    );
    var sessionActive = true, authFailures = 0;
    final client = _StreamingClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (r.url.path.endsWith('/assets')) {
        return _stream(page([asset('one'), asset('two')]));
      }
      if (r.url.path.endsWith('/thumbnail/thumb') &&
          r.url.path.contains(_assetId('one').split(':').last)) {
        stepUpRequested.complete();
        return stepUp.future;
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        if (!r.url.path.contains(_assetId('two').split(':').last)) {
          return _stream(previewImage());
        }
        if (holdPreview) {
          previewStarted.complete();
          return http.StreamedResponse(previewBody.stream, 200, request: r);
        }
        return _stream(previewImage());
      }
      return _stream(previewImage());
    });
    final active = await session(t, subject);
    await pump(
      t,
      active,
      client,
      isActive: (_) => sessionActive,
      onAuthenticationFailure: (_) async => authFailures++,
    );
    await openAlbum(t, 'Family');
    await t.runAsync(() => stepUpRequested.future);
    MemoryImage? previewProvider;
    if (holdPreview) {
      await openPreview(t, 'two');
      await t.runAsync(() => previewStarted.future);
    } else {
      await openPreview(t, 'two');
      await settle(
        t,
        done: () =>
            find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
      );
      previewProvider = previewWidget(t).image as MemoryImage;
      expect(t.binding.imageCache.containsKey(previewProvider), isTrue);
    }
    stepUp.complete(
      _stream(
        previewProblem(
          'urn:stube:problem:step-up-required',
          'Sign-in step-up required',
          401,
        ),
      ),
    );
    if (holdPreview) {
      await t.runAsync(
        () => previewCanceled.future.timeout(const Duration(seconds: 1)),
      );
      unawaited(previewBody.close());
    }
    await settle(t);
    await t.pump();
    expect(find.text('Still preview'), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(find.text('Sign-in step-up required'), findsOneWidget);
    expect(find.text('Back to album contents'), findsOneWidget);
    if (previewProvider != null) {
      expect(t.binding.imageCache.containsKey(previewProvider), isFalse);
    }
    expect(sessionActive, isTrue);
    expect(authFailures, 0);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(find.text('Back to Albums'), findsOneWidget);
    client.close();
  }

  testWidgets(
    'sibling_thumbnail_step_up_invalidates_pending_preview',
    (t) => siblingThumbnailStepUpInvalidatesPreview(t, holdPreview: true),
  );

  testWidgets(
    'sibling_thumbnail_step_up_invalidates_visible_preview',
    (t) => siblingThumbnailStepUpInvalidatesPreview(t, holdPreview: false),
  );

  testWidgets(
    'held_preview_keeps_first_tile_selection_until_back_cancels_body',
    (t) async {
      final previewStarted = Completer<void>();
      final bodyCanceled = Completer<void>();
      final body = StreamController<List<int>>(
        onCancel: () {
          if (!bodyCanceled.isCompleted) bodyCanceled.complete();
        },
      );
      final previewRequests = <String>[];
      final client = _StreamingClient((r) async {
        if (r.url.path == '/api/photos/v1/albums') {
          return _stream(page([album('a1', 'Family')]));
        }
        if (r.url.path.endsWith('/assets')) {
          return _stream(page([asset('one'), asset('two')]));
        }
        if (r.url.path.endsWith('/thumbnail/preview')) {
          previewRequests.add(r.url.path);
          previewStarted.complete();
          return http.StreamedResponse(body.stream, 200, request: r);
        }
        return _stream(previewImage());
      });
      await startPreviewTest(t, client);
      final grid = t.widget<StubeMediaGrid>(find.byType(StubeMediaGrid));
      grid.onOpen!(StubeMediaItem(id: _assetId('one')));
      await t.pump();
      await t.runAsync(() => previewStarted.future);

      grid.onOpen!(StubeMediaItem(id: _assetId('two')));
      await t.pump();
      expect(previewRequests, hasLength(1));
      expect(previewRequests.single, contains(_assetId('one').split(':').last));

      await tapAndSettle(t, find.text('Back to album contents'));
      await t.runAsync(
        () => bodyCanceled.future.timeout(const Duration(seconds: 1)),
      );
      unawaited(body.close());
      await settle(t);
      expect(find.text('Still preview'), findsNothing);
      expect(find.bySemanticsLabel('Photo preview'), findsNothing);
      client.close();
    },
  );

  Future<void> waitForStill(WidgetTester t) => settle(
    t,
    done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
  );

  testWidgets('album_favourites', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([
        {...asset('one'), 'favourite': true},
        asset('two'),
        {...asset('sibling'), 'favourite': true},
      ]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    final count = requests.length;
    await tapAndSettle(t, find.byTooltip('Show favourites only'));
    expect(requests, hasLength(count));
    expect(tileFor(_assetId('two')), findsNothing);
    await openPreview(t);
    await waitForStill(t);
    expect(find.text('Photo 1 of 2 loaded'), findsOneWidget);
    await tapAndSettle(t, find.byTooltip('Next photo'));
    await waitForStill(t);
    expect(find.text('Photo 2 of 2 loaded'), findsOneWidget);
    expect(
      requests.last.url.path,
      contains(_assetId('sibling').split(':').last),
    );
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(tileFor(_assetId('two')), findsNothing);
    await tapAndSettle(t, find.byTooltip('Show all items'));
    expect(tileFor(_assetId('two')), findsOneWidget);
  });

  testWidgets('album_favourites_more', (t) async {
    final client = previewClient(
      contents: (call) => call == 1
          ? page([asset('one')], cursor: 'more')
          : page([
              {...asset('two'), 'favourite': true},
            ]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await tapAndSettle(t, find.byTooltip('Show favourites only'));
    expect(find.text('No favourites in loaded items'), findsOneWidget);
    await tapAndSettle(t, find.text('Load more album contents'));
    expect(tileFor(_assetId('one')), findsNothing);
    expect(tileFor(_assetId('two')), findsOneWidget);
  });

  testWidgets('album_tile_labels', (t) async {
    final client = previewClient(
      contents: (_) => page([
        {...asset('one'), 'favourite': true, 'has_motion': true},
        {...asset('two'), 'kind': 'video', 'duration_ms': 65000},
        {...asset('sibling'), 'taken_local': ''},
      ]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    expect(
      find.bySemanticsLabel(
        'Photo 1, 2026-01-01 00:00, motion photo, favourite',
      ),
      findsOneWidget,
    );
    expect(
      find.bySemanticsLabel(
        'Item 2, 2026-01-01 00:00, video, 1 minute 5 seconds',
      ),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Photo 3'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('stube:photos:')), findsNothing);
    expect(find.byIcon(Icons.motion_photos_on), findsOneWidget);
    expect(find.text('1:05'), findsOneWidget);
    await tapAndSettle(
      t,
      find.bySemanticsLabel(
        'Photo 1, 2026-01-01 00:00, motion photo, favourite',
      ),
    );
    await waitForStill(t);
  });

  testWidgets('album_preview_more', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (call) => switch (call) {
        1 => page([asset('one')], cursor: 'more'),
        2 => previewProblem('urn:stube:problem:unavailable', 'Try again', 503),
        _ => page([asset('one'), asset('two')], cursor: 'later'),
      },
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    final image = previewWidget(t).image;
    final more = find.text('Load more album contents');
    await tapAndSettle(t, find.text('Remove from album'));
    expect(more, findsNothing);
    await tapAndSettle(t, find.text('Cancel'));
    await tapAndSettle(t, more);
    expect(previewWidget(t).image, same(image));
    await tapAndSettle(t, find.text('Retry'));
    expect(previewWidget(t).image, same(image));
    expect(find.text('Photo 1 of 2 loaded'), findsOneWidget);
    expect(more, findsNothing);
    expect(
      requests
          .where((r) => r.url.path.endsWith('/assets'))
          .map((r) => r.url.queryParameters['cursor']),
      [null, 'more', 'more'],
    );
    expect(
      requests.where((r) => r.url.path.endsWith('/thumbnail/preview')),
      hasLength(1),
    );
    await tapAndSettle(t, find.byTooltip('Next photo'));
    await waitForStill(t);
    expect(more, findsOneWidget);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(tileFor(_assetId('two')), findsOneWidget);
  });

  testWidgets('album_preview_more_denied', (t) async {
    final client = previewClient(
      contents: (call) => call == 1
          ? page([
              {...asset('one'), 'favourite': true},
            ], cursor: 'more')
          : previewProblem('urn:stube:problem:forbidden', 'Denied', 403),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await tapAndSettle(t, find.byTooltip('Show favourites only'));
    await openPreview(t);
    await waitForStill(t);
    await tapAndSettle(t, find.text('Load more album contents'));
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(find.text('Photo 1 of 1 loaded'), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(find.bySemanticsLabel('Photo 1, 2026-01-01 00:00'), findsNothing);
    expect(find.byTooltip('Show all items'), findsNothing);
    expect(tileFor(_assetId('one')), findsNothing);
  });

  testWidgets('album_keyboard_pan', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([asset('one'), asset('two')]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    Future<void> press(LogicalKeyboardKey key) async {
      await t.sendKeyEvent(key);
      await t.pumpAndSettle();
    }

    Focus.of(t.element(find.text('Zoom in'))).requestFocus();
    await t.pumpAndSettle();
    await press(LogicalKeyboardKey.enter);
    expect(Focus.of(t.element(find.text('Reset zoom'))).hasFocus, isTrue);
    final image = find.byWidget(previewWidget(t));
    final center = t.getTopLeft(image);
    final size = t.getSize(image);
    final count = requests.length;
    await press(LogicalKeyboardKey.arrowRight);
    expect(find.text('Photo 1 of 2 loaded'), findsOneWidget);
    expect(t.getTopLeft(image).dx, closeTo(center.dx - size.width / 4, 0.01));
    await press(LogicalKeyboardKey.arrowDown);
    expect(t.getTopLeft(image).dy, closeTo(center.dy - size.height / 4, 0.01));
    await press(LogicalKeyboardKey.arrowRight);
    final edge = t.getTopLeft(image);
    await press(LogicalKeyboardKey.arrowRight);
    expect(t.getTopLeft(image), edge);
    await press(LogicalKeyboardKey.arrowLeft);
    await press(LogicalKeyboardKey.arrowLeft);
    await press(LogicalKeyboardKey.arrowUp);
    expect(t.getTopLeft(image), center);
    expect(requests, hasLength(count));
    await press(LogicalKeyboardKey.space);
    await press(LogicalKeyboardKey.arrowRight);
    await waitForStill(t);
    expect(find.text('Photo 2 of 2 loaded'), findsOneWidget);
  });

  testWidgets('album_zoom_at_tap', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(requests: requests);
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    final image = find.byWidget(previewWidget(t));
    final count = requests.length;
    final box = t.renderObject<RenderBox>(image);
    final center = box.size.center(Offset.zero);
    final detail = center + const Offset(-60, -45);
    final target = box.localToGlobal(detail);
    final original = box.localToGlobal(Offset.zero);
    Future<void> doubleTap() async {
      await t.tapAt(target);
      await t.pump(const Duration(milliseconds: 100));
      await t.tapAt(target);
      await t.pumpAndSettle();
    }

    await doubleTap();
    expect(find.text('Reset zoom'), findsOneWidget);
    expect((box.localToGlobal(detail) - target).distance, lessThan(0.01));
    expect((box.localToGlobal(center) - target).distance, closeTo(150, 0.01));
    await doubleTap();
    expect(box.localToGlobal(Offset.zero), original);
    await t.tap(find.text('Zoom in'));
    await t.pumpAndSettle();
    expect(find.text('Reset zoom'), findsOneWidget);
    expect(box.localToGlobal(center), original + center);
    expect(requests, hasLength(count));
  });

  testWidgets('album_preview_zoom', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([asset('one'), asset('two')]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    final image = find.byWidget(previewWidget(t));
    final before = t.getTopLeft(image);
    final count = requests.length;
    await tapAndSettle(t, find.text('Zoom in'));
    final zoomed = t.getTopLeft(image);
    expect(zoomed.dx, lessThan(before.dx));
    await t.fling(image, const Offset(-100, 0), 900);
    await t.pumpAndSettle();
    expect(t.getTopLeft(image).dx, lessThan(zoomed.dx));
    expect(find.text('Photo 1 of 2 loaded'), findsOneWidget);
    await tapAndSettle(t, find.text('Reset zoom'));
    expect(t.getTopLeft(image).dx, before.dx);
    await t.tap(image);
    await t.pump(const Duration(milliseconds: 100));
    await t.tap(image);
    await t.pumpAndSettle();
    expect(find.text('Reset zoom'), findsOneWidget);
    expect(requests, hasLength(count));
    await tapAndSettle(t, find.byTooltip('Next photo'));
    await waitForStill(t);
    expect(find.text('Photo 2 of 2 loaded'), findsOneWidget);
    expect(find.text('Zoom in'), findsOneWidget);
  });

  testWidgets('album_preview_swipes', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([asset('one'), asset('two')], cursor: 'more'),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    Future<void> swipe(Offset offset) async {
      await t.fling(find.byWidget(previewWidget(t)), offset, 900);
      await t.pump();
      await waitForStill(t);
    }

    const left = Offset(-120, 0);
    await swipe(const Offset(0, -80));
    await swipe(-left);
    expect(find.byTooltip('Previous photo'), findsNothing);
    await swipe(left);
    expect(find.byTooltip('Previous photo'), findsOneWidget);
    await swipe(left);
    await swipe(-left);
    expect(find.byTooltip('Next photo'), findsOneWidget);
    await tapAndSettle(t, find.text('Remove from album'));
    await swipe(left);
    expect(find.text('Cancel'), findsOneWidget);
    expect(requests.where((r) => r.url.path.endsWith('/assets')), hasLength(1));
    expect(
      requests.where((r) => r.url.path.endsWith('/thumbnail/preview')),
      hasLength(3),
    );
  });

  for (final home in [true, false]) {
    testWidgets('album_preview_refresh_boundary ${home ? "Home" : "End"}', (
      t,
    ) async {
      final refresh = Completer<http.Response>();
      final client = previewClient(
        contents: (call) => call == 1
            ? page([
                for (final key in ['one', 'two'])
                  {...asset(key), 'favourite': true},
              ])
            : refresh.future,
      );
      addTearDown(client.close);
      await startPreviewTest(t, client);
      await tapAndSettle(t, find.byTooltip('Show favourites only'));
      await t.tap(find.byTooltip('Refresh album contents'));
      await t.pump();
      await openPreview(t, home ? 'one' : 'two');
      await waitForStill(t);
      refresh.complete(
        page([
          {...asset('one'), 'favourite': !home},
          {...asset('two'), 'favourite': home},
        ]),
      );
      await settle(t);
      expect(find.text('Photo 1 of 1 loaded'), findsNothing);
      await t.sendKeyEvent(
        home ? LogicalKeyboardKey.home : LogicalKeyboardKey.end,
      );
      await t.pump();
      await waitForStill(t);
      expect(find.text('Photo 1 of 1 loaded'), findsOneWidget);
    });
  }

  testWidgets('album_preview_home_end', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([
        asset('old'),
        for (final name in ['one', 'two', 'sibling'])
          {...asset(name), 'favourite': true},
        {...asset('new'), 'kind': 'video', 'favourite': true},
      ], cursor: 'more'),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await tapAndSettle(t, find.byTooltip('Show favourites only'));
    await openPreview(t);
    await waitForStill(t);
    for (final key in [LogicalKeyboardKey.end, LogicalKeyboardKey.home]) {
      await t.sendKeyEvent(key);
      await t.pump();
      await waitForStill(t);
      final position = key == LogicalKeyboardKey.end ? 3 : 1;
      expect(find.text('Photo $position of 3 loaded'), findsOneWidget);
      await t.sendKeyEvent(key);
      await t.pumpAndSettle();
    }
    expect(requests.where((r) => r.url.path.endsWith('/assets')), hasLength(1));
    expect(
      requests
          .where((r) => r.url.path.endsWith('/thumbnail/preview'))
          .map((r) => r.url.pathSegments.reversed.elementAt(2)),
      ['one', 'sibling', 'one'].map((key) => _assetId(key).split(':').last),
    );
  });

  testWidgets('album_preview_steps_in_loaded_order', (t) async {
    final requests = <http.Request>[];
    final client = previewClient(
      requests: requests,
      contents: (_) => page([
        asset('one'),
        {...asset('sibling'), 'kind': 'video'},
        asset('two'),
      ], cursor: 'more'),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    final position = find.text('Photo 1 of 2 loaded');
    expect(position, findsOneWidget);
    expect(
      find.ancestor(
        of: position,
        matching: find.byWidgetPredicate(
          (w) => w is Semantics && w.properties.liveRegion == true,
        ),
      ),
      findsOneWidget,
    );
    final next = find.byTooltip('Next photo');
    final previous = find.byTooltip('Previous photo');
    expect(previous, findsNothing);
    final stale = t
        .widget<IconButton>(
          find.ancestor(of: next, matching: find.byType(IconButton)),
        )
        .onPressed!;
    final first = previewWidget(t).image;
    await tapAndSettle(t, find.text('Remove from album'));
    expect(next, findsNothing);
    stale();
    await t.sendKeyEvent(LogicalKeyboardKey.end);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await t.pump();
    expect(previewWidget(t).image, same(first));
    await tapAndSettle(t, find.text('Cancel'));
    await tapAndSettle(t, next);
    await waitForStill(t);
    expect(next, findsNothing);
    expect(previous, findsOneWidget);
    expect(find.text('Photo 2 of 2 loaded'), findsOneWidget);
    expect(t.binding.imageCache.containsKey(first), isFalse);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await t.pump();
    await waitForStill(t);
    expect(previous, findsNothing);
    expect(position, findsOneWidget);
    expect(requests.where((r) => r.url.path.endsWith('/assets')), hasLength(1));
    expect(
      requests
          .where((r) => r.url.path.endsWith('/thumbnail/preview'))
          .map((r) => r.url.pathSegments.reversed.elementAt(2)),
      ['one', 'two', 'one'].map((key) => _assetId(key).split(':').last),
    );
  });

  testWidgets('album_touch_then_keyboard', (t) async {
    final client = previewClient(
      contents: (_) => page([asset('one'), asset('two')]),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    await t.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await t.pumpAndSettle();
    await waitForStill(t);
    expect(find.text('Photo 2 of 2 loaded'), findsOneWidget);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pumpAndSettle();
    expect(find.text('Back to album contents'), findsNothing);
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<StubeMediaTile>()
          ?.item
          .id,
      _assetId('one'),
    );
  });

  testWidgets('album_preview_capture_time', (t) async {
    final requests = <http.Request>[];
    final pending = Completer<http.Response>();
    final client = previewClient(
      requests: requests,
      contents: (_) => page([
        asset('one'),
        {...asset('two'), 'taken_local': '2025-12-31 9:17:59.123'},
      ]),
      preview: (call) => call == 1 ? previewImage() : pending.future,
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    expect(find.text('Taken 2026-01-01 00:00'), findsOneWidget);
    await t.tap(find.byTooltip('Next photo'));
    await t.pump();
    expect(find.textContaining('Taken '), findsNothing);
    pending.complete(previewImage());
    await waitForStill(t);
    expect(find.text('Taken 2025-12-31 09:17'), findsOneWidget);
    for (final id in ['one', 'two']) {
      final local = _assetId(id).split(':').last;
      expect(
        requests.where((r) => r.url.path.endsWith('/assets/$local')),
        isEmpty,
      );
    }
  });

  testWidgets('album_preview_step_denial_clears_selection', (t) async {
    final client = previewClient(
      contents: (_) => page([
        {...asset('one'), 'has_motion': true},
        asset('two'),
      ]),
      preview: (call) => call == 2
          ? previewProblem('urn:stube:problem:forbidden', 'Denied', 403)
          : previewImage(),
    );
    addTearDown(client.close);
    await startPreviewTest(t, client);
    await openPreview(t);
    await waitForStill(t);
    expect(find.text('Motion photo · Still image only'), findsOneWidget);
    await tapAndSettle(t, find.byTooltip('Next photo'));
    await settle(
      t,
      done: () => find.text('Preview unavailable').evaluate().isNotEmpty,
    );
    expect(find.text('Motion photo · Still image only'), findsNothing);
    expect(find.text('Zoom in'), findsNothing);
    expect(find.text('Reset zoom'), findsNothing);
    expect(find.textContaining('Taken '), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(find.textContaining(' of 2 loaded'), findsNothing);
    expect(find.byTooltip('Previous photo'), findsNothing);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(tileFor(_assetId('two')), findsNothing);
    await openPreview(t);
    await waitForStill(t);
    expect(find.byTooltip('Next photo'), findsNothing);
    expect(find.text('Photo 1 of 1 loaded'), findsOneWidget);
  });

  testWidgets('preview_unavailable_ignores_stale_tile_callback_until_back', (
    t,
  ) async {
    var previewCalls = 0;
    final client = previewClient(
      contents: (_) => page([asset('one'), asset('two')]),
      preview: (_) => ++previewCalls == 1
          ? previewProblem('urn:stube:problem:forbidden', 'Denied', 403)
          : previewImage(),
    );
    await startPreviewTest(t, client);
    final grid = t.widget<StubeMediaGrid>(find.byType(StubeMediaGrid));
    await openPreview(t, 'one');
    await settle(
      t,
      done: () => find.text('Preview unavailable').evaluate().isNotEmpty,
    );

    grid.onOpen!(StubeMediaItem(id: _assetId('two')));
    await t.pump();
    expect(previewCalls, 1);
    expect(find.text('Preview unavailable'), findsOneWidget);

    await tapAndSettle(t, find.text('Back to album contents'));
    await openPreview(t, 'two');
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    expect(previewCalls, 2);
    client.close();
  });

  testWidgets('saved_preview_retry_claims_once_and_back_cancels_held_body', (
    t,
  ) async {
    final retryBodyStarted = Completer<void>();
    final bodyCanceled = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () {
        if (!bodyCanceled.isCompleted) bodyCanceled.complete();
      },
    );
    final previewRequests = <String>[];
    final client = _StreamingClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (r.url.path.endsWith('/assets')) {
        return _stream(page([asset('one'), asset('two')]));
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        previewRequests.add(r.url.path);
        if (previewRequests.length == 1) {
          return _stream(
            previewProblem(
              'urn:stube:problem:internal',
              'Temporary failure',
              503,
            ),
          );
        }
        retryBodyStarted.complete();
        return http.StreamedResponse(body.stream, 200, request: r);
      }
      return _stream(previewImage());
    });
    await startPreviewTest(t, client);
    await openPreview(t, 'one');
    await settle(
      t,
      done: () => find.text('Temporary failure').evaluate().isNotEmpty,
    );
    final retry = t
        .widget<StubeProblemView>(find.byType(StubeProblemView))
        .onRetry!;

    retry();
    await t.pump();
    await t.runAsync(() => retryBodyStarted.future);
    retry();
    await t.pump();
    await t.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 40)),
    );
    expect(previewRequests, hasLength(2));
    expect(previewRequests.last, contains(_assetId('one').split(':').last));

    await tapAndSettle(t, find.text('Back to album contents'));
    await t.runAsync(
      () => bodyCanceled.future.timeout(const Duration(seconds: 1)),
    );
    unawaited(body.close());
    await settle(t);
    expect(find.text('Still preview'), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    client.close();
  });

  testWidgets('saved_preview_retry_cannot_act_on_a_newer_selection', (t) async {
    final previewRequests = <String>[];
    final client = _StreamingClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (r.url.path.endsWith('/assets')) {
        return _stream(page([asset('one'), asset('two')]));
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        previewRequests.add(r.url.path);
        if (previewRequests.length == 1) {
          return _stream(
            previewProblem(
              'urn:stube:problem:internal',
              'Temporary failure',
              503,
            ),
          );
        }
        return _stream(previewImage());
      }
      return _stream(previewImage());
    });
    await startPreviewTest(t, client);
    await openPreview(t, 'one');
    await settle(
      t,
      done: () => find.text('Temporary failure').evaluate().isNotEmpty,
    );
    final oldRetry = t
        .widget<StubeProblemView>(find.byType(StubeProblemView))
        .onRetry!;

    await tapAndSettle(t, find.text('Back to album contents'));
    await openPreview(t, 'two');
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    oldRetry();
    await t.pump();
    await t.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 40)),
    );
    expect(previewRequests, hasLength(2));
    expect(previewRequests.last, contains(_assetId('two').split(':').last));
    expect(find.bySemanticsLabel('Photo preview'), findsOneWidget);
    client.close();
  });

  testWidgets('owner_album_still_preview_uses_authenticated_preview_rendition', (
    t,
  ) async {
    final requests = <http.Request>[],
        client = previewClient(requests: requests);
    final active = await session(t, subject);
    await pump(t, active, client);
    await openAlbum(t, 'Family');
    await openPreview(t);
    final r = requests.singleWhere(
      (r) => r.url.path.endsWith('/thumbnail/preview'),
    );
    expect(
      r.url.path,
      '/api/photos/v1/assets/${_assetId('one').split(':').last}/thumbnail/preview',
    );
    expect(r.url.queryParameters['v'], 'v1');
    expect(r.headers['authorization'], 'Bearer $accessToken');
    client.close();
  });

  testWidgets('preview_refresh_changed_version_closes_and_evicts_image', (
    t,
  ) async {
    final refreshRequested = Completer<void>();
    final replacement = Completer<http.Response>();
    var contentsCalls = 0;
    final client = MockClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (r.url.path.endsWith('/assets')) {
        if (++contentsCalls == 1) return page([asset('one')]);
        refreshRequested.complete();
        return replacement.future;
      }
      return previewImage();
    });
    await startPreviewTest(t, client);
    final refresh = t
        .widgetList<IconButton>(find.byType(IconButton))
        .singleWhere((button) => button.tooltip == 'Refresh album contents')
        .onPressed!;
    refresh();
    await t.runAsync(() => refreshRequested.future);
    await openPreview(t);
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    final provider = previewWidget(t).image as MemoryImage;
    await t.runAsync(
      () => precacheImage(provider, t.element(find.byType(Image))),
    );
    expect(t.binding.imageCache.containsKey(provider), isTrue);

    replacement.complete(page([asset('one', thumbV: 'v2')]));
    await settle(t, done: () => find.text('Still preview').evaluate().isEmpty);

    expect(t.binding.imageCache.containsKey(provider), isFalse);
    expect(mediaItems(t).map((item) => item.id), [_assetId('one')]);
    client.close();
  });

  testWidgets('preview_refresh_missing_asset_cancels_held_preview_body', (
    t,
  ) async {
    final refreshRequested = Completer<void>();
    final replacement = Completer<http.Response>();
    final previewStarted = Completer<void>();
    final previewCanceled = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () {
        if (!previewCanceled.isCompleted) previewCanceled.complete();
      },
    );
    var contentsCalls = 0;
    final client = _StreamingClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (r.url.path.endsWith('/assets')) {
        if (++contentsCalls == 1) return _stream(page([asset('one')]));
        refreshRequested.complete();
        return _stream(await replacement.future);
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        previewStarted.complete();
        return http.StreamedResponse(body.stream, 200, request: r);
      }
      return _stream(previewImage());
    });
    await startPreviewTest(t, client);
    final refresh = t
        .widgetList<IconButton>(find.byType(IconButton))
        .singleWhere((button) => button.tooltip == 'Refresh album contents')
        .onPressed!;
    refresh();
    await t.runAsync(() => refreshRequested.future);
    await openPreview(t);
    await t.runAsync(() => previewStarted.future);

    replacement.complete(page([asset('two')]));
    await t.runAsync(
      () => previewCanceled.future.timeout(const Duration(seconds: 1)),
    );
    await settle(t);

    expect(find.text('Still preview'), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(mediaItems(t).map((item) => item.id), [_assetId('two')]);
    unawaited(body.close());
    client.close();
  });

  testWidgets('preview_refresh_unchanged_asset_keeps_active_preview', (
    t,
  ) async {
    final refreshRequested = Completer<void>();
    final replacement = Completer<http.Response>();
    var contentsCalls = 0;
    final client = MockClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (r.url.path.endsWith('/assets')) {
        if (++contentsCalls == 1) return page([asset('one')]);
        refreshRequested.complete();
        return replacement.future;
      }
      return previewImage();
    });
    await startPreviewTest(t, client);
    final refresh = t
        .widgetList<IconButton>(find.byType(IconButton))
        .singleWhere((button) => button.tooltip == 'Refresh album contents')
        .onPressed!;
    refresh();
    await t.runAsync(() => refreshRequested.future);
    await openPreview(t);
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    final provider = previewWidget(t).image;
    replacement.complete(page([asset('one', thumbV: 'v1')]));
    await settle(t);

    expect(find.text('Still preview'), findsOneWidget);
    expect(identical(previewWidget(t).image, provider), isTrue);
    client.close();
  });

  testWidgets('truncated_preview_is_retryable_and_keeps_album_asset', (
    t,
  ) async {
    var previewCalls = 0;
    final client = previewClient(
      preview: (_) => switch (++previewCalls) {
        1 => http.Response.bytes(const <int>[], 200),
        2 => http.Response.bytes(const <int>[0x89, 0x50, 0x4e, 0x47], 200),
        _ => previewImage(),
      },
    );
    await startPreviewTest(t, client);
    await openPreview(t);
    await settle(
      t,
      done: () => find.text('Could not load preview').evaluate().isNotEmpty,
    );

    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(find.text('Back to album contents'), findsOneWidget);
    final retryEmpty = t
        .widget<StubeProblemView>(find.byType(StubeProblemView))
        .onRetry!;
    retryEmpty();
    await settle(
      t,
      done: () => find.text('Could not load preview').evaluate().isNotEmpty,
    );
    expect(previewCalls, 2);
    final retryTruncated = t
        .widget<StubeProblemView>(find.byType(StubeProblemView))
        .onRetry!;
    retryTruncated();
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    expect(previewCalls, 3);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(mediaItems(t).map((item) => item.id), [_assetId('one')]);
    client.close();
  });

  testWidgets('stale_preview_decode_failure_after_back_is_ignored', (t) async {
    final client = previewClient();
    await startPreviewTest(t, client);
    await openPreview(t);
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    final imageFinder = find.byWidgetPredicate(
      (widget) => widget is Image && widget.semanticLabel == 'Photo preview',
    );
    final image = t.widget<Image>(imageFinder);
    final errorBuilder = image.errorBuilder!;
    final context = t.element(imageFinder);
    errorBuilder(context, StateError('stale decode'), StackTrace.current);
    t
        .widget<TextButton>(
          find.widgetWithText(TextButton, 'Back to album contents'),
        )
        .onPressed!();
    await t.pump();
    await settle(t);

    expect(find.text('Could not load preview'), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(mediaItems(t).map((item) => item.id), [_assetId('one')]);
    client.close();
  });

  testWidgets('unavailable_preview_header_fits_narrow_large_text', (t) async {
    t.view.physicalSize = const Size(640, 1280);
    t.view.devicePixelRatio = 2;
    addTearDown(t.view.reset);
    final active = await session(t, subject);
    final client = previewClient(
      preview: (_) =>
          previewProblem('urn:stube:problem:forbidden', 'Access denied', 403),
    );
    await t.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: MediaQuery(
          data: MediaQueryData(
            size: const Size(320, 640),
            devicePixelRatio: 2,
            textScaler: const TextScaler.linear(2),
          ),
          child: Scaffold(
            body: OwnerAlbumContentsView(
              album: PhotosAlbumSummary.fromJson(album('a1', 'Family')),
              session: active,
              httpClient: client,
              isSessionActive: (_) => true,
              onAuthenticationFailure: (_) async {},
              retryDeadline: (_) => null,
              onRetryAfter: (_, _) {},
              onBack: () {},
            ),
          ),
        ),
      ),
    );
    await settle(t, done: () => tileFor(_assetId('one')).evaluate().isNotEmpty);
    await tapAndSettle(t, tileFor(_assetId('one')));
    await settle(
      t,
      done: () => find.text('Preview unavailable').evaluate().isNotEmpty,
    );
    await t.ensureVisible(find.text('Back to album contents'));

    final layoutError = t.takeException();
    expect(layoutError, isNull);
    expect(find.text('Preview unavailable'), findsOneWidget);
    expect(find.text('Back to album contents'), findsOneWidget);
    client.close();
  });

  for (final (name, denied, confirm) in [
    ('album_keyboard_returns_to_source', false, false),
    ('album_keyboard_skips_denied_source', true, false),
    ('album_escape_cancels_before_returning_to_source', false, true),
  ]) {
    testWidgets(name, (t) async {
      final requests = <http.Request>[];
      final client = previewClient(
        requests: requests,
        contents: (_) => page([asset('one'), asset('two')]),
        preview: (_) => denied
            ? previewProblem('urn:stube:problem:forbidden', 'Denied', 403)
            : previewImage(),
      );
      addTearDown(client.close);
      await startPreviewTest(t, client);
      String? focused() => FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<StubeMediaTile>()
          ?.item
          .id;
      final id = _assetId('two');
      for (var i = 0; i < 20 && focused() != id; i++) {
        await t.sendKeyEvent(LogicalKeyboardKey.tab);
        await t.pumpAndSettle();
      }
      expect(focused(), id);
      await t.sendKeyEvent(
        denied ? LogicalKeyboardKey.space : LogicalKeyboardKey.enter,
      );
      await t.pumpAndSettle();
      expect(
        find.text(denied ? 'Preview unavailable' : 'Still preview'),
        findsOneWidget,
      );
      expect(
        Focus.of(t.element(find.text('Back to album contents'))).hasFocus,
        isTrue,
      );
      if (!confirm && !denied) {
        await t.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
        await t.pumpAndSettle();
        await waitForStill(t);
        expect(find.byTooltip('Next photo'), findsOneWidget);
      }
      if (confirm) {
        await t.sendKeyEvent(LogicalKeyboardKey.tab);
        await t.pumpAndSettle();
        await t.sendKeyEvent(LogicalKeyboardKey.enter);
        await t.pumpAndSettle();
        expect(Focus.of(t.element(find.text('Cancel'))).hasFocus, isTrue);
        await t.sendKeyEvent(LogicalKeyboardKey.escape);
        await t.pumpAndSettle();
        expect(find.text('Cancel'), findsNothing);
        expect(
          Focus.of(t.element(find.text('Remove from album'))).hasFocus,
          isTrue,
        );
        expect(requests.map((request) => request.method), everyElement('GET'));
      }
      await t.sendKeyEvent(
        denied || confirm
            ? LogicalKeyboardKey.escape
            : LogicalKeyboardKey.enter,
      );
      await t.pumpAndSettle();
      expect(find.text('Back to album contents'), findsNothing);
      if (denied) {
        expect(tileFor(id), findsNothing);
        expect(focused(), isNot(id));
        expect(
          Focus.of(t.element(find.text('Back to Albums'))).hasFocus,
          isTrue,
        );
      } else {
        expect(focused(), id);
      }
    });
  }

  testWidgets(
    'owner_album_still_preview_back_retains_loaded_pages_and_cursor',
    (t) async {
      final requests = <http.Request>[];
      final client = previewClient(
        requests: requests,
        contents: (n) => switch (n) {
          1 => page(scrollAssets(1, 20), cursor: 'page-2'),
          2 => page(scrollAssets(21, 20), cursor: 'page-3'),
          _ => page(scrollAssets(41, 20)),
        },
      );
      await startPreviewTest(t, client);
      await tapAndSettle(t, find.text('Load more album contents'));
      await settle(t, done: () => mediaItems(t).length == 40);
      final grid = t.state(find.byType(StubeMediaGridDensity));
      final thumb = mediaItems(t).first.thumb;
      final scrollable = find
          .descendant(
            of: find.byType(StubeMediaGrid),
            matching: find.byType(Scrollable),
          )
          .first;
      final position = t.state<ScrollableState>(scrollable).position;
      await t.drag(scrollable, const Offset(0, -240));
      await t.pumpAndSettle();
      final offset = position.pixels;
      expect(offset, greaterThan(0));
      final tile = find.byType(StubeMediaTile).first;
      await t.ensureVisible(tile);
      await t.pumpAndSettle();
      final visibleOffset = position.pixels;
      await t.tap(tile);
      await t.pump();
      await tapAndSettle(t, find.text('Back to album contents'));
      expect(
        identical(t.state(find.byType(StubeMediaGridDensity)), grid),
        isTrue,
      );
      expect(identical(mediaItems(t).first.thumb, thumb), isTrue);
      expect(position.pixels, visibleOffset);
      expect(
        requests.where((r) => r.url.path.endsWith('/assets')),
        hasLength(2),
      );
      await tapAndSettle(t, find.text('Load more album contents'));
      expect(
        requests
            .where((r) => r.url.path.endsWith('/assets'))
            .last
            .url
            .queryParameters['cursor'],
        'page-3',
      );
      expect(mediaItems(t).length, 60);
      client.close();
    },
  );

  testWidgets('owner_album_still_preview_bytes_are_memory_only', (t) async {
    final client = previewClient();
    await startPreviewTest(t, client);
    await openPreview(t);
    expect(previewWidget(t).image, isA<MemoryImage>());
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    client.close();
  });

  testWidgets(
    'owner_album_still_preview_denial_quarantines_asset_from_retained_album',
    (t) async {
      final requests = <http.Request>[];
      final client = previewClient(
        requests: requests,
        contents: (_) => page([asset('one'), asset('two')], cursor: 'later'),
        preview: (_) =>
            previewProblem('urn:stube:problem:forbidden', 'Denied', 403),
      );
      await startPreviewTest(t, client);
      await openPreview(t);
      expect(find.text('Denied'), findsOneWidget);
      await tapAndSettle(t, find.text('Back to album contents'));
      expect(tileFor(_assetId('one')), findsNothing);
      expect(mediaItems(t).single.id, _assetId('two'));
      await tapAndSettle(t, find.byTooltip('Refresh album contents'));
      await settle(t, done: () => mediaItems(t).length == 2);
      expect(mediaItems(t).map((i) => i.id), [
        _assetId('one'),
        _assetId('two'),
      ]);
      await tapAndSettle(t, find.text('Load more album contents'));
      expect(
        requests
            .where((r) => r.url.path.endsWith('/assets'))
            .last
            .url
            .queryParameters['cursor'],
        'later',
      );
      client.close();
    },
  );

  testWidgets(
    'owner_album_still_preview_derivative_unavailable_keeps_asset_and_retries',
    (t) async {
      final requests = <http.Request>[];
      final client = previewClient(
        requests: requests,
        preview: (n) => n == 1
            ? previewProblem(
                'urn:stube:problem:derivative-unavailable',
                'Preparing',
                404,
              )
            : previewImage(),
      );
      await startPreviewTest(t, client);
      final thumbs = requests
          .where((r) => r.url.path.endsWith('/thumbnail/thumb'))
          .length;
      await openPreview(t);
      expect(find.text('Preparing'), findsOneWidget);
      expect(
        requests.where((r) => r.url.path.endsWith('/thumbnail/thumb')),
        hasLength(thumbs),
      );
      await tapAndSettle(t, find.text('Retry'));
      expect(
        requests.where((r) => r.url.path.endsWith('/thumbnail/preview')),
        hasLength(2),
      );
      await tapAndSettle(t, find.text('Back to album contents'));
      expect(mediaItems(t).single.id, _assetId('one'));
      client.close();
    },
  );

  testWidgets('late_owner_album_still_preview_after_back_is_ignored', (
    t,
  ) async {
    final pending = Completer<http.Response>();
    final client = previewClient(preview: (_) => pending.future);
    await startPreviewTest(t, client);
    await tapAndSettle(t, tileFor(_assetId('one')));
    await tapAndSettle(t, find.text('Back to album contents'));
    pending.complete(previewImage());
    await settle(t);
    expect(find.text('Still preview'), findsNothing);
    expect(mediaItems(t).single.id, _assetId('one'));
    client.close();
  });

  testWidgets('late_owner_album_still_preview_after_asset_change_is_ignored', (
    t,
  ) async {
    final pending = Completer<http.Response>();
    var calls = 0;
    final client = previewClient(
      contents: (_) => page([asset('one'), asset('two')]),
      preview: (_) => ++calls == 1 ? pending.future : previewImage(),
    );
    await startPreviewTest(t, client);
    await t.tap(tileFor(_assetId('one')));
    await t.pump();
    await tapAndSettle(t, find.text('Back to album contents'));
    await openPreview(t, 'two');
    pending.complete(
      previewProblem('urn:stube:problem:forbidden', 'Stale denial', 403),
    );
    await settle(t);
    expect(find.text('Stale denial'), findsNothing);
    expect(find.text('Still preview'), findsOneWidget);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(mediaItems(t).map((i) => i.id), [_assetId('one'), _assetId('two')]);
    client.close();
  });

  testWidgets(
    'late_owner_album_still_preview_after_session_switch_is_ignored',
    (t) async {
      final previewStarted = Completer<void>();
      final canceled = Completer<void>();
      final body = StreamController<List<int>>(
        onCancel: () {
          if (!canceled.isCompleted) canceled.complete();
        },
      );
      var active = subject, title = 'Family';
      final client = _StreamingClient((r) async {
        if (r.url.path == '/api/photos/v1/albums') {
          return _stream(page([album('a1', title)]));
        }
        if (r.url.path.endsWith('/assets')) {
          return _stream(page([asset('one')]));
        }
        if (r.url.path.endsWith('/thumbnail/preview')) {
          previewStarted.complete();
          return http.StreamedResponse(body.stream, 200, request: r);
        }
        return _stream(previewImage());
      });
      final a = await session(t, subject);
      await pump(t, a, client, isActive: (s) => s.record.accountId == active);
      await openAlbum(t, 'Family');
      await t.tap(tileFor(_assetId('one')));
      await t.pump();
      await t.runAsync(() => previewStarted.future);
      active = 'stube:identity:account:sam';
      title = 'Travel';
      await pump(
        t,
        await session(t, active),
        client,
        isActive: (s) => s.record.accountId == active,
      );
      await tapAndSettle(t, find.text('Load albums'));
      await t.runAsync(
        () => canceled.future.timeout(const Duration(seconds: 1)),
      );
      unawaited(body.close());
      await settle(t);
      expect(find.text('Travel'), findsOneWidget);
      expect(find.text('Stale denial'), findsNothing);
      client.close();
    },
  );

  testWidgets(
    'owner_album_still_preview_evicts_decoded_image_cache_after_lifetime_end',
    (t) async {
      final client = previewClient();
      await startPreviewTest(t, client);
      await openPreview(t);
      final provider = previewWidget(t).image;
      expect(t.binding.imageCache.containsKey(provider), isTrue);
      await tapAndSettle(t, find.text('Back to album contents'));
      await t.pump();
      expect(t.binding.imageCache.containsKey(provider), isFalse);
      client.close();
    },
  );

  testWidgets(
    'late_preview_response_body_after_back_is_discarded_without_render_or_announcement',
    (t) async {
      final canceled = Completer<void>();
      final body = StreamController<List<int>>(
        onCancel: () {
          if (!canceled.isCompleted) canceled.complete();
        },
      );
      final client = _StreamingClient((r) async {
        if (r.url.path.endsWith('/thumbnail/preview')) {
          return http.StreamedResponse(body.stream, 200);
        }
        final response = r.url.path == '/api/photos/v1/albums'
            ? page([album('a1', 'Family')])
            : r.url.path.endsWith('/assets')
            ? page([asset('one')])
            : previewImage();
        return _stream(response);
      });
      await startPreviewTest(t, client);
      await t.tap(tileFor(_assetId('one')));
      await t.pump();
      await tapAndSettle(t, find.text('Back to album contents'));
      await t.runAsync(
        () => canceled.future.timeout(const Duration(seconds: 1)),
      );
      unawaited(body.close());
      await settle(t);
      expect(find.text('Still preview'), findsNothing);
      expect(find.text('Could not load preview'), findsNothing);
      client.close();
    },
  );

  testWidgets(
    'owner_album_still_preview_has_no_original_playback_share_files_or_adjacent_navigation',
    (t) async {
      final requests = <http.Request>[],
          video = asset('two')..['kind'] = 'video';
      final client = previewClient(
        requests: requests,
        contents: (_) => page([asset('one'), video]),
      );
      await startPreviewTest(t, client);
      await openPreview(t);
      expect(find.text('Share'), findsNothing);
      expect(find.text('Play'), findsNothing);
      expect(requests.where((r) => r.url.path.endsWith('/original')), isEmpty);
      await tapAndSettle(t, find.text('Back to album contents'));
      await tapAndSettle(
        t,
        find.byWidgetPredicate(
          (w) => w is StubeMediaTile && w.item.id == _assetId('two'),
        ),
      );
      expect(find.text('Still preview'), findsNothing);
      expect(
        requests.where((r) => r.url.path.endsWith('/thumbnail/preview')),
        hasLength(1),
      );
      client.close();
    },
  );

  Future<void> staleThumbnailCompletionAfterReauthorization(
    WidgetTester t, {
    required http.Response staleResponse,
  }) async {
    final staleThumbnail = Completer<http.Response>();
    final staleThumbnailRequested = Completer<void>();
    var pageCalls = 0, thumbnailCalls = 0, previewCalls = 0, authFailures = 0;
    final tokenRequests = <http.Request>[];
    final tokenClient = MockClient((request) async {
      tokenRequests.add(request);
      return http.Response('{}', 500);
    });
    final client = MockClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return page([album('a1', 'Family')]);
      }
      if (r.url.path.endsWith('/assets')) {
        return ++pageCalls == 1
            ? page([asset('one')], cursor: 'next')
            : page([asset('one')]);
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        return ++previewCalls == 1
            ? previewProblem('urn:stube:problem:forbidden', 'Denied', 403)
            : previewImage();
      }
      if (r.url.path.endsWith('/thumbnail/thumb')) {
        if (++thumbnailCalls == 1) {
          staleThumbnailRequested.complete();
          return staleThumbnail.future;
        }
        return previewImage();
      }
      return previewImage();
    });
    final active = await session(t, subject, tokenClient: tokenClient);
    await pump(
      t,
      active,
      client,
      onAuthenticationFailure: (_) async => authFailures++,
    );
    await openAlbum(t, 'Family');
    await t.runAsync(() => staleThumbnailRequested.future);
    await openPreview(t);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(tileFor(_assetId('one')), findsNothing);
    await tapAndSettle(t, find.text('Load more album contents'));
    await settle(t, done: () => mediaItems(t).single.thumb != null);
    final authorizedThumb = mediaItems(t).single.thumb;
    expect(authorizedThumb, isNotNull);
    await openPreview(t);
    await settle(
      t,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    staleThumbnail.complete(staleResponse);
    await settle(t);
    expect(find.bySemanticsLabel('Photo preview'), findsOneWidget);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(mediaItems(t).map((item) => item.id), [_assetId('one')]);
    expect(identical(mediaItems(t).single.thumb, authorizedThumb), isTrue);
    expect(tokenRequests, isEmpty);
    expect(authFailures, 0);
    client.close();
    tokenClient.close();
  }

  testWidgets(
    'stale_thumbnail_success_cannot_overwrite_reauthorized_asset',
    (t) => staleThumbnailCompletionAfterReauthorization(
      t,
      staleResponse: previewImage(),
    ),
  );

  testWidgets(
    'stale_thumbnail_denial_cannot_remove_reauthorized_asset',
    (t) => staleThumbnailCompletionAfterReauthorization(
      t,
      staleResponse: previewProblem(
        'urn:stube:problem:forbidden',
        'Stale denial',
        403,
      ),
    ),
  );

  testWidgets(
    'stale_thumbnail_not_found_cannot_invalidate_reauthorized_asset',
    (t) => staleThumbnailCompletionAfterReauthorization(
      t,
      staleResponse: previewProblem(
        'urn:stube:problem:not-found',
        'Stale not found',
        404,
      ),
    ),
  );

  testWidgets(
    'stale_thumbnail_401_cannot_refresh_or_end_reauthorized_session',
    (t) => staleThumbnailCompletionAfterReauthorization(
      t,
      staleResponse: previewProblem(
        'urn:stube:problem:unauthenticated',
        'Stale authentication failure',
        401,
      ),
    ),
  );

  testWidgets('owner_album_preview_is_invalidated_by_album_access_loss', (
    t,
  ) async {
    final refresh = Completer<http.Response>();
    var pageCalls = 0;
    final client = previewClient(
      contents: (_) => ++pageCalls == 1
          ? page([asset('one'), asset('two')])
          : refresh.future,
    );
    await startPreviewTest(t, client);
    await t.tap(find.byTooltip('Refresh album contents'));
    await t.pump();
    await tapAndSettle(t, tileFor(_assetId('one')));
    refresh.complete(
      previewProblem('urn:stube:problem:forbidden', 'Album unavailable', 403),
    );
    await settle(t);
    expect(find.text('Still preview'), findsNothing);
    expect(find.text('Album unavailable'), findsOneWidget);
    expect(find.text('Back to album contents'), findsOneWidget);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(find.text('Album unavailable'), findsOneWidget);
    expect(find.text('Back to Albums'), findsOneWidget);
    client.close();
  });

  testWidgets('selected_thumbnail_denial_invalidates_held_preview', (t) async {
    final thumbnail = Completer<http.StreamedResponse>();
    final previewStarted = Completer<void>();
    final canceled = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () {
        if (!canceled.isCompleted) canceled.complete();
      },
    );
    final client = _StreamingClient((r) async {
      if (r.url.path == '/api/photos/v1/albums') {
        return _stream(page([album('a1', 'Family')]));
      }
      if (r.url.path.endsWith('/assets')) {
        return _stream(page([asset('one'), asset('two')]));
      }
      if (r.url.path.endsWith('/thumbnail/thumb') &&
          r.url.path.contains(_assetId('one').split(':').last)) {
        return thumbnail.future;
      }
      if (r.url.path.endsWith('/thumbnail/preview')) {
        previewStarted.complete();
        return http.StreamedResponse(body.stream, 200, request: r);
      }
      return _stream(previewImage());
    });
    await startPreviewTest(t, client);
    await t.tap(tileFor(_assetId('one')));
    await t.pump();
    await t.runAsync(() => previewStarted.future);
    thumbnail.complete(
      _stream(
        previewProblem(
          'urn:stube:problem:forbidden',
          'Preview unavailable',
          403,
        ),
      ),
    );
    await t.runAsync(() => canceled.future.timeout(const Duration(seconds: 1)));
    unawaited(body.close());
    await settle(t);
    expect(find.text('Still preview'), findsNothing);
    expect(find.text('Preview unavailable'), findsWidgets);
    expect(find.text('Back to album contents'), findsOneWidget);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(mediaItems(t).map((i) => i.id), [_assetId('two')]);
    client.close();
  });

  testWidgets('owner_album_preview_not_found_clears_selected_metadata', (
    t,
  ) async {
    final client = previewClient(
      preview: (_) => previewProblem(
        'urn:stube:problem:not-found',
        'Still unavailable',
        404,
      ),
    );
    await startPreviewTest(t, client);
    await openPreview(t);
    expect(find.text('Still preview'), findsNothing);
    expect(find.text('Still unavailable'), findsOneWidget);
    expect(find.text('Back to album contents'), findsOneWidget);
    await tapAndSettle(t, find.text('Back to album contents'));
    expect(tileFor(_assetId('one')), findsNothing);
    client.close();
  });
}

Future<void> tapAndSettle(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pump();
  await tester.tap(target);
  await tester.pump();
  await settle(tester);
}

String _assetId(String name) {
  final id = switch (name) {
    'one' => 1,
    'two' => 2,
    'old' => 3,
    'new' => 4,
    'stale' => 5,
    'sibling' => 6,
    _ when name.startsWith('scroll-') => int.parse(
      name.substring('scroll-'.length),
    ),
    _ => throw ArgumentError.value(name),
  };
  return 'stube:photos:asset:00000000-0000-7000-8000-${id.toRadixString(16).padLeft(12, '0')}';
}

http.StreamedResponse _stream(http.Response response) => http.StreamedResponse(
  Stream<List<int>>.value(response.bodyBytes),
  response.statusCode,
  headers: response.headers,
);

class _StreamingClient extends http.BaseClient {
  _StreamingClient(this.respond);

  final Future<http.StreamedResponse> Function(http.BaseRequest) respond;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      respond(request);
}

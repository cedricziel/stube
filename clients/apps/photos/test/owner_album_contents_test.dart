import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('owner-contents');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<AccountSession> session(WidgetTester tester, String account) async {
    final server = serverAt(home);
    final tokens = TokenManager.forAccount(
      server: server.origin,
      accountId: account,
      secrets: FakeSecrets(),
      httpClient: MockClient((_) async => http.Response('{}', 500)),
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
    'id': id,
    'role': 'owner',
    'shared': false,
    'title': title,
    'updated_at': '2026-01-01T00:00:00Z',
  };

  Map<String, Object?> asset(String id, {String? thumbhash}) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': _assetId(id),
    'kind': 'photo',
    'taken_local': '2026-01-01T00:00:00',
    'thumb_v': 'v1',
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
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await settle(tester);
    expect(find.text('Album unavailable'), findsOneWidget);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await settle(tester);
    await tester.runAsync(() => heldThumbnailRequested.future);
    expect(find.text(_assetId('two')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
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
    expect(find.bySemanticsLabel(_assetId('two')), findsOneWidget);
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
    expect(firstContents.url.path, '/api/photos/v1/albums/a1/assets');
    expect(
      firstContents.headers['authorization'],
      'Bearer ${active.tokens.accessToken}',
    );
    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
    expect(firstContents.url.queryParameters['cursor'], isNull);
    expect(firstContents.headers, isNot(contains('if-none-match')));
    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));
    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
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

    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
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

    now = deadline!.add(const Duration(seconds: 1));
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
            : deadline!.add(const Duration(seconds: 1));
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

    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));

    final pages = requests
        .where((request) => request.url.path.endsWith('/assets'))
        .toList();
    expect(pages, hasLength(2));
    expect(pages.first.url.path, '/api/photos/v1/albums/a1/assets');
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

    now = deadline!.add(const Duration(seconds: 1));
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

    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Load more album contents'), findsNothing);
    await tapAndSettle(tester, find.text('Retry'));
    final retry = requests.lastWhere((r) => r.url.path.endsWith('/assets'));
    expect(retry.url.queryParameters['cursor'], isNull);
    expect(find.bySemanticsLabel(_assetId('two')), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);
    expect(find.text('Load more album contents'), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(cursors, [null, null, null, 'fresh-next']);
    expect(find.bySemanticsLabel(_assetId('old')), findsOneWidget);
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

    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('sibling')), findsOneWidget);
    expect(find.text('Refreshing album contents'), findsOneWidget);

    refreshing.complete(
      page([asset('two', thumbhash: 'AQID'), asset('sibling'), asset('new')]),
    );
    await settle(tester);
    expect(find.bySemanticsLabel(_assetId('sibling')), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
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
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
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
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('sibling')), findsOneWidget);

    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await settle(tester);
    await tester.runAsync(() => recoveryRequested.future);
    expect(find.bySemanticsLabel(_assetId('two')), findsNothing);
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
    expect(find.bySemanticsLabel(_assetId('one')), findsOneWidget);
    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));

    expect(find.text('Album unavailable'), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);
    expect(find.byType(StubeMediaGrid), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    client.close();
  });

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
    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);

    await tapAndSettle(tester, find.byTooltip('Refresh album contents'));
    expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);
    oldPage.complete(page([asset('stale')], cursor: 'stale-next'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump();
    expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('stale')), findsNothing);
    expect(find.text('Load more album contents'), findsOneWidget);
    await tapAndSettle(tester, find.text('Load more album contents'));
    expect(cursors, [null, 'page-2', null, 'fresh-next']);
    expect(find.bySemanticsLabel(_assetId('old')), findsOneWidget);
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

    now = deadline.add(const Duration(seconds: 1));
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
    now = deadline.add(const Duration(seconds: 1));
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
          if (request.url.path.contains('/a2/')) {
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
      expect(find.bySemanticsLabel(_assetId('old')), findsNothing);
      expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);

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

      expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);
      expect(find.bySemanticsLabel(_assetId('old')), findsNothing);
      expect(find.bySemanticsLabel(_assetId('stale')), findsNothing);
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
        if (request.url.path.contains('/a2/')) {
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
    expect(find.bySemanticsLabel(_assetId('old')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('stale')), findsNothing);
    expect(find.text('Load more album contents'), findsNothing);
    expect(oldCursors, [null, 'family-next']);

    travelPage.complete(page([asset('new')], cursor: 'travel-next'));
    await settle(tester);
    expect(find.bySemanticsLabel(_assetId('new')), findsOneWidget);
    expect(find.bySemanticsLabel(_assetId('old')), findsNothing);
    expect(find.bySemanticsLabel(_assetId('stale')), findsNothing);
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
      expect(find.bySemanticsLabel(_assetId('stale')), findsNothing);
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

    expect(find.bySemanticsLabel(_assetId('one')), findsNothing);
    expect(find.byType(StubeMediaGrid), findsNothing);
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

String _assetId(String name) =>
    'stube:photos:asset:00000000-0000-7000-8000-00000000000${switch (name) {
      'one' => '1',
      'two' => '2',
      'old' => '3',
      'new' => '4',
      'stale' => '5',
      'sibling' => '6',
      _ => throw ArgumentError.value(name),
    }}';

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

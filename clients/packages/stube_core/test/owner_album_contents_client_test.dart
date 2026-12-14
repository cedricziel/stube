import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  const localAssetUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
  late Directory temp;
  late _Store store;
  late AccountSession session;
  late DateTime now;
  late http.Client tokenClient;
  late Future<http.Response> Function(http.Request) tokenResponse;
  OwnerAlbumContentsClient client(
    http.Client transport, {
    bool Function()? isCurrent,
    Future<void> Function(AccountSession)? onAuthenticationFailure,
  }) => OwnerAlbumContentsClient(
    session: session,
    httpClient: transport,
    isCurrent: isCurrent ?? () => true,
    onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
  );

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('owner-album-contents');
    now = DateTime(2026, 1, 1);
    store = _Store();
    tokenResponse = (_) async => http.Response('{}', 500);
    tokenClient = MockClient((request) => tokenResponse(request));
    final server = Server(
      origin: Uri.parse('https://photos.example.test'),
      info: ServerInfo(name: 'Photos', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: store,
      accountId: 'stube:identity:account:photos',
      server: server.origin,
      tokenEndpoint: Uri.parse('https://photos.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: tokenClient,
      clock: () => now,
      leeway: Duration.zero,
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: now.add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:photos',
        sessionId: 'session-1',
      ),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: Uri.parse('https://photos.example.test'),
        accountId: 'stube:identity:account:photos',
      ),
      server: server,
      tokens: tokens,
    );
  });

  tearDown(() async {
    tokenClient.close();
    await temp.delete(recursive: true);
  });

  test('owner_album_pages_and_thumbnails_use_active_session', () async {
    final requests = <http.Request>[];
    const assetUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    const globalAssetId = 'stube:photos:asset:$assetUuid';
    final contents = client(
      MockClient((request) async {
        requests.add(request);
        if (request.url.path ==
            '/api/photos/v1/assets/$assetUuid/thumbnail/thumb') {
          return http.Response.bytes([1, 2, 3], 200);
        }
        return http.Response(
          jsonEncode({
            'items': [_asset(globalAssetId)],
            'next_cursor': 'next',
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );

    final page = await contents.listAlbumAssets(albumId: 'album-1');
    await contents.listAlbumAssets(albumId: 'album-1', cursor: page.nextCursor);
    final thumbnail = await contents.getAssetThumbnail(
      assetId: page.items.single.id,
      variant: 'thumb',
      version: page.items.single.thumbV,
    );

    expect(page.items.single.id, globalAssetId);
    expect(
      await thumbnail.fold<List<int>>([], (all, bytes) => all..addAll(bytes)),
      [1, 2, 3],
    );
    expect(requests, hasLength(3));
    expect(
      requests.every(
        (request) => request.headers['authorization'] == 'Bearer active-token',
      ),
      isTrue,
    );
    expect(requests.first.url.path, endsWith('/albums/album-1/assets'));
    expect(requests[1].url.queryParameters['cursor'], 'next');
    expect(requests.first.headers, isNot(contains('if-none-match')));
    expect(requests.last.method, 'GET');
    expect(
      requests.last.url.path,
      '/api/photos/v1/assets/$assetUuid/thumbnail/thumb',
    );
    expect(requests.last.url.queryParameters, {'v': 'revision-1'});
    expect(requests.last.headers['authorization'], 'Bearer active-token');
  });

  test(
    'thumbnail_accepts_local_uuid_but_rejects_other_global_resource_types',
    () async {
      final requests = <http.Request>[];
      final contents = client(
        MockClient((request) async {
          requests.add(request);
          return http.Response.bytes([1], 200);
        }),
      );
      await contents.getAssetThumbnail(
        assetId: localAssetUuid,
        variant: 'preview',
      );
      await expectLater(
        contents.getAssetThumbnail(
          assetId: 'stube:photos:album:$localAssetUuid',
          variant: 'thumb',
        ),
        throwsArgumentError,
      );

      expect(requests, hasLength(1));
      expect(
        requests.single.url.path,
        '/api/photos/v1/assets/$localAssetUuid/thumbnail/preview',
      );
    },
  );

  test(
    'owner_album_open_and_refresh_fetch_first_page_unconditionally',
    () async {
      final requests = <http.Request>[];
      final contents = client(
        MockClient((request) async {
          requests.add(request);
          return http.Response(
            '{"items":[]}',
            200,
            headers: {'content-type': 'application/json'},
          );
        }),
      );

      await contents.listAlbumAssets(albumId: 'album-1');
      await contents.listAlbumAssets(albumId: 'album-1');

      expect(requests, hasLength(2));
      expect(
        requests.every((request) => request.url.queryParameters.isEmpty),
        isTrue,
      );
      expect(
        requests.every(
          (request) => !request.headers.containsKey('if-none-match'),
        ),
        isTrue,
      );
    },
  );

  test('late_album_request_after_session_replacement_is_ignored', () async {
    final response = Completer<http.Response>();
    var current = true;
    var authFailures = 0;
    final contents = client(
      MockClient((_) => response.future),
      isCurrent: () => current,
      onAuthenticationFailure: (_) async => authFailures++,
    );
    final pending = contents.listAlbumAssets(albumId: 'album-1');
    await Future<void>.delayed(Duration.zero);
    current = false;
    response.complete(
      http.Response(
        jsonEncode({
          'items': [_asset('stale')],
        }),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );

    await expectLater(pending, throwsStateError);
    expect(authFailures, 0);
  });

  test(
    'late_auth_failure_after_session_replacement_cannot_end_session',
    () async {
      var current = true;
      var authFailures = 0;
      final contents = client(
        MockClient((_) async {
          current = false;
          return http.Response(
            '{"type":"urn:stube:problem:unauthenticated","title":"Sign in required","status":401}',
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }),
        isCurrent: () => current,
        onAuthenticationFailure: (_) async => authFailures++,
      );

      await expectLater(
        contents.listAlbumAssets(albumId: 'album-1'),
        throwsA(isA<StubeProblem>()),
      );
      expect(authFailures, 0);
    },
  );

  test('owner_album_terminal_401_ends_matching_account_session', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-access',
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    var requests = 0;
    var authenticationFailures = 0;
    final contents = client(
      MockClient((_) async {
        requests++;
        return http.Response(
          '{"type":"urn:stube:problem:unauthenticated",'
          '"title":"Sign in required","status":401}',
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
      onAuthenticationFailure: (_) async => authenticationFailures++,
    );

    await expectLater(
      contents.listAlbumAssets(albumId: 'album-1'),
      throwsA(
        isA<StubeProblem>().having((problem) => problem.status, 'status', 401),
      ),
    );
    expect(requests, 2);
    expect(authenticationFailures, 1);
  });

  test(
    'owner_album_thumbnail_preflight_revocation_preserves_401_after_sign_out',
    () async {
      tokenResponse = (_) async => http.Response(
        jsonEncode({'error': 'invalid_grant'}),
        400,
        headers: {'content-type': 'application/json'},
      );
      now = session.tokens.accessTokenExpiresAt!.add(
        const Duration(seconds: 1),
      );
      var current = true;
      var requests = 0;
      var authenticationFailures = 0;
      final contents = client(
        MockClient((_) async {
          requests++;
          return http.Response.bytes([1, 2, 3], 200);
        }),
        isCurrent: () => current,
        onAuthenticationFailure: (_) async {
          authenticationFailures++;
          current = false;
        },
      );

      await expectLater(
        contents.getAssetThumbnail(assetId: localAssetUuid, variant: 'thumb'),
        throwsA(
          isA<StubeProblem>().having(
            (problem) => problem.status,
            'status',
            401,
          ),
        ),
      );
      expect(requests, 0);
      expect(authenticationFailures, 1);
      expect(current, isFalse);
    },
  );

  test('owner_album_thumbnail_replay_preserves_401_after_sign_out', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-access',
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    var current = true;
    var requests = 0;
    var authenticationFailures = 0;
    final contents = client(
      MockClient((_) async {
        requests++;
        return http.Response(
          '{"type":"urn:stube:problem:unauthenticated",'
          '"title":"Sign in required","status":401}',
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
      isCurrent: () => current,
      onAuthenticationFailure: (_) async {
        authenticationFailures++;
        current = false;
      },
    );

    await expectLater(
      contents.getAssetThumbnail(assetId: localAssetUuid, variant: 'thumb'),
      throwsA(
        isA<StubeProblem>().having((problem) => problem.status, 'status', 401),
      ),
    );
    expect(requests, 2);
    expect(authenticationFailures, 1);
    expect(current, isFalse);
  });

  test('thumbnail_bytes_are_discarded_after_session_replacement', () async {
    var current = true;
    final contents = client(
      MockClient((_) async => http.Response.bytes([9, 8, 7], 200)),
      isCurrent: () => current,
    );
    final stream = await contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
    );
    current = false;

    await expectLater(stream.toList(), throwsStateError);
  });

  test('stale_thumbnail_headers_do_not_wait_for_body_cleanup', () async {
    final cancellationStarted = Completer<void>();
    final releaseCleanup = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () {
        cancellationStarted.complete();
        return releaseCleanup.future;
      },
    );
    var current = true;
    final contents = client(
      _ResponseAndUpdateClient(
        http.StreamedResponse(body.stream, 200),
        () => current = false,
      ),
      isCurrent: () => current,
    );

    await expectLater(
      contents
          .getAssetThumbnail(assetId: localAssetUuid, variant: 'preview')
          .timeout(const Duration(seconds: 1)),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          'account session is no longer active',
        ),
      ),
    );
    await cancellationStarted.future.timeout(const Duration(seconds: 1));
    expect(releaseCleanup.isCompleted, isFalse);
    releaseCleanup.complete();
    unawaited(body.close());
  });

  test('stale_thumbnail_headers_observe_throwing_body_cleanup', () async {
    final cancellationStarted = Completer<void>();
    final body = StreamController<List<int>>(
      onCancel: () async {
        cancellationStarted.complete();
        throw StateError('cleanup failed');
      },
    );
    var current = true;
    final contents = client(
      _ResponseAndUpdateClient(
        http.StreamedResponse(body.stream, 200),
        () => current = false,
      ),
      isCurrent: () => current,
    );
    final zoneErrors = <Object>[];

    final guarded = runZonedGuarded<Future<void>>(() async {
      await expectLater(
        contents.getAssetThumbnail(assetId: localAssetUuid, variant: 'preview'),
        throwsA(
          isA<StateError>().having(
            (error) => error.message,
            'message',
            'account session is no longer active',
          ),
        ),
      );
      await cancellationStarted.future.timeout(const Duration(seconds: 1));
      await Future<void>.delayed(Duration.zero);
      expect(zoneErrors, isEmpty);
    }, (error, _) => zoneErrors.add(error));
    await guarded;
    unawaited(body.close());
  });

  test(
    'canceling_guarded_thumbnail_stream_cancels_source_before_first_byte',
    () async {
      final cancellation = Completer<void>();
      final source = StreamController<List<int>>(
        onCancel: () => cancellation.complete(),
      );
      final response = Completer<http.StreamedResponse>()
        ..complete(http.StreamedResponse(source.stream, 200));
      final heldContents = client(_HeldResponseClient(response));
      final heldStream = await heldContents.getAssetThumbnail(
        assetId: localAssetUuid,
        variant: 'preview',
      );
      final subscription = heldStream.listen((_) {});
      await Future<void>.delayed(Duration.zero);
      final cancel = subscription.cancel();
      await cancellation.future.timeout(const Duration(seconds: 1));
      await cancel.timeout(const Duration(seconds: 1));
      await source.close();
    },
  );

  test(
    'paused_guarded_stream_checks_freshness_before_resuming_bytes',
    () async {
      final sourcePaused = Completer<void>();
      final source = StreamController<List<int>>(
        onPause: sourcePaused.complete,
      );
      final response = Completer<http.StreamedResponse>()
        ..complete(http.StreamedResponse(source.stream, 200));
      var current = true;
      final heldContents = client(
        _HeldResponseClient(response),
        isCurrent: () => current,
      );
      final stream = await heldContents.getAssetThumbnail(
        assetId: localAssetUuid,
        variant: 'preview',
      );
      final received = <List<int>>[];
      final failure = Completer<Object>();
      final subscription = stream.listen(
        received.add,
        onError: (Object error, StackTrace _) => failure.complete(error),
      );
      subscription.pause();
      await sourcePaused.future.timeout(const Duration(seconds: 1));
      source.add([4, 5, 6]);
      current = false;
      subscription.resume();

      final error = await failure.future.timeout(const Duration(seconds: 1));
      expect(error, isA<StateError>());
      expect(received, isEmpty);
      await subscription.cancel();
      unawaited(source.close());
    },
  );

  test(
    'stale_guard_cancellation_failure_is_observed_without_masking_stale',
    () async {
      final cancellationStarted = Completer<void>();
      final source = StreamController<List<int>>(
        onCancel: () async {
          cancellationStarted.complete();
          throw StateError('cleanup failed');
        },
      );
      final response = Completer<http.StreamedResponse>()
        ..complete(http.StreamedResponse(source.stream, 200));
      var current = true;
      final heldContents = client(
        _HeldResponseClient(response),
        isCurrent: () => current,
      );
      final stream = await heldContents.getAssetThumbnail(
        assetId: localAssetUuid,
        variant: 'preview',
      );
      final failure = Completer<Object>();
      final subscription = stream.listen(
        (_) {},
        onError: (Object error, StackTrace _) => failure.complete(error),
      );
      current = false;
      source.add([1]);

      final error = await failure.future.timeout(const Duration(seconds: 1));
      expect(error, isA<StateError>());
      expect(error.toString(), contains('account session is no longer active'));
      await cancellationStarted.future.timeout(const Duration(seconds: 1));
      await Future<void>.delayed(Duration.zero);
      await subscription.cancel();
      unawaited(source.close());
    },
  );

  test('stream_iterator_cancel_does_not_wait_for_body_cleanup', () async {
    final cancellationStarted = Completer<void>();
    final releaseCleanup = Completer<void>();
    final source = StreamController<List<int>>(
      onCancel: () {
        cancellationStarted.complete();
        return releaseCleanup.future;
      },
    );
    final response = Completer<http.StreamedResponse>()
      ..complete(http.StreamedResponse(source.stream, 200));
    final heldContents = client(_HeldResponseClient(response));
    final stream = await heldContents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'preview',
    );
    final iterator = StreamIterator<List<int>>(stream);
    final next = iterator.moveNext();
    source.add([7, 8, 9]);
    expect(await next.timeout(const Duration(seconds: 1)), isTrue);

    final cancel = iterator.cancel();
    await cancellationStarted.future.timeout(const Duration(seconds: 1));
    await cancel.timeout(const Duration(seconds: 1));
    expect(releaseCleanup.isCompleted, isFalse);
    releaseCleanup.complete();
    unawaited(source.close());
  });

  test('stream_iterator_receives_stale_error_while_cleanup_is_held', () async {
    final cancellationStarted = Completer<void>();
    final releaseCleanup = Completer<void>();
    final source = StreamController<List<int>>(
      onCancel: () {
        cancellationStarted.complete();
        return releaseCleanup.future;
      },
    );
    final response = Completer<http.StreamedResponse>()
      ..complete(http.StreamedResponse(source.stream, 200));
    var current = true;
    final heldContents = client(
      _HeldResponseClient(response),
      isCurrent: () => current,
    );
    final stream = await heldContents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'preview',
    );
    final iterator = StreamIterator<List<int>>(stream);
    current = false;
    final next = iterator.moveNext();
    source.add([1]);

    await expectLater(
      next.timeout(const Duration(seconds: 1)),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          'account session is no longer active',
        ),
      ),
    );
    await cancellationStarted.future.timeout(const Duration(seconds: 1));
    expect(releaseCleanup.isCompleted, isFalse);
    releaseCleanup.complete();
    await iterator.cancel();
    unawaited(source.close());
  });

  test(
    'cancel_on_error_delivers_body_error_without_cleanup_zone_leak',
    () async {
      final cancellationStarted = Completer<void>();
      final source = StreamController<List<int>>(
        onCancel: () async {
          cancellationStarted.complete();
          throw StateError('cleanup failed');
        },
      );
      final response = Completer<http.StreamedResponse>()
        ..complete(http.StreamedResponse(source.stream, 200));
      final heldContents = client(_HeldResponseClient(response));
      final stream = await heldContents.getAssetThumbnail(
        assetId: localAssetUuid,
        variant: 'preview',
      );
      final bodyFailure = StateError('body failed');
      final delivered = Completer<Object>();
      final zoneErrors = <Object>[];

      final guarded = runZonedGuarded<Future<void>>(() async {
        stream.listen(
          (_) {},
          onError: (Object error, StackTrace _) => delivered.complete(error),
          cancelOnError: true,
        );
        await Future<void>.delayed(Duration.zero);
        source.addError(bodyFailure);

        expect(
          await delivered.future.timeout(const Duration(seconds: 1)),
          same(bodyFailure),
        );
        await cancellationStarted.future.timeout(const Duration(seconds: 1));
        await Future<void>.delayed(Duration.zero);
        expect(zoneErrors, isEmpty);
      }, (error, _) => zoneErrors.add(error));
      await guarded;
      unawaited(source.close());
    },
  );

  test('stale_thumbnail_response_body_is_canceled_before_rejection', () async {
    final response = Completer<http.StreamedResponse>();
    final cancellation = Completer<void>();
    var current = true;
    var authFailures = 0;
    final body = StreamController<List<int>>(
      onCancel: () {
        cancellation.complete();
      },
    );
    body.add([1, 2, 3]);
    final transport = _HeldResponseClient(response);
    final contents = client(
      transport,
      isCurrent: () => current,
      onAuthenticationFailure: (_) async => authFailures++,
    );
    final pending = contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
    );
    await Future<void>.delayed(Duration.zero);
    current = false;
    response.complete(http.StreamedResponse(body.stream, 200));

    await expectLater(pending, throwsStateError);
    await cancellation.future;
    expect(authFailures, 0);
    await body.close();
  });

  test('thumbnail_send_deadline_is_checked_after_token_preflight', () async {
    final preflight = Completer<void>();
    final releasePreflight = Completer<void>();
    store.blockNextRead(preflight, releasePreflight);
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-access',
        'refresh_token': 'rotated-refresh',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    var deadlineActive = false;
    var thumbnailSends = 0;
    final contents = client(
      MockClient((_) async {
        thumbnailSends++;
        return http.Response.bytes([1, 2, 3], 200);
      }),
    );

    now = session.tokens.accessTokenExpiresAt!.add(const Duration(seconds: 1));
    final pending = contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
      canSendRequest: () => !deadlineActive,
    );
    await preflight.future;
    deadlineActive = true;
    releasePreflight.complete();
    await expectLater(
      pending,
      throwsA(isA<OwnerAlbumThumbnailRequestDeferred>()),
    );
    expect(thumbnailSends, 0);

    deadlineActive = false;
    final recovered = await contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
      canSendRequest: () => !deadlineActive,
    );
    expect(await recovered.expand((bytes) => bytes).toList(), [1, 2, 3]);
    expect(thumbnailSends, 1);
  });

  test('thumbnail_auth_replay_is_blocked_by_retry_deadline', () async {
    final refreshStarted = Completer<void>();
    final refreshResponse = Completer<http.Response>();
    tokenResponse = (_) {
      refreshStarted.complete();
      return refreshResponse.future;
    };
    var deadlineActive = false;
    var thumbnailSends = 0;
    var authFailures = 0;
    final contents = client(
      MockClient((_) async {
        thumbnailSends++;
        if (thumbnailSends == 1) {
          return http.Response(
            '{"type":"urn:stube:problem:unauthenticated",'
            '"title":"Sign in required","status":401}',
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        return http.Response.bytes([4, 5, 6], 200);
      }),
      onAuthenticationFailure: (_) async => authFailures++,
    );

    final pending = contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
      canSendRequest: () => !deadlineActive,
    );
    await refreshStarted.future;
    deadlineActive = true;
    refreshResponse.complete(
      http.Response(
        jsonEncode({
          'access_token': 'replayed-access',
          'refresh_token': 'replayed-refresh',
          'expires_in': 3600,
        }),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );
    await expectLater(
      pending,
      throwsA(isA<OwnerAlbumThumbnailRequestDeferred>()),
    );
    expect(thumbnailSends, 1);
    expect(authFailures, 0);

    deadlineActive = false;
    final recovered = await contents.getAssetThumbnail(
      assetId: localAssetUuid,
      variant: 'thumb',
      canSendRequest: () => !deadlineActive,
    );
    expect(await recovered.expand((bytes) => bytes).toList(), [4, 5, 6]);
    expect(thumbnailSends, 2);
  });

  test('denied_owner_contents_and_thumbnail_are_not_retried', () async {
    var requests = 0;
    final contents = client(
      MockClient((request) async {
        requests++;
        return http.Response(
          '{"type":"about:blank","title":"Forbidden","status":403}',
          403,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
    );

    await expectLater(
      contents.listAlbumAssets(albumId: 'album-1'),
      throwsA(isA<StubeProblem>()),
    );
    await expectLater(
      contents.getAssetThumbnail(assetId: localAssetUuid, variant: 'thumb'),
      throwsA(isA<StubeProblem>()),
    );
    expect(requests, 2);
  });
}

Map<String, Object?> _asset(String id) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': id,
  'kind': 'photo',
  'taken_local': '2026-01-01T00:00:00',
  'thumb_v': 'revision-1',
};

class _Store implements SecretStore {
  final values = <String, String>{};
  Completer<void>? _readStarted;
  Completer<void>? _releaseRead;

  void blockNextRead(Completer<void> started, Completer<void> release) {
    _readStarted = started;
    _releaseRead = release;
  }

  @override
  Future<String?> read(String key) async {
    final started = _readStarted;
    final release = _releaseRead;
    if (started != null && release != null) {
      _readStarted = null;
      _releaseRead = null;
      started.complete();
      await release.future;
    }
    return values[key];
  }

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

class _HeldResponseClient extends http.BaseClient {
  _HeldResponseClient(this.response);

  final Completer<http.StreamedResponse> response;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      response.future;
}

class _ResponseAndUpdateClient extends http.BaseClient {
  _ResponseAndUpdateClient(this.response, this.onSend);

  final http.StreamedResponse response;
  final void Function() onSend;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    onSend();
    return response;
  }
}

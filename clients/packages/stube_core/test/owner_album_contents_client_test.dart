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

  const albumUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
  const globalAlbumId = 'stube:photos:album:$albumUuid';

  group('saving an album', () {
    const path = '/api/photos/v1/downloads';
    final token = 'a' * 43;
    http.Response plan({String? address, int items = 2}) => http.Response(
      jsonEncode({
        'download': address ?? '$path/$token',
        'items': items,
        'bytes': 20,
        'name': 'Holiday.zip',
      }),
      201,
    );

    test('album_zip_streams_for_this_session', () async {
      final transfer = ThumbnailTransfer();
      final calls = <String>[];
      final contents = client(
        MockClient((request) async {
          calls.add('${request.method} ${request.url.path}');
          expect(request.headers['authorization'], 'Bearer active-token');
          expect(request.followRedirects, isFalse);
          if (request.method == 'POST') {
            expect(jsonDecode(request.body), {'album': globalAlbumId});
            return plan();
          }
          return http.Response.bytes(
            [80, 75],
            200,
            headers: {'content-type': 'application/zip'},
          );
        }),
      );
      final stream = await contents.albumArchive(
        globalAlbumId,
        transfer: transfer,
      );
      expect(await stream!.expand((chunk) => chunk).toList(), [80, 75]);
      expect(calls, ['POST $path', 'GET $path/$token']);
      await transfer.released;
    });

    test('album_zip_refuses_untrusted_address', () async {
      for (final address in [
        'https://other.invalid/$token',
        '$path/../files',
        '$path/$token?x',
        '$path/$token/other',
      ]) {
        final contents = client(
          MockClient((request) async {
            expect(request.method, 'POST');
            return plan(address: address);
          }),
        );
        await expectLater(
          contents.albumArchive(globalAlbumId, transfer: ThumbnailTransfer()),
          throwsFormatException,
        );
      }
    });

    test('selection_limit_and_denial', () async {
      String asset(int i) =>
          'stube:photos:asset:00000000-0000-7000-8000-${i.toString().padLeft(12, '0')}';
      var posts = 0;
      final contents = client(
        MockClient((request) async {
          expect(request.method, 'POST');
          posts++;
          if (posts == 1) return http.Response('{}', 403);
          return plan(items: 1);
        }),
      );
      for (final ids in [
        <String>[],
        [asset(1)],
        [asset(1), asset(1)],
        List.generate(501, asset),
      ]) {
        await expectLater(
          contents.selectionArchive(ids, transfer: ThumbnailTransfer()),
          throwsArgumentError,
        );
      }
      expect(posts, 0);
      await expectLater(
        contents.selectionArchive(
          List.generate(500, asset),
          transfer: ThumbnailTransfer(),
        ),
        throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 403)),
      );
      await expectLater(
        contents.selectionArchive([
          asset(1),
          asset(2),
        ], transfer: ThumbnailTransfer()),
        throwsStateError,
      );
      expect(posts, 2);
    });

    test('album_zip_stops_on_denial', () async {
      for (final status in [403, 404]) {
        final contents = client(
          MockClient((request) async {
            if (request.method == 'POST' && status == 404) return plan();
            return http.Response('{}', status);
          }),
        );
        await expectLater(
          contents.albumArchive(globalAlbumId, transfer: ThumbnailTransfer()),
          throwsA(
            isA<StubeProblem>().having((p) => p.status, 'status', status),
          ),
        );
      }
    });

    test('empty_album_and_stale_session_never_open', () async {
      var active = true;
      final contents = client(
        MockClient((request) async {
          expect(request.method, 'POST');
          return plan(items: 0);
        }),
      );
      expect(
        await contents.albumArchive(
          globalAlbumId,
          transfer: ThumbnailTransfer(),
        ),
        isNull,
      );
      final stale = client(
        MockClient((request) async {
          expect(request.method, 'POST');
          active = false;
          return plan();
        }),
        isCurrent: () => active,
      );
      await expectLater(
        stale.albumArchive(globalAlbumId, transfer: ThumbnailTransfer()),
        throwsStateError,
      );
    });

    test('album_zip_refuses_a_successful_html_page', () async {
      final contents = client(
        MockClient(
          (r) async =>
              r.method == 'POST' ? plan() : http.Response('login', 200),
        ),
      );
      await expectLater(
        contents.albumArchive(globalAlbumId, transfer: ThumbnailTransfer()),
        throwsFormatException,
      );
    });

    test('album_zip_redacts_transport_errors', () async {
      for (final stage in ['headers', 'body', 'cancel']) {
        final transfer = ThumbnailTransfer();
        final contents = client(
          MockClient.streaming((request, _) async {
            if (request.method == 'POST') {
              return http.StreamedResponse(Stream.value(plan().bodyBytes), 201);
            }
            if (stage == 'cancel') {
              transfer.cancel();
              throw http.RequestAbortedException(request.url);
            }
            final error = http.ClientException('broken', request.url);
            if (stage == 'headers') throw error;
            return http.StreamedResponse(
              Stream.error(error),
              200,
              headers: {'content-type': 'application/zip'},
            );
          }),
        );
        await expectLater(
          () async {
            final stream = await contents.albumArchive(
              globalAlbumId,
              transfer: transfer,
            );
            await stream!.drain<void>();
          },
          throwsA(
            isA<StateError>().having(
              (e) => e.toString(),
              'message',
              isNot(contains(token)),
            ),
          ),
        );
        await transfer.released;
      }
    });

    test('album_zip_cancel_stops_body', () async {
      final transfer = ThumbnailTransfer();
      final body = StreamController<List<int>>();
      final contents = client(
        MockClient.streaming((request, _) async {
          if (request.method == 'POST') {
            return http.StreamedResponse(Stream.value(plan().bodyBytes), 201);
          }
          return http.StreamedResponse(
            body.stream,
            200,
            headers: {'content-type': 'application/zip'},
          );
        }),
      );
      final stream = await contents.albumArchive(
        globalAlbumId,
        transfer: transfer,
      );
      final done = expectLater(stream!.drain<void>(), throwsStateError);
      transfer.cancel();
      await done;
      await transfer.released;
      expect(body.hasListener, isFalse);
      await body.close();
    });
  });

  test('invalid_album_id_sends_nothing', () async {
    final contents = client(
      MockClient((_) async => fail('unexpected request')),
    );
    for (final id in [
      'stube:photos:asset:$albumUuid',
      '../other',
      '$globalAlbumId/assets',
    ]) {
      await expectLater(
        contents.listAlbumAssets(albumId: id),
        throwsArgumentError,
      );
    }
  });

  test('add_to_album_rejects_another_photos_result', () async {
    final contents = client(
      MockClient(
        (_) async => http.Response(
          jsonEncode({
            'added': ['stube:photos:asset:$albumUuid'],
            'skipped': <Object>[],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      ),
    );
    await expectLater(
      contents.addPhotoToAlbum(
        globalAlbumId,
        'stube:photos:asset:$localAssetUuid',
      ),
      throwsFormatException,
    );
  });

  test(
    'photo_info_shows_the_country_by_its_name_and_falls_back_to_its_code',
    () async {
      const assetUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
      for (final (place, shown) in [
        (
          {
            'city': 'Munich',
            'region': 'Bavaria',
            'country': 'DE',
            'country_name': 'Germany',
          },
          'Munich, Bavaria, Germany',
        ),
        (
          {'city': 'Munich', 'region': 'Bavaria', 'country': 'DE'},
          'Munich, Bavaria, DE',
        ),
        ({'city': 'Konstanz', 'region': null, 'country': null}, 'Konstanz'),
      ]) {
        final asked = <String?>[];
        final contents = client(
          MockClient((request) async {
            asked.add(request.headers['accept-language']);
            return http.Response(
              jsonEncode({
                'account_state': {
                  'archived': false,
                  'favourite': false,
                  'hidden': false,
                },
                'camera': <String, Object?>{},
                'file_name': 'a.jpg',
                'has_motion': false,
                'id': 'stube:photos:asset:$assetUuid',
                'kind': 'photo',
                'media_type': 'image/jpeg',
                'place': place,
                'revision': 1,
                'size': 4,
                'sources': {'taken': 'exif'},
                'state': 'ready',
                'taken_at': '2026-07-12T10:00:00Z',
                'taken_local': '2026-07-12 10:00:00.0',
              }),
              200,
              headers: {'content-type': 'application/json'},
            );
          }),
        );

        expect((await contents.photoInfo(assetUuid)).place, shown);
        await contents.photoInfo(assetUuid, language: 'de-x-formal');
        expect(asked, [null, 'de-x-formal']);
      }
    },
  );

  test('a_linked_photo_says_when_its_capture_date_is_not_known', () async {
    const assetUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
    for (final (source, unknown) in [
      ('file-time', true),
      ('file-name', null),
      ('exif', null),
    ]) {
      final contents = client(
        MockClient(
          (_) async => http.Response(
            jsonEncode({
              'account_state': {
                'archived': false,
                'favourite': false,
                'hidden': false,
              },
              'camera': <String, Object?>{},
              'file_name': 'a.jpg',
              'has_motion': false,
              'id': 'stube:photos:asset:$assetUuid',
              'kind': 'photo',
              'media_type': 'image/jpeg',
              'revision': 1,
              'size': 4,
              'sources': {'taken': source},
              'state': 'ready',
              'taken_at': '2026-07-12T10:00:00Z',
              'taken_local': '2026-07-12 10:00:00.0',
            }),
            200,
            headers: {'content-type': 'application/json'},
          ),
        ),
      );

      final photo = await contents.linkedPhoto(assetUuid);
      expect(photo.noCaptureDate, unknown, reason: source);
    }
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

    final page = await contents.listAlbumAssets(albumId: globalAlbumId);
    await contents.listAlbumAssets(
      albumId: globalAlbumId,
      cursor: page.nextCursor,
    );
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
    expect(requests.first.url.path, endsWith('/albums/$albumUuid/assets'));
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

      await contents.listAlbumAssets(albumId: globalAlbumId);
      await contents.listAlbumAssets(albumId: globalAlbumId);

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
    final pending = contents.listAlbumAssets(albumId: globalAlbumId);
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
        contents.listAlbumAssets(albumId: globalAlbumId),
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
      contents.listAlbumAssets(albumId: globalAlbumId),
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
      contents.listAlbumAssets(albumId: globalAlbumId),
      throwsA(isA<StubeProblem>()),
    );
    await expectLater(
      contents.getAssetThumbnail(assetId: localAssetUuid, variant: 'thumb'),
      throwsA(isA<StubeProblem>()),
    );
    expect(requests, 2);
  });

  group('original', () {
    test('original_is_one_whole_authenticated_get_of_the_original', () async {
      final requests = <http.Request>[];
      final contents = client(
        MockClient((request) async {
          requests.add(request);
          return http.Response.bytes([1, 2, 3, 4], 200);
        }),
      );

      final original = await contents.getAssetOriginal(
        assetId: 'stube:photos:asset:$localAssetUuid',
      );

      expect(
        await original.fold<List<int>>([], (all, bytes) => all..addAll(bytes)),
        [1, 2, 3, 4],
      );
      expect(requests, hasLength(1));
      expect(
        requests.single.url.path,
        '/api/photos/v1/assets/$localAssetUuid/original',
      );
      expect(requests.single.url.queryParameters, isEmpty);
      expect(requests.single.headers['authorization'], 'Bearer active-token');
      expect(requests.single.headers, isNot(contains('range')));
    });

    test('motion_is_one_whole_authenticated_request_of_the_clip', () async {
      final requests = <http.BaseRequest>[];
      final contents = client(
        MockClient((request) async {
          requests.add(request);
          return http.Response.bytes([5, 6, 7], 200);
        }),
      );

      final clip = await contents.getAssetMotion(
        assetId: 'stube:photos:asset:$localAssetUuid',
      );

      expect(await clip.fold<List<int>>([], (all, b) => all..addAll(b)), [
        5,
        6,
        7,
      ]);
      expect(requests, hasLength(1));
      expect(
        requests.single.url.path,
        '/api/photos/v1/assets/$localAssetUuid/motion',
      );
      expect(requests.single.headers['authorization'], 'Bearer active-token');
      expect(requests.single.headers, isNot(contains('range')));
    });

    test('original_bytes_are_discarded_after_session_replacement', () async {
      var current = true;
      final contents = client(
        MockClient((_) async => http.Response.bytes([9, 8, 7], 200)),
        isCurrent: () => current,
      );
      final stream = await contents.getAssetOriginal(assetId: localAssetUuid);
      current = false;

      await expectLater(stream.toList(), throwsStateError);
    });

    test('original_for_a_stale_session_is_never_sent', () async {
      var requests = 0;
      final contents = client(
        MockClient((_) async {
          requests++;
          return http.Response.bytes([1], 200);
        }),
        isCurrent: () => false,
      );

      await expectLater(
        contents.getAssetOriginal(assetId: localAssetUuid),
        throwsStateError,
      );
      expect(requests, 0);
    });

    test('denied_original_is_a_problem_and_is_not_retried', () async {
      var requests = 0;
      final contents = client(
        MockClient((_) async {
          requests++;
          return http.Response(
            '{"type":"urn:stube:problem:not-found","title":"Not found","status":404}',
            404,
            headers: {'content-type': 'application/problem+json'},
          );
        }),
      );

      await expectLater(
        contents.getAssetOriginal(assetId: localAssetUuid),
        throwsA(isA<StubeProblem>()),
      );
      expect(requests, 1);
    });

    test('cancelled_original_transfer_sends_nothing_and_releases', () async {
      var requests = 0;
      final contents = client(
        MockClient((_) async {
          requests++;
          return http.Response.bytes([1], 200);
        }),
      );
      final transfer = ThumbnailTransfer()..cancel();

      await expectLater(
        contents.getAssetOriginal(assetId: localAssetUuid, transfer: transfer),
        throwsStateError,
      );
      await transfer.released;
      expect(requests, 0);
    });
  });

  test(
    'transfer_cancelled_future_completes_on_cancel_and_not_before',
    () async {
      final transfer = ThumbnailTransfer();
      var woke = false;
      unawaited(transfer.cancelled.then((_) => woke = true));
      await Future<void>.delayed(Duration.zero);
      expect(woke, isFalse);

      transfer.cancel();
      await transfer.cancelled;
      expect(woke, isTrue);
    },
  );

  group('thumbnail transfer', () {
    const timeout = Duration(seconds: 1);
    http.StreamedResponse unauthenticated() => http.StreamedResponse(
      Stream.value(
        utf8.encode(
          '{"type":"urn:stube:problem:unauthenticated",'
          '"title":"Sign in required","status":401}',
        ),
      ),
      401,
      headers: {'content-type': 'application/problem+json'},
    );

    Future<Object> failureOf(Future<Object?> call) async {
      try {
        await call;
      } on Object catch (error) {
        return error;
      }
      throw StateError('expected the call to fail');
    }

    Future<bool> settles(Future<void> future) async {
      var done = false;
      unawaited(future.then((_) => done = true));
      await Future<void>.delayed(const Duration(milliseconds: 20));
      return done;
    }

    test(
      'thumbnail_transfer_released_waits_for_body_cancel_after_stale_headers',
      () async {
        final hold = Completer<void>();
        final body = StreamController<List<int>>(onCancel: () => hold.future);
        addTearDown(body.close);
        var current = true;
        final transport = _Transport((_, _) async {
          current = false;
          return http.StreamedResponse(body.stream, 200);
        });
        final transfer = ThumbnailTransfer();

        final error = await failureOf(
          client(transport, isCurrent: () => current).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          ),
        );

        expect(error, isA<StateError>());
        expect(await settles(transfer.released), isFalse);
        hold.complete();
        await transfer.released.timeout(timeout);
      },
    );

    test('thumbnail_transfer_released_waits_for_source_cancel_after_downstream_cancel', () async {
      final hold = Completer<void>();
      final body = StreamController<List<int>>(onCancel: () => hold.future);
      addTearDown(body.close);
      final transfer = ThumbnailTransfer();
      final stream =
          await client(
            _Transport((_, _) async => http.StreamedResponse(body.stream, 200)),
          ).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          );
      final subscription = stream.listen((_) {});
      await Future<void>.delayed(Duration.zero);

      await subscription.cancel().timeout(timeout);
      expect(await settles(transfer.released), isFalse);
      hold.complete();
      await transfer.released.timeout(timeout);
    });

    test(
      'thumbnail_transfer_released_after_full_body_and_after_body_error',
      () async {
        for (final fail in [false, true]) {
          final body = StreamController<List<int>>();
          final transfer = ThumbnailTransfer();
          final stream =
              await client(
                _Transport(
                  (_, _) async => http.StreamedResponse(body.stream, 200),
                ),
              ).getAssetThumbnail(
                assetId: localAssetUuid,
                variant: 'thumb',
                transfer: transfer,
              );
          final done = Completer<void>();
          stream.listen((_) {}, onError: (Object _) {}, onDone: done.complete);
          body.add([1]);
          expect(await settles(transfer.released), isFalse);

          if (fail) body.addError(const SocketException('reset'));
          unawaited(body.close());
          await transfer.released.timeout(timeout);
          await done.future.timeout(timeout);
        }
      },
    );

    test(
      'thumbnail_transfer_cancel_before_headers_aborts_and_releases',
      () async {
        final transport = _Transport(_honouringAbort);
        final transfer = ThumbnailTransfer();
        final call = failureOf(
          client(transport).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          ),
        );
        await Future<void>.delayed(Duration.zero);
        expect(transport.requests.single, isA<http.Abortable>());

        transfer.cancel();

        expect(await call.timeout(timeout), isA<StateError>());
        await transfer.released.timeout(timeout);
        expect(transfer.isCancelled, isTrue);
      },
    );

    test('thumbnail_transfer_cancel_after_headers_releases_when_the_body_ignores_abort', () async {
      final body = StreamController<List<int>>();
      addTearDown(body.close);
      final transfer = ThumbnailTransfer();
      final stream =
          await client(
            _Transport((_, _) async => http.StreamedResponse(body.stream, 200)),
          ).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          );
      final subscription = stream.listen((_) {}, onError: (Object _) {});

      transfer.cancel();
      await subscription.cancel();

      await transfer.released.timeout(timeout);
    });

    test(
      'thumbnail_transfer_cancel_while_a_401_is_in_flight_sends_no_replay',
      () async {
        final answer = Completer<http.StreamedResponse>();
        var refreshes = 0;
        tokenResponse = (_) async {
          refreshes++;
          return http.Response('{}', 500);
        };
        var failures = 0;
        final transport = _Transport((_, _) => answer.future);
        final transfer = ThumbnailTransfer();
        final call = failureOf(
          client(
            transport,
            onAuthenticationFailure: (_) async => failures++,
          ).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          ),
        );
        await Future<void>.delayed(Duration.zero);

        transfer.cancel();
        answer.complete(unauthenticated());

        expect(await call.timeout(timeout), isA<StateError>());
        await transfer.released.timeout(timeout);
        expect(transport.requests, hasLength(1));
        expect(refreshes, 0, reason: 'a cancelled call never refreshes');
        expect(failures, 0, reason: 'no reauthentication is reported');
      },
    );

    test(
      'thumbnail_transfer_cancel_during_token_refresh_blocks_the_replay',
      () async {
        final refresh = Completer<http.Response>();
        tokenResponse = (_) => refresh.future;
        var failures = 0;
        final transport = _Transport((_, _) async => unauthenticated());
        final transfer = ThumbnailTransfer();
        final call = failureOf(
          client(
            transport,
            onAuthenticationFailure: (_) async => failures++,
          ).getAssetThumbnail(
            assetId: localAssetUuid,
            variant: 'thumb',
            transfer: transfer,
          ),
        );
        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(transport.requests, hasLength(1));

        transfer.cancel();
        refresh.complete(
          http.Response(
            jsonEncode({
              'access_token': 'refreshed-access',
              'refresh_token': 'rotated-refresh',
              'expires_in': 3600,
            }),
            200,
            headers: {'content-type': 'application/json'},
          ),
        );

        expect(await call.timeout(timeout), isA<StateError>());
        await transfer.released.timeout(timeout);
        expect(transport.requests, hasLength(1), reason: 'no replay was sent');
        expect(failures, 0);
      },
    );

    test('thumbnail_transfer_released_for_a_call_that_never_sent', () async {
      final transport = _Transport(
        (_, _) async => http.StreamedResponse(const Stream.empty(), 200),
      );
      final transfer = ThumbnailTransfer();

      final error = await failureOf(
        client(transport, isCurrent: () => false).getAssetThumbnail(
          assetId: localAssetUuid,
          variant: 'thumb',
          transfer: transfer,
        ),
      );

      expect(error, isA<StateError>());
      await transfer.released.timeout(timeout);
      expect(transport.requests, isEmpty);
    });

    for (final variant in ['session', 'generation', 'cancel']) {
      test(
        'thumbnail_transfer_rechecks_freshness_after_the_body_is_read_$variant',
        () async {
          var sessionGone = false;
          var generationGone = false;
          final transfer = ThumbnailTransfer();
          final transport = _Transport(
            (_, _) async => http.StreamedResponse(const Stream.empty(), 200),
          );
          final call = failureOf(
            client(transport, isCurrent: () => !sessionGone).getAssetThumbnail(
              assetId: localAssetUuid,
              variant: 'thumb',
              transfer: transfer,
              isFresh: () => !generationGone,
              canSendRequest: () {
                scheduleMicrotask(() {
                  switch (variant) {
                    case 'session':
                      sessionGone = true;
                    case 'generation':
                      generationGone = true;
                    default:
                      transfer.cancel();
                  }
                });
                return true;
              },
            ),
          );

          expect(await call.timeout(timeout), isA<StateError>());
          expect(transport.requests, isEmpty, reason: 'nothing was sent');
          await transfer.released.timeout(timeout);
        },
      );
    }

    test(
      'thumbnail_transfer_cancel_ends_a_listened_source_that_ignores_abort',
      () async {
        final hold = Completer<void>();
        final body = StreamController<List<int>>(onCancel: () => hold.future);
        addTearDown(body.close);
        final transfer = ThumbnailTransfer();
        final stream =
            await client(
              _Transport(
                (_, _) async => http.StreamedResponse(body.stream, 200),
              ),
            ).getAssetThumbnail(
              assetId: localAssetUuid,
              variant: 'thumb',
              transfer: transfer,
            );
        final errors = <Object>[];
        stream.listen((_) {}, onError: errors.add);
        body.add([1]);
        await Future<void>.delayed(Duration.zero);

        transfer.cancel();

        await Future<void>.delayed(const Duration(milliseconds: 20));
        expect(
          errors.single,
          isA<StateError>(),
          reason: 'downstream is prompt',
        );
        expect(await settles(transfer.released), isFalse);
        hold.complete();
        await transfer.released.timeout(timeout);
      },
    );

    test(
      'thumbnail_transfer_cancel_releases_while_downstream_is_paused',
      () async {
        final body = StreamController<List<int>>();
        addTearDown(body.close);
        final transfer = ThumbnailTransfer();
        final stream =
            await client(
              _Transport(
                (_, _) async => http.StreamedResponse(body.stream, 200),
              ),
            ).getAssetThumbnail(
              assetId: localAssetUuid,
              variant: 'thumb',
              transfer: transfer,
            );
        final subscription = stream.listen((_) {}, onError: (Object _) {})
          ..pause();
        body.add([1]);
        await Future<void>.delayed(Duration.zero);

        transfer.cancel();

        await transfer.released.timeout(timeout);
        await subscription.cancel();
      },
    );

    for (final status in [401, 503]) {
      test(
        'thumbnail_transfer_stale_at_headers_skips_a_stalled_${status}_body',
        () async {
          final hold = Completer<void>();
          final body = StreamController<List<int>>(onCancel: () => hold.future);
          addTearDown(body.close);
          body.add(utf8.encode('{"type":"urn:stube:problem:unauth'));
          var current = true;
          var failures = 0;
          final transport = _Transport((_, _) async {
            current = false;
            return http.StreamedResponse(
              body.stream,
              status,
              headers: {'content-type': 'application/problem+json'},
            );
          });
          final transfer = ThumbnailTransfer();

          final error = await failureOf(
            client(
              transport,
              isCurrent: () => current,
              onAuthenticationFailure: (_) async => failures++,
            ).getAssetThumbnail(
              assetId: localAssetUuid,
              variant: 'thumb',
              transfer: transfer,
            ),
          ).timeout(timeout);

          expect(error, isA<StateError>());
          expect(transport.requests, hasLength(1), reason: 'no replay');
          expect(failures, 0);
          expect(await settles(transfer.released), isFalse);
          hold.complete();
          await transfer.released.timeout(timeout);
        },
      );
    }

    for (final mode in [
      'listener',
      'cancel_on_error',
      'error_body',
      'cancel',
    ]) {
      for (final cleanupFails in [true, false]) {
        test('thumbnail_transfer_body_${mode}_does_not_wait_for_cleanup_'
            '${cleanupFails ? 'throws' : 'succeeds'}', () async {
          const error = SocketException('reset');
          final uncaught = <Object>[];
          final events = <Object>[];
          var released = false;
          var doneCount = 0;
          Object? callError;
          var cancelReturned = false;
          late List<Object> eventsWhileHeld;
          late bool releasedWhileHeld;
          late bool callFailedWhileHeld;
          late bool cancelReturnedWhileHeld;
          late List<Object> eventsAfterRelease;
          await runZonedGuarded(() async {
            final cancelStarted = Completer<void>();
            final cleanup = Completer<void>();
            final body = StreamController<List<int>>(
              onCancel: () {
                if (!cancelStarted.isCompleted) cancelStarted.complete();
                return cleanup.future;
              },
            );
            addTearDown(body.close);
            final transfer = ThumbnailTransfer();
            unawaited(transfer.released.then((_) => released = true));
            final open =
                client(
                  _Transport(
                    (_, _) async => http.StreamedResponse(
                      body.stream,
                      mode == 'error_body' ? 503 : 200,
                      headers: {'content-type': 'application/problem+json'},
                    ),
                  ),
                ).getAssetThumbnail(
                  assetId: localAssetUuid,
                  variant: 'thumb',
                  transfer: transfer,
                );
            StreamSubscription<List<int>>? subscription;
            if (mode == 'error_body') {
              unawaited(
                open.then((_) {}, onError: (Object e) => callError = e),
              );
              await Future<void>.delayed(Duration.zero);
              await Future<void>.delayed(Duration.zero);
            } else {
              subscription = (await open).listen(
                events.add,
                onError: events.add,
                onDone: () => doneCount++,
                cancelOnError: mode == 'cancel_on_error',
              );
            }
            body.add([1]);
            if (mode == 'cancel') {
              await pumpEventQueue();
              unawaited(
                subscription!.cancel().then((_) => cancelReturned = true),
              );
            } else {
              body.addError(error);
            }

            // The source cancel has started and its cleanup is still held.
            await cancelStarted.future.timeout(timeout);
            await pumpEventQueue();
            eventsWhileHeld = List.of(events);
            releasedWhileHeld = released;
            callFailedWhileHeld = callError != null;
            cancelReturnedWhileHeld = cancelReturned;

            if (cleanupFails) {
              cleanup.completeError(StateError('cleanup failed'));
            } else {
              cleanup.complete();
            }
            await transfer.released.timeout(timeout);
            await pumpEventQueue();
            eventsAfterRelease = List.of(events);
          }, (e, _) => uncaught.add(e));

          expect(
            releasedWhileHeld,
            isFalse,
            reason: 'released waits for cleanup',
          );
          switch (mode) {
            case 'error_body':
              expect(
                callFailedWhileHeld,
                isTrue,
                reason: 'the call fails promptly',
              );
              expect(identical(callError, error), isTrue);
            case 'cancel':
              expect(
                cancelReturnedWhileHeld,
                isTrue,
                reason: 'cancel is prompt',
              );
              expect(eventsWhileHeld, [
                [1],
              ], reason: 'only the chunk, no error');
            default:
              expect(eventsWhileHeld, hasLength(2), reason: 'chunk and error');
              expect(eventsWhileHeld[0], [1]);
              expect(identical(eventsWhileHeld[1], error), isTrue);
              expect(
                eventsAfterRelease,
                hasLength(2),
                reason: 'the error came once',
              );
              if (mode == 'listener') expect(doneCount, 1);
          }
          expect(uncaught, isEmpty, reason: 'no uncaught zone errors');
        });
      }
    }

    test('thumbnail_without_a_transfer_sends_the_plain_request', () async {
      final transport = _Transport(
        (_, _) async => http.StreamedResponse(Stream.value([1]), 200),
      );

      final stream = await client(transport)
          .getAssetThumbnail(assetId: localAssetUuid, variant: 'thumb');
      await stream.drain<void>();

      expect(transport.requests.single, isNot(isA<http.Abortable>()));
    });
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

class _Transport extends http.BaseClient {
  _Transport(this._handler);

  final Future<http.StreamedResponse> Function(http.BaseRequest, int) _handler;
  final requests = <http.BaseRequest>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    requests.add(request);
    return _handler(request, requests.length);
  }
}

/// A transport that answers only when aborted, as the real one does.
Future<http.StreamedResponse> _honouringAbort(http.BaseRequest request, int _) {
  final answer = Completer<http.StreamedResponse>();
  if (request is http.Abortable) {
    unawaited(
      request.abortTrigger!.whenComplete(() {
        if (!answer.isCompleted) {
          answer.completeError(http.RequestAbortedException(request.url));
        }
      }),
    );
  }
  return answer.future;
}

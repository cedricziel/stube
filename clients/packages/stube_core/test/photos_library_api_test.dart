import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  const assetUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
  const assetId = 'stube:photos:asset:$assetUuid';
  late Directory temp;
  late _Store store;
  late AccountSession session;
  late DateTime now;
  late http.Client tokenClient;
  late Future<http.Response> Function(http.Request) tokenResponse;
  final transports = <http.Client>[];

  PhotosLibraryClient library(
    http.Client transport, {
    bool Function()? isCurrent,
    int Function()? refreshGeneration,
    Future<void> Function(AccountSession)? onReauthenticationRequired,
  }) {
    transports.add(transport);
    return PhotosLibraryClient(
      session: session,
      httpClient: transport,
      isCurrent: isCurrent ?? () => true,
      refreshGeneration: refreshGeneration ?? () => 1,
      onReauthenticationRequired: onReauthenticationRequired,
    );
  }

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('photos-library-api');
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
    for (final transport in transports) {
      transport.close();
    }
    transports.clear();
    await temp.delete(recursive: true);
  });

  test('library_api_uses_active_account_for_timeline_buckets', () async {
    final requests = <http.Request>[];
    final api = library(
      MockClient((request) async {
        requests.add(request);
        return http.Response(
          jsonEncode({
            'buckets': [
              {'key': '2026-07', 'count': 1, 'etag': 'bucket-v1'},
            ],
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );

    final buckets = await api.listTimelineBuckets();

    expect(buckets.buckets.single.key, '2026-07');
    expect(requests, hasLength(1));
    expect(requests.single.url.path, '/api/photos/v1/timeline/buckets');
    expect(requests.single.headers['authorization'], 'Bearer active-token');
  });

  test('library_api_uses_active_account_for_bucket_contents', () async {
    final requests = <http.Request>[];
    final api = library(
      MockClient((request) async {
        requests.add(request);
        return http.Response(
          jsonEncode({
            'items': [
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': assetId,
                'kind': 'photo',
                'taken_local': '2026-07-14T09:30:00',
                'thumb_v': 'revision-1',
              },
            ],
          }),
          200,
          headers: {'content-type': 'application/json', 'etag': '"body-tag"'},
        );
      }),
    );

    final contents = await api.getTimelineBucket(key: '2026-07');
    expect(photosTimelineBucketEtag(contents), 'body-tag');

    expect(contents.items.single.id, assetId);
    expect(requests.single.url.path, '/api/photos/v1/timeline/buckets/2026-07');
    expect(requests.single.headers['authorization'], 'Bearer active-token');
  });

  test('library_api_rejects_non_account_sessions_without_requests', () async {
    var requests = 0;
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response('{"buckets":[]}', 200);
      }),
      isCurrent: () => false,
    );

    await expectLater(api.listTimelineBuckets(), throwsStateError);

    expect(requests, 0);
  });

  test('library_thumbnail_uses_active_session_and_thumb_version', () async {
    final requests = <http.Request>[];
    final api = library(
      MockClient((request) async {
        requests.add(request);
        return http.Response.bytes([1, 2, 3], 200);
      }),
    );

    final thumbnail = await api.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
    );

    expect(await thumbnail.expand((bytes) => bytes).toList(), [1, 2, 3]);
    expect(
      requests.single.url.path,
      '/api/photos/v1/assets/$assetUuid/thumbnail/thumb',
    );
    expect(requests.single.url.queryParameters, {'v': 'revision-1'});
    expect(requests.single.headers['authorization'], 'Bearer active-token');
  });

  test('library_thumbnail_transfer_is_released_after_the_body', () async {
    final transfer = ThumbnailTransfer();
    final api = library(
      MockClient((request) async => http.Response.bytes([1, 2, 3], 200)),
    );

    final thumbnail = await api.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
      transfer: transfer,
    );
    await thumbnail.drain<void>();

    await transfer.released.timeout(const Duration(seconds: 1));
    expect(transfer.isCancelled, isFalse);
  });

  test('library_session_and_generation_discard_stale_results', () async {
    final response = Completer<http.Response>();
    final requestStarted = Completer<void>();
    var generation = 1;
    final generationApi = library(
      MockClient((_) {
        requestStarted.complete();
        return response.future;
      }),
      refreshGeneration: () => generation,
    );
    final pendingBuckets = generationApi.listTimelineBuckets();
    await requestStarted.future;
    generation++;
    response.complete(http.Response('{"buckets":[]}', 200));
    await expectLater(pendingBuckets, throwsStateError);

    final bucketResponse = Completer<http.Response>();
    final bucketRequestStarted = Completer<void>();
    generation = 1;
    final bucketApi = library(
      MockClient((_) {
        bucketRequestStarted.complete();
        return bucketResponse.future;
      }),
      refreshGeneration: () => generation,
    );
    final pendingBucket = bucketApi.getTimelineBucket(key: '2026-07');
    await bucketRequestStarted.future;
    generation++;
    bucketResponse.complete(http.Response('{"items":[]}', 200));
    await expectLater(pendingBucket, throwsStateError);

    final body = StreamController<List<int>>();
    final responseStream = Completer<http.StreamedResponse>();
    final sendStarted = Completer<void>();
    final canceled = Completer<void>();
    body.onCancel = canceled.complete;
    var sessionCurrent = true;
    final sessionApi = library(
      _HeldClient(responseStream, onSend: sendStarted.complete),
      isCurrent: () => sessionCurrent,
    );
    final pendingThumbnail = sessionApi.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
    );
    await sendStarted.future;
    sessionCurrent = false;
    responseStream.complete(http.StreamedResponse(body.stream, 200));
    await expectLater(pendingThumbnail, throwsStateError);
    await canceled.future;
    await body.close();
  });

  test('library_discards_stale_bucket_errors', () async {
    for (final readBucket in [false, true]) {
      final response = Completer<http.Response>();
      final requestStarted = Completer<void>();
      var generation = 1;
      final api = library(
        MockClient((_) {
          requestStarted.complete();
          return response.future;
        }),
        refreshGeneration: () => generation,
      );
      final pending = readBucket
          ? api.getTimelineBucket(key: '2026-07')
          : api.listTimelineBuckets();
      await requestStarted.future;
      generation++;
      response.complete(
        http.Response(
          '{"type":"urn:stube:problem:forbidden",'
          '"title":"Denied","status":403}',
          403,
          headers: {'content-type': 'application/problem+json'},
        ),
      );
      await expectLater(pending, throwsStateError);
    }
  });

  test('library_discards_stale_thumbnail_errors', () async {
    final response = Completer<http.Response>();
    final requestStarted = Completer<void>();
    var generation = 1;
    final api = library(
      MockClient((_) {
        requestStarted.complete();
        return response.future;
      }),
      refreshGeneration: () => generation,
    );
    final pending = api.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
    );
    await requestStarted.future;
    generation++;
    response.complete(
      http.Response(
        '{"type":"urn:stube:problem:forbidden",'
        '"title":"Denied","status":403}',
        403,
        headers: {'content-type': 'application/problem+json'},
      ),
    );

    await expectLater(pending, throwsStateError);
  });

  test('library_generation_is_checked_before_initial_transport_send', () async {
    var generation = 1;
    var sessionChecks = 0;
    var requests = 0;
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response('{"buckets":[]}', 200);
      }),
      refreshGeneration: () => generation,
      isCurrent: () {
        sessionChecks++;
        if (sessionChecks == 4) generation++;
        return true;
      },
    );
    final pending = api.listTimelineBuckets();

    await expectLater(pending, throwsStateError);
    expect(requests, 0);
  });

  test('library_session_is_checked_before_initial_transport_send', () async {
    var sessionChecks = 0;
    var requests = 0;
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response('{"buckets":[]}', 200);
      }),
      isCurrent: () {
        sessionChecks++;
        return sessionChecks != 4;
      },
    );

    await expectLater(api.listTimelineBuckets(), throwsStateError);
    expect(requests, 0);
  });

  test('library_generation_is_checked_at_thumbnail_response_headers', () async {
    final bodyCanceled = Completer<void>();
    final body = StreamController<List<int>>(onCancel: bodyCanceled.complete);
    final response = Completer<http.StreamedResponse>();
    final requestStarted = Completer<void>();
    var generation = 1;
    final api = library(
      _HeldClient(response, onSend: requestStarted.complete),
      refreshGeneration: () => generation,
    );
    final pending = api.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
    );
    await requestStarted.future;
    generation++;
    response.complete(http.StreamedResponse(body.stream, 200));

    await expectLater(pending, throwsStateError);
    await bodyCanceled.future;
    await body.close();
  });

  test('library_generation_change_during_refresh_blocks_auth_replay', () async {
    final refreshStarted = Completer<void>();
    final refreshResponse = Completer<http.Response>();
    tokenResponse = (_) {
      refreshStarted.complete();
      return refreshResponse.future;
    };
    var generation = 1;
    var requests = 0;
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response(
          '{"type":"urn:stube:problem:unauthenticated",'
          '"title":"Sign in required","status":401}',
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
      refreshGeneration: () => generation,
    );
    final pending = api.listTimelineBuckets();
    await refreshStarted.future;
    generation++;
    refreshResponse.complete(
      http.Response(
        jsonEncode({
          'access_token': 'refreshed-token',
          'refresh_token': 'rotated-token',
          'expires_in': 3600,
        }),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );

    await expectLater(pending, throwsStateError);
    expect(requests, 1);
  });

  test('library_terminal_401_surfaces_without_signing_out_account', () async {
    tokenResponse = (_) async => http.Response(
      jsonEncode({
        'access_token': 'refreshed-token',
        'refresh_token': 'rotated-token',
        'expires_in': 3600,
      }),
      200,
      headers: {'content-type': 'application/json'},
    );
    var requests = 0;
    const sessionCurrent = true;
    var reauthenticationRequired = 0;
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response(
          '{"type":"urn:stube:problem:unauthenticated",'
          '"title":"Sign in required","status":401}',
          401,
          headers: {'content-type': 'application/problem+json'},
        );
      }),
      isCurrent: () => sessionCurrent,
      onReauthenticationRequired: (_) async => reauthenticationRequired++,
    );

    await expectLater(
      api.listTimelineBuckets(),
      throwsA(
        isA<StubeProblem>()
            .having((problem) => problem.status, 'status', 401)
            .having(
              (problem) => problem.type,
              'type',
              'urn:stube:problem:unauthenticated',
            ),
      ),
    );
    expect(requests, 2);
    expect(sessionCurrent, isTrue);
    expect(reauthenticationRequired, 1);
  });

  test('library_bucket_index_rejects_late_reauth_notification', () async {
    final notificationStarted = Completer<void>();
    final releaseNotification = Completer<void>();
    var generation = 1;
    var requests = 0;
    tokenResponse = (_) async => http.Response(
      jsonEncode({'error': 'invalid_grant'}),
      400,
      headers: {'content-type': 'application/json'},
    );
    now = session.tokens.accessTokenExpiresAt!.add(const Duration(seconds: 1));
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response('{"buckets":[]}', 200);
      }),
      refreshGeneration: () => generation,
      onReauthenticationRequired: (_) {
        notificationStarted.complete();
        return releaseNotification.future;
      },
    );
    final pending = api.listTimelineBuckets();
    await notificationStarted.future;
    generation++;
    releaseNotification.complete();

    await expectLater(
      pending,
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          'request refresh generation is no longer current',
        ),
      ),
    );
    expect(requests, 0);
  });

  test(
    'library_bucket_contents_masks_late_reauth_rejection_after_switch',
    () async {
      final notificationStarted = Completer<void>();
      final releaseNotification = Completer<void>();
      var sessionCurrent = true;
      tokenResponse = (_) async => http.Response(
        jsonEncode({'error': 'invalid_grant'}),
        400,
        headers: {'content-type': 'application/json'},
      );
      now = session.tokens.accessTokenExpiresAt!.add(
        const Duration(seconds: 1),
      );
      final api = library(
        MockClient((_) async => http.Response('{"items":[]}', 200)),
        isCurrent: () => sessionCurrent,
        onReauthenticationRequired: (_) async {
          notificationStarted.complete();
          await releaseNotification.future;
          throw StateError('late notification failure');
        },
      );
      final pending = api.getTimelineBucket(key: '2026-07');
      await notificationStarted.future;
      sessionCurrent = false;
      releaseNotification.complete();

      await expectLater(
        pending,
        throwsA(
          isA<StateError>().having(
            (error) => error.message,
            'message',
            'account session is no longer active',
          ),
        ),
      );
    },
  );

  test('library_thumbnail_masks_late_reauth_rejection_after_refresh', () async {
    final notificationStarted = Completer<void>();
    final releaseNotification = Completer<void>();
    var generation = 1;
    var requests = 0;
    tokenResponse = (_) async => http.Response(
      jsonEncode({'error': 'invalid_grant'}),
      400,
      headers: {'content-type': 'application/json'},
    );
    now = session.tokens.accessTokenExpiresAt!.add(const Duration(seconds: 1));
    final api = library(
      MockClient((_) async {
        requests++;
        return http.Response.bytes([1, 2, 3], 200);
      }),
      refreshGeneration: () => generation,
      onReauthenticationRequired: (_) async {
        notificationStarted.complete();
        await releaseNotification.future;
        throw StateError('late notification failure');
      },
    );
    final pending = api.getAssetThumbnail(
      assetId: assetId,
      thumbV: 'revision-1',
    );
    await notificationStarted.future;
    generation++;
    releaseNotification.complete();

    await expectLater(
      pending,
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          'request refresh generation is no longer current',
        ),
      ),
    );
    expect(requests, 0);
  });
}

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

class _HeldClient extends http.BaseClient {
  _HeldClient(this.response, {required this.onSend});

  final Completer<http.StreamedResponse> response;
  final void Function() onSend;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    onSend();
    return response.future;
  }
}

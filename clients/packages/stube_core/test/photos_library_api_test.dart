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
    Future<void> Function(AccountSession)? onAuthenticationFailure,
  }) {
    transports.add(transport);
    return PhotosLibraryClient(
      session: session,
      httpClient: transport,
      isCurrent: isCurrent ?? () => true,
      refreshGeneration: refreshGeneration ?? () => 1,
      onAuthenticationFailure: onAuthenticationFailure ?? (_) async {},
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
          headers: {'content-type': 'application/json'},
        );
      }),
    );

    final contents = await api.getTimelineBucket(key: '2026-07');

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

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';

import 'app_fixture.dart';

/// The session of the account [accountId], bound to [household] when one is given. With [revoked]
/// the server refuses to refresh it.
Future<AccountSession> albumSession(
  WidgetTester tester, {
  required String accountId,
  required Directory locks,
  String? household,
  bool revoked = false,
}) async {
  final server = serverAt('https://home.example.org');
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: accountId,
    secrets: FakeSecrets(),
    httpClient: MockClient(
      (_) async => revoked
          ? http.Response('{"error":"invalid_grant"}', 400)
          : http.Response('{}', 500),
    ),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: 'refresh',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: accountId,
        sessionId: 'session',
        household: household,
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: server.origin,
      accountId: accountId,
      name: 'Bea',
    ),
    server: server,
    tokens: tokens,
  );
}

/// [inner] on a server where the account is no household owner, has made no link, where nobody
/// was recognised and that has no map: the reads that only decide a row of My albums are answered without
/// reaching [inner], so a test counts its own requests.
final class NoHouseholdOwner extends http.BaseClient {
  NoHouseholdOwner(this.inner);

  final http.Client inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final url = request.url;
    if (url.path == '/api/photos/v1/albums/left-behind') {
      return _answer(
        403,
        '{"type":"urn:stube:problem:forbidden","title":"Forbidden","status":403}',
        'application/problem+json',
      );
    }
    if (url.path == '/api/photos/v1/persons') {
      return _answer(
        200,
        '{"items":[],"next_cursor":null}',
        'application/json',
      );
    }
    if (url.path == '/api/photos/v1/map/clusters') {
      return _answer(
        404,
        '{"type":"urn:stube:problem:not-found","title":"Not found","status":404}',
        'application/problem+json',
      );
    }
    if (url.path == '/api/photos/v1/status') {
      return _answer(200, '{}', 'application/json');
    }
    if (url.path == '/api/v1/share-links' &&
        !url.queryParameters.containsKey('object')) {
      return _answer(
        200,
        '{"items":[],"next_cursor":null}',
        'application/json',
      );
    }
    return inner.send(request);
  }

  static http.StreamedResponse _answer(int status, String body, String type) =>
      http.StreamedResponse(
        http.ByteStream.fromBytes(body.codeUnits),
        status,
        headers: {'content-type': type},
      );
}

/// Whether [request] is the read that counts albums with something new: the
/// only one that asks for 100 albums to a page.
bool countsNewAlbums(http.BaseRequest request) =>
    request.url.path == '/api/photos/v1/albums' &&
    request.method == 'GET' &&
    request.url.queryParameters['limit'] == '100';

/// An empty answer to [countsNewAlbums].
http.StreamedResponse noNewAlbums() => http.StreamedResponse(
  http.ByteStream.fromBytes('{"items":[],"next_cursor":null}'.codeUnits),
  200,
  headers: {'content-type': 'application/json'},
);

/// [inner] on a server with nothing new: the count of new albums is answered
/// without reaching [inner], so a test follows only what the person opened.
final class NoNewCounts extends http.BaseClient {
  NoNewCounts(this.inner);

  final http.Client inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async =>
      countsNewAlbums(request) ? noNewAlbums() : inner.send(request);
}

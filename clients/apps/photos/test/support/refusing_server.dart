// A server that signs people in and serves one album, until told to refuse.

import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';

import 'app_fixture.dart';
import 'identity_fixture.dart';
import 'jpeg_fixtures.dart';

const albumId = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1';
const photoId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const videoId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c402';

/// A server that signs people in and serves one album, until told to refuse.
class RefusingServer {
  RefusingServer()
    : identity = FakeServer(JsonWebKey.generate('RS256', keyBitLength: 2048))
        ..browser = browser0 {
    client = MockClient(_answer);
  }

  static final browser0 = FakeBrowser()..answer = FakeBrowser.approveOwn;

  final FakeServer identity;
  late final http.Client client;

  /// Which API requests are refused.
  bool Function(Uri url) refuses = (_) => false;

  /// The status of a refusal: 401 as an unauthenticated problem, else 403 or 404.
  var status = 401;

  /// Whether the Library holds the two photos of the album.
  var libraryFilled = false;

  /// Which API requests find the server broken.
  bool Function(Uri url) fails = (_) => false;

  /// The server ended the sign-in: a refresh answers `invalid_grant`.
  var ended = false;

  /// Runs before each refusal.
  void Function(Uri url)? onRefused;

  final refused = <String>[];

  Future<http.Response> _answer(http.Request request) async {
    final path = request.url.path;
    if (path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      if (ended) return _json({'error': 'invalid_grant'}, 400);
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'token_type': 'Bearer',
        'expires_in': 3600,
        'scope': 'openid offline_access core:read core:write',
      });
    }
    if (path.startsWith('/api/') && refuses(request.url)) {
      refused.add(path);
      onRefused?.call(request.url);
      return _problem(status, switch (status) {
        403 => 'forbidden',
        404 => 'not-found',
        _ => 'unauthenticated',
      });
    }
    if (path.startsWith('/api/') && fails(request.url)) {
      return _problem(503, 'unavailable');
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      return _json({
        'buckets': [
          if (libraryFilled) {'key': '2026-01', 'count': 2, 'etag': 'e1'},
        ],
      });
    }
    if (path == '/api/photos/v1/timeline/buckets/2026-01') {
      return _json({
        'key': '2026-01',
        'items': [_asset(photoId, 'photo'), _asset(videoId, 'video')],
      });
    }
    if (path == '/api/photos/v1/albums') {
      return _json({
        'items': request.url.queryParameters['shared'] == 'true'
            ? <Object>[]
            : [_album],
        'next_cursor': null,
      });
    }
    if (path.endsWith('/assets') && path.contains('/albums/')) {
      return _json({
        'items': [_asset(photoId, 'photo'), _asset(videoId, 'video')],
        'next_cursor': null,
      });
    }
    if (path.contains('/albums/')) {
      return _json({
        ..._album,
        'revision': 1,
        'sort': 'taken_desc',
        'created_at': '2026-01-01T00:00:00Z',
        'audience': {'everyone': false, 'accounts': <Object>[]},
      });
    }
    if (path.endsWith('/members')) {
      return _json({'items': <Object>[], 'next_cursor': null});
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(jpegBaseline420, 200);
    }
    final copy = http.Request(request.method, request.url)
      ..headers.addAll(request.headers)
      ..bodyBytes = request.bodyBytes;
    return http.Response.fromStream(await identity.client.send(copy));
  }

  static final _album = {
    'count': 2,
    'description': '',
    'id': albumId,
    'role': 'owner',
    'shared': false,
    'title': 'Summer',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  static Map<String, Object> _asset(String id, String kind) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': id,
    'kind': kind,
    'taken_local': '2026-01-01T00:00:00',
    'thumb_v': 'v1',
  };

  static http.Response _problem(int status, String type) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:$type',
      'title': 'Refused',
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );

  static http.Response _json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );
}

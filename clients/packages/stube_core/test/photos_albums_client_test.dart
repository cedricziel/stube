// The album routes of one signed-in account session: the owner list, strictly paged, and the
// add of photos under a caller-supplied key, one request each.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' as api;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

const _uuid = '01a26f42-61de-7532-a567-24ef9be60001';
const _albumId = 'stube:photos:album:$_uuid';
const _otherAlbum = 'stube:photos:album:01a26f42-61de-7532-a567-24ef9be60002';
String _asset(int n) =>
    'stube:photos:asset:01a26f42-61de-7532-a567-${n.toString().padLeft(12, '0')}';
const _key = 'add-key-4711';
const _secret = 'secret-marker-4711';

Map<String, Object?> _album(
  String id, {
  String title = 'Holiday',
  String role = 'owner',
  Object? shared = false,
}) => {
  'id': id,
  'title': title,
  'description': '',
  'count': 3,
  'cover': null,
  'role': role,
  'shared': shared,
  'updated_at': '2026-04-01T12:00:00Z',
};

http.Response _json(Object? body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

http.Response _problem(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => http.Response(
  jsonEncode({
    'type': type,
    'title': _secret,
    'status': status,
    'detail': _secret,
  }),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

void main() {
  late Directory temp;
  late AccountSession session;
  late List<http.Request> seen;
  late int refreshes;
  late int authFailures;
  late http.Response Function(http.Request) answer;
  late Object? transportError;
  late http.Response Function() refreshAnswer;
  var current = true;

  Future<AccountSession> openSession({
    bool withToken = true,
    String token = 'active-token',
  }) async {
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async {
        refreshes++;
        return refreshAnswer();
      }),
    );
    if (withToken) {
      await tokens.adopt(
        TokenSet(
          accessToken: token,
          refreshToken: 'refresh-token',
          expiresAt: DateTime.now().add(const Duration(hours: 1)),
          scopes: const ['openid'],
        ),
        const SignedInAccount(
          subject: 'stube:identity:account:alex',
          sessionId: 'session-1',
        ),
        server: origin,
      );
    }
    return AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  }

  PhotosAlbumsClient client({AccountSession? over}) =>
      PhotosAlbumsClient.forSession(
        over ?? session,
        httpClient: MockClient((request) async {
          seen.add(request);
          final error = transportError;
          if (error != null) throw error;
          return answer(request);
        }),
        isCurrent: () => current,
        onAuthenticationFailure: (_) async => authFailures++,
      );

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('photos-albums');
    seen = [];
    refreshes = 0;
    authFailures = 0;
    current = true;
    transportError = null;
    refreshAnswer = () => http.Response('{}', 500);
    answer = (_) => _json({
      'items': [_album(_albumId)],
      'next_cursor': null,
    });
    session = await openSession();
  });

  tearDown(() => temp.delete(recursive: true));

  Future<Object?> thrown(Future<Object?> call) async {
    try {
      await call;
    } on Object catch (e) {
      return e;
    }
    return null;
  }

  test('an album is created by one POST under the key given', () async {
    // As `albums_rest.rs` answers: 201, the album and its Location.
    answer = (_) => http.Response(
      jsonEncode({
        'id': _albumId,
        'title': 'Holiday',
        'description': '',
        'cover': null,
        'sort': 'taken_desc',
        'revision': 1,
        'role': 'owner',
        'owner': 'stube:core:account:$_uuid',
        'not_shown_to_others': null,
        'created_at': '2026-04-01T12:00:00Z',
        'updated_at': '2026-04-01T12:00:00Z',
      }),
      201,
      headers: {
        'content-type': 'application/json',
        'location': '/api/photos/v1/albums/$_uuid',
      },
    );

    final id = await client().createAlbum('Holiday', idempotencyKey: _key);

    expect(id, _albumId);
    final request = seen.single;
    expect(request.method, 'POST');
    expect(request.url.path, '/api/photos/v1/albums');
    expect(request.headers['idempotency-key'], '"$_key"');
    expect(jsonDecode(request.body), {'title': 'Holiday'});
  });

  group('the album list', () {
    test('asks for every album when shared ones are wanted too', () async {
      await client().listPage(shared: true);

      expect(seen.single.url.queryParameters['filter'], 'all');
    });

    test('is one GET of the owned filter with the session token', () async {
      final page = await client().listPage();

      expect(seen, hasLength(1));
      final request = seen.single;
      expect(request.method, 'GET');
      expect(request.url.path, '/api/photos/v1/albums');
      expect(request.url.queryParameters, {'filter': 'owned', 'limit': '200'});
      expect(request.headers['authorization'], 'Bearer active-token');
      expect(request.headers.containsKey('idempotency-key'), isFalse);
      expect(page.items.single.id, _albumId);
      expect(page.items.single.title, 'Holiday');
      expect(page.items.single.role, 'owner');
      expect(page.items.single.shared, isFalse);
      expect(page.nextCursor, isNull);
    });

    test('says shared exactly as the server states it', () async {
      answer = (_) => _json({
        'items': [_album(_albumId, shared: true), _album(_otherAlbum)],
        'next_cursor': null,
      });
      final page = await client().listPage();
      expect(page.items.map((a) => a.shared), [true, false]);
    });

    test('keeps a role it does not know as it is', () async {
      answer = (_) => _json({
        'items': [_album(_albumId, role: 'reader')],
        'next_cursor': null,
      });
      expect((await client().listPage()).items.single.role, 'reader');
    });

    test('sends the cursor opaque and encoded, never altered', () async {
      const cursor = 'Ab+Cd/Ef=Gh&e%f g?h#i\u00e9';
      answer = (_) => _json({
        'items': [_album(_albumId)],
        'next_cursor': 'next+cursor/==',
      });

      final page = await client().listPage(cursor: cursor, limit: 50);

      expect(seen.single.url.queryParameters['cursor'], cursor);
      expect(seen.single.url.queryParameters['limit'], '50');
      expect(seen.single.url.queryParameters['filter'], 'owned');
      expect(seen.single.url.query, isNot(contains('&e')));
      expect(seen.single.url.query, isNot(contains('#')));
      expect(page.nextCursor, 'next+cursor/==');
    });

    final malformed = <String, Object? Function()>{
      'the next_cursor key missing': () => {'items': <Object?>[]},
      'next_cursor a number': () => {'items': <Object?>[], 'next_cursor': 5},
      'next_cursor empty': () => {'items': <Object?>[], 'next_cursor': ''},
      'items missing': () => {'next_cursor': null},
      'items not a list': () => {'items': 'x', 'next_cursor': null},
      'items null': () => {'items': null, 'next_cursor': null},
      'an item that is not an object': () => {
        'items': ['x'],
        'next_cursor': null,
      },
      'an item without id': () => {
        'items': [_album(_albumId)..remove('id')],
        'next_cursor': null,
      },
      'an item without title': () => {
        'items': [_album(_albumId)..remove('title')],
        'next_cursor': null,
      },
      'an item without role': () => {
        'items': [_album(_albumId)..remove('role')],
        'next_cursor': null,
      },
      'an item without shared': () => {
        'items': [_album(_albumId)..remove('shared')],
        'next_cursor': null,
      },
      'shared null': () => {
        'items': [_album(_albumId, shared: null)],
        'next_cursor': null,
      },
      'shared a string': () => {
        'items': [_album(_albumId, shared: 'false')],
        'next_cursor': null,
      },
      'shared a number': () => {
        'items': [_album(_albumId, shared: 0)],
        'next_cursor': null,
      },
      'title a number': () => {
        'items': [_album(_albumId, title: '')..['title'] = 7],
        'next_cursor': null,
      },
      'role null': () => {
        'items': [_album(_albumId)..['role'] = null],
        'next_cursor': null,
      },
      'a local id instead of a global one': () => {
        'items': [_album(_uuid)],
        'next_cursor': null,
      },
      'an album id of another type': () => {
        'items': [_album(_asset(1))],
        'next_cursor': null,
      },
      'an upper case album id': () => {
        'items': [_album(_albumId.toUpperCase())],
        'next_cursor': null,
      },
      'a duplicate album id in one page': () => {
        'items': [_album(_albumId), _album(_albumId, title: 'Again')],
        'next_cursor': null,
      },
      'a body that is not an object': () => <Object?>[],
    };
    for (final entry in malformed.entries) {
      test('is malformed with ${entry.key}', () async {
        answer = (_) => _json(entry.value());
        final error = await thrown(client().listPage());
        expect(error, isA<PhotosAlbumsMalformed>());
        expect(seen, hasLength(1));
      });
    }

    test(
      'is malformed for a body that is not JSON, with no text of it',
      () async {
        answer = (_) => http.Response('<html>$_secret</html>', 200);
        final error = await thrown(client().listPage());
        expect(error, isA<PhotosAlbumsMalformed>());
        expect('$error', isNot(contains(_secret)));
      },
    );

    test('is malformed for an empty body', () async {
      answer = (_) => http.Response('', 200);
      expect(await thrown(client().listPage()), isA<PhotosAlbumsMalformed>());
    });

    for (final status in [201, 202, 204, 206]) {
      test('is malformed for a $status answer', () async {
        answer = (_) =>
            _json({'items': <Object?>[], 'next_cursor': null}, status);
        expect(await thrown(client().listPage()), isA<PhotosAlbumsMalformed>());
      });
    }

    final refused = <String, (int, String)>{
      '400 validation': (400, 'urn:stube:problem:validation'),
      '403 forbidden': (403, 'urn:stube:problem:forbidden'),
      '429 rate limited': (429, 'urn:stube:problem:rate-limited'),
      '503 library-too-large': (503, 'urn:stube:problem:library-too-large'),
      '500': (500, 'urn:stube:problem:internal'),
    };
    for (final entry in refused.entries) {
      test('is a problem for ${entry.key}, after one request', () async {
        answer = (_) => _problem(
          entry.value.$1,
          entry.value.$2,
          headers: {if (entry.value.$1 == 429) 'retry-after': '7'},
        );
        final error = await thrown(client().listPage());
        expect(error, isA<StubeProblem>());
        expect((error! as StubeProblem).status, entry.value.$1);
        expect(seen, hasLength(1));
        if (entry.value.$1 == 429) {
          expect(
            (error as StubeProblem).retryAfter,
            const Duration(seconds: 7),
          );
        }
      });
    }

    for (final limit in [0, -1, 201, 1000]) {
      test('refuses the limit $limit before any request', () async {
        expect(
          await thrown(client().listPage(limit: limit)),
          isA<ArgumentError>(),
        );
        expect(seen, isEmpty);
      });
    }

    test('refuses an empty cursor before any request', () async {
      expect(await thrown(client().listPage(cursor: '')), isA<ArgumentError>());
      expect(seen, isEmpty);
    });

    test('sends nothing when the session is not current', () async {
      current = false;
      expect(await thrown(client().listPage()), isNotNull);
      expect(seen, isEmpty);
    });
  });

  group('the add', () {
    final assets = [_asset(1), _asset(2)];

    http.Response added(List<String> ids) =>
        _json({'added': ids, 'skipped': <Object?>[]});

    test(
      'is one POST with the exact path, key, content type and bytes',
      () async {
        answer = (_) => added(assets);

        final result = await client().addAssets(
          _albumId,
          assets,
          idempotencyKey: _key,
        );

        expect(seen, hasLength(1));
        final request = seen.single;
        expect(request.method, 'POST');
        expect(
          request.url.toString(),
          'https://home.example.test/api/photos/v1/albums/$_uuid/assets',
        );
        expect(request.headers['idempotency-key'], '"$_key"');
        expect(request.headers['content-type'], startsWith('application/json'));
        expect(request.headers['authorization'], 'Bearer active-token');
        expect(
          utf8.decode(request.bodyBytes),
          '{"assets":["${_asset(1)}","${_asset(2)}"]}',
        );
        expect(request.followRedirects, isFalse);
        expect(result.added, assets.toSet());
        expect(result.skipped, isEmpty);
      },
    );

    test('quotes the key as StubeClient.post does', () async {
      final posted = <http.Request>[];
      final runtime = api.StubeClient(
        baseUrl: Uri.parse('https://home.example.test'),
        httpClient: MockClient((request) async {
          posted.add(request);
          return _json({});
        }),
      );
      await runtime.post<Object?>('/x', body: {}, idempotencyKey: _key);
      answer = (_) => added(assets);
      await client().addAssets(_albumId, assets, idempotencyKey: _key);

      expect(
        seen.single.headers['idempotency-key'],
        posted.single.headers['idempotency-key'],
      );
    });

    test(
      'sends the same bytes and key for the same item and album, every time',
      () async {
        answer = (_) => added(assets);
        final c = client();
        for (var i = 0; i < 3; i++) {
          await c.addAssets(_albumId, assets, idempotencyKey: _key);
        }
        expect(seen, hasLength(3));
        expect({
          for (final r in seen) base64.encode(r.bodyBytes),
        }, hasLength(1));
        expect({
          for (final r in seen) r.headers['idempotency-key'],
        }, hasLength(1));
        expect({for (final r in seen) r.url.toString()}, hasLength(1));
      },
    );

    test('keeps the order of the caller', () async {
      final reversed = assets.reversed.toList();
      answer = (_) => added(reversed);
      await client().addAssets(_albumId, reversed, idempotencyKey: _key);
      expect(
        utf8.decode(seen.single.bodyBytes),
        '{"assets":["${_asset(2)}","${_asset(1)}"]}',
      );
    });

    test('reads a mixed partition', () async {
      answer = (_) => _json({
        'added': [_asset(1)],
        'skipped': [
          {'id': _asset(2), 'reason': 'already-present'},
          {'id': _asset(3), 'reason': 'not-found'},
          {'id': _asset(4), 'reason': 'forbidden'},
        ],
      });
      final result = await client().addAssets(_albumId, [
        _asset(1),
        _asset(2),
        _asset(3),
        _asset(4),
      ], idempotencyKey: _key);
      expect(result.added, {_asset(1)});
      expect(result.skipped, {
        _asset(2): AlbumAssetSkip.alreadyPresent,
        _asset(3): AlbumAssetSkip.notFound,
        _asset(4): AlbumAssetSkip.forbidden,
      });
    });

    final defects = <String, Map<String, Object?> Function()>{
      'an id both added and skipped': () => {
        'added': [_asset(1), _asset(2)],
        'skipped': [
          {'id': _asset(2), 'reason': 'already-present'},
        ],
      },
      'a duplicate in added': () => {
        'added': [_asset(1), _asset(1)],
        'skipped': <Object?>[],
      },
      'a duplicate in skipped': () => {
        'added': [_asset(1)],
        'skipped': [
          {'id': _asset(2), 'reason': 'not-found'},
          {'id': _asset(2), 'reason': 'not-found'},
        ],
      },
      'an omission': () => {
        'added': [_asset(1)],
        'skipped': <Object?>[],
      },
      'nothing at all': () => {'added': <Object?>[], 'skipped': <Object?>[]},
      'an unexpected id': () => {
        'added': [_asset(1), _asset(2), _asset(9)],
        'skipped': <Object?>[],
      },
      'an unexpected id instead of a requested one': () => {
        'added': [_asset(1), _asset(9)],
        'skipped': <Object?>[],
      },
      'an unknown reason': () => {
        'added': [_asset(1)],
        'skipped': [
          {'id': _asset(2), 'reason': 'full'},
        ],
      },
      'a reason that is missing': () => {
        'added': [_asset(1)],
        'skipped': [
          {'id': _asset(2)},
        ],
      },
      'a reason with another case': () => {
        'added': [_asset(1)],
        'skipped': [
          {'id': _asset(2), 'reason': 'Already-Present'},
        ],
      },
      'a non-string added id': () => {
        'added': [_asset(1), 2],
        'skipped': <Object?>[],
      },
      'a non-string skipped id': () => {
        'added': [_asset(1)],
        'skipped': [
          {'id': 2, 'reason': 'not-found'},
        ],
      },
      'added missing': () => {'skipped': <Object?>[]},
      'skipped missing': () => {
        'added': [_asset(1), _asset(2)],
      },
      'added not a list': () => {'added': 'x', 'skipped': <Object?>[]},
      'skipped not a list': () => {
        'added': [_asset(1), _asset(2)],
        'skipped': 'x',
      },
      'a skipped entry that is not an object': () => {
        'added': [_asset(1)],
        'skipped': ['x'],
      },
      'added null': () => {'added': null, 'skipped': <Object?>[]},
    };
    for (final entry in defects.entries) {
      test('is malformed with ${entry.key}', () async {
        answer = (_) => _json(entry.value());
        final error = await thrown(
          client().addAssets(_albumId, assets, idempotencyKey: _key),
        );
        expect(error, isA<PhotosAlbumsMalformed>());
        expect(seen, hasLength(1));
      });
    }

    test('is malformed for an empty body, a non-object body, not JSON, and any status but 200', () async {
      for (final response in <http.Response>[
        http.Response('', 200),
        http.Response('[]', 200),
        http.Response('<html>$_secret</html>', 200),
        http.Response('', 204),
        _json({'added': assets, 'skipped': <Object?>[]}, 201),
        _json({'added': assets, 'skipped': <Object?>[]}, 202),
      ]) {
        seen.clear();
        answer = (_) => response;
        final error = await thrown(
          client().addAssets(_albumId, assets, idempotencyKey: _key),
        );
        expect(error, isA<PhotosAlbumsMalformed>());
        expect('$error', isNot(contains(_secret)));
        expect(seen, hasLength(1));
      }
    });

    final refused = <String, (int, String)>{
      'the album limit': (409, 'urn:stube:problem:photos:album-limit'),
      'a request in flight': (409, 'urn:stube:problem:conflict'),
      'validation': (400, 'urn:stube:problem:validation'),
      'a reused key': (422, 'urn:stube:problem:idempotency-key-reused'),
      'forbidden': (403, 'urn:stube:problem:forbidden'),
      'not found': (404, 'urn:stube:problem:not-found'),
      'rate limiting': (429, 'urn:stube:problem:rate-limited'),
      'a server error': (500, 'urn:stube:problem:internal'),
    };
    for (final entry in refused.entries) {
      test(
        'is a problem for ${entry.key}, and nothing is sent twice',
        () async {
          answer = (_) => _problem(
            entry.value.$1,
            entry.value.$2,
            headers: {if (entry.value.$1 == 429) 'retry-after': '9'},
          );
          final error = await thrown(
            client().addAssets(_albumId, assets, idempotencyKey: _key),
          );
          expect(error, isA<StubeProblem>());
          final problem = error! as StubeProblem;
          expect(problem.status, entry.value.$1);
          expect(problem.type, entry.value.$2);
          expect(seen, hasLength(1), reason: 'no 409 replay, no second POST');
          if (entry.value.$1 == 429) {
            expect(problem.retryAfter, const Duration(seconds: 9));
          }
        },
      );
    }

    test('does not repeat the POST after a dropped connection', () async {
      transportError = http.ClientException('reset $_secret');
      final error = await thrown(
        client().addAssets(_albumId, assets, idempotencyKey: _key),
      );
      expect(error, isA<http.ClientException>());
      expect(seen, hasLength(1));
    });

    final badInput = <String, (String, List<String>, String)>{
      'no assets': (_albumId, [], _key),
      '501 assets': (_albumId, [for (var i = 0; i < 501; i++) _asset(i)], _key),
      'a duplicate asset': (_albumId, [_asset(1), _asset(1)], _key),
      'a local asset id': (_albumId, [_uuid], _key),
      'an asset id of another type': (_albumId, [_albumId], _key),
      'an upper case asset id': (_albumId, [_asset(1).toUpperCase()], _key),
      'a local album id': (_uuid, [_asset(1)], _key),
      'an album id of another type': (_asset(1), [_asset(1)], _key),
      'an upper case album id': (_albumId.toUpperCase(), [_asset(1)], _key),
      'an album id with a path': ('$_albumId/../x', [_asset(1)], _key),
      'an empty key': (_albumId, [_asset(1)], ''),
      'a key with a quote': (_albumId, [_asset(1)], 'a"b'),
      'a key with a backslash': (_albumId, [_asset(1)], r'a\b'),
      'a key with a space': (_albumId, [_asset(1)], 'a b'),
      'a key with a newline': (_albumId, [_asset(1)], 'a\nb'),
      'a key of 129 characters': (_albumId, [_asset(1)], 'k' * 129),
      'a key that is not ASCII': (_albumId, [_asset(1)], 'k\u00e9'),
    };
    for (final entry in badInput.entries) {
      test('refuses ${entry.key} before any request', () async {
        final error = await thrown(
          client().addAssets(
            entry.value.$1,
            entry.value.$2,
            idempotencyKey: entry.value.$3,
          ),
        );
        expect(error, isA<ArgumentError>());
        expect('$error', isNot(contains(_uuid)));
        expect(seen, isEmpty);
      });
    }

    test('takes 500 assets and a key of 128 characters', () async {
      final ids = [for (var i = 0; i < 500; i++) _asset(i)];
      answer = (_) => added(ids);
      final result = await client().addAssets(
        _albumId,
        ids,
        idempotencyKey: 'k' * 128,
      );
      expect(result.added, hasLength(500));
    });

    test('sends nothing when the session is not current, and checks again on the next call', () async {
      answer = (_) => added(assets);
      final c = client();
      await c.addAssets(_albumId, assets, idempotencyKey: _key);
      current = false;
      expect(
        await thrown(c.addAssets(_albumId, assets, idempotencyKey: _key)),
        isNotNull,
      );
      expect(seen, hasLength(1));
    });

    // The caller's list is theirs to change once the call has started: the request and
    // the check of the answer both rest on the list as it was when the call was made.
    group('a list the caller changes while the answer is awaited', () {
      final mutations = <String, void Function(List<String>)>{
        'an element replaced': (ids) => ids[0] = _asset(9),
        'an element appended': (ids) => ids.add(_asset(9)),
        'cleared': (ids) => ids.clear(),
      };

      // Sends [original], changes the caller's list once the request is captured, then
      // lets [reply] answer (given the ids as they were) and returns what the call did.
      Future<Object?> held(
        void Function(List<String>) mutate,
        Object? Function(List<String> original) reply,
        List<http.Request> sent,
      ) async {
        final original = [_asset(1), _asset(2)];
        final ids = [...original];
        final captured = Completer<void>();
        final release = Completer<void>();
        final held = PhotosAlbumsClient.forSession(
          session,
          httpClient: MockClient((request) async {
            sent.add(request);
            captured.complete();
            await release.future;
            return _json(reply(original));
          }),
          isCurrent: () => current,
          onAuthenticationFailure: (_) async => authFailures++,
        );
        final call = held.addAssets(_albumId, ids, idempotencyKey: _key);
        await captured.future;
        mutate(ids);
        release.complete();
        try {
          return await call;
        } on Object catch (e) {
          return e;
        }
      }

      for (final entry in mutations.entries) {
        test(
          '${entry.key}: the answer for what was sent is accepted',
          () async {
            final sent = <http.Request>[];

            final result = await held(
              entry.value,
              (original) => {'added': original, 'skipped': <Object?>[]},
              sent,
            );

            expect(result, isA<AlbumAssetsAdded>());
            expect((result as AlbumAssetsAdded).added, {_asset(1), _asset(2)});
            expect(
              utf8.decode(sent.single.bodyBytes),
              '{"assets":["${_asset(1)}","${_asset(2)}"]}',
            );
          },
        );

        test(
          '${entry.key}: an answer that fits only the changed list is malformed',
          () async {
            final sent = <http.Request>[];
            final changed = [_asset(1), _asset(2)];
            entry.value(changed);

            final result = await held(
              entry.value,
              (_) => {'added': changed, 'skipped': <Object?>[]},
              sent,
            );

            expect(result, isA<PhotosAlbumsMalformed>());
          },
        );
      }
    });
  });

  // The deadline of an add gates the dispatch, once and last, and only the dispatch.
  group('the add with a deadline', () {
    final assets = [_asset(1), _asset(2)];
    String bodyOf(List<String> ids) =>
        jsonEncode({'assets': ids}).replaceAll(' ', '');

    http.Response added(List<String> ids) =>
        _json({'added': ids, 'skipped': <Object?>[]});

    // What the call gave, or what it threw.
    Future<Object?> outcome(Future<Object?> call) async {
      try {
        return await call;
      } on Object catch (e) {
        return e;
      }
    }

    PhotosAlbumsClient over(
      Future<http.Response> Function(http.Request) call,
    ) => PhotosAlbumsClient.forSession(
      session,
      httpClient: MockClient((request) async {
        seen.add(request);
        return call(request);
      }),
      isCurrent: () => current,
      onAuthenticationFailure: (_) async => authFailures++,
    );

    test('past the deadline nothing is sent', () async {
      final result = await thrown(
        client().addAssets(
          _albumId,
          assets,
          idempotencyKey: _key,
          pastDeadline: () => true,
        ),
      );

      expect(result, isA<RequestPastDeadline>());
      expect(seen, isEmpty);
    });

    test('in time it is the same one request, under the same key', () async {
      answer = (_) => added(assets);

      final result = await client().addAssets(
        _albumId,
        assets,
        idempotencyKey: _key,
        pastDeadline: () => false,
      );

      expect(result.added, assets.toSet());
      expect(seen, hasLength(1));
      expect(seen.single.headers['idempotency-key'], '"$_key"');
      expect(utf8.decode(seen.single.bodyBytes), bodyOf(assets));
    });

    test('the deadline is asked once, right before the transport', () async {
      final order = <String>[];
      final c = over((request) async {
        order.add('sent');
        return added(assets);
      });

      await c.addAssets(
        _albumId,
        assets,
        idempotencyKey: _key,
        pastDeadline: () {
          order.add('asked');
          return false;
        },
      );

      expect(order, ['asked', 'sent']);
    });

    test('the answer of a request sent in time counts, however late', () async {
      var pastNow = false;
      final c = over((request) async {
        pastNow = true;
        return added(assets);
      });

      final result = await c.addAssets(
        _albumId,
        assets,
        idempotencyKey: _key,
        pastDeadline: () => pastNow,
      );

      expect(pastNow, isTrue);
      expect(result.added, assets.toSet());
      expect(seen, hasLength(1));
    });

    test(
      'a deadline that cannot be read sends nothing, and says nothing',
      () async {
        final result = await thrown(
          client().addAssets(
            _albumId,
            assets,
            idempotencyKey: _key,
            pastDeadline: () => throw StateError(_secret),
          ),
        );

        expect(result, isA<http.ClientException>());
        expect('$result', isNot(contains(_secret)));
        expect(seen, isEmpty);
      },
    );

    test('overlapping adds keep each its own deadline', () async {
      for (final pastFirst in [true, false]) {
        seen.clear();
        final release = Completer<void>();
        final c = over((request) async {
          await release.future;
          return added(
            ((jsonDecode(request.body) as Map)['assets'] as List)
                .cast<String>(),
          );
        });

        final first = outcome(
          c.addAssets(
            _albumId,
            [_asset(1)],
            idempotencyKey: 'k-1',
            pastDeadline: () => pastFirst,
          ),
        );
        final second = outcome(
          c.addAssets(
            _albumId,
            [_asset(2)],
            idempotencyKey: 'k-2',
            pastDeadline: () => !pastFirst,
          ),
        );
        await Future<void>.delayed(Duration.zero);
        release.complete();
        final results = await Future.wait([first, second]);

        expect(
          results[pastFirst ? 0 : 1],
          isA<RequestPastDeadline>(),
          reason: 'the one past its deadline is held back',
        );
        expect(
          results[pastFirst ? 1 : 0],
          isA<AlbumAssetsAdded>(),
          reason: 'the other one is not touched by it',
        );
        expect(seen, hasLength(1));
        expect(
          seen.single.headers['idempotency-key'],
          pastFirst ? '"k-2"' : '"k-1"',
        );
      }
    });

    test('a call without a deadline is not given the last one', () async {
      answer = (_) => added(assets);
      final c = client();
      await thrown(
        c.addAssets(
          _albumId,
          assets,
          idempotencyKey: _key,
          pastDeadline: () => true,
        ),
      );

      final result = await c.addAssets(_albumId, assets, idempotencyKey: _key);

      expect(result.added, assets.toSet());
      expect(seen, hasLength(1));
      expect(RequestDeadline.current, isNull);
    });

    test(
      'the deadline is the request\'s own, read from the zone of the call',
      () {
        bool past() => false;
        expect(RequestDeadline.current, isNull);
        RequestDeadline.run(past, () {
          expect(RequestDeadline.current, same(past));
          RequestDeadline.checkBeforeSend(RequestDeadline.current);
        });
        expect(RequestDeadline.current, isNull);
        expect(
          () => RequestDeadline.checkBeforeSend(() => true),
          throwsA(isA<RequestPastDeadline>()),
        );
        RequestDeadline.checkBeforeSend(null);
      },
    );
  });

  group('a 401', () {
    http.Response goodRefresh() => _json({
      'access_token': 'fresh-token',
      'refresh_token': 'rotated-refresh',
      'expires_in': 3600,
    });

    test(
      'on the list refreshes once and repeats the GET with the new token',
      () async {
        refreshAnswer = goodRefresh;
        var n = 0;
        answer = (_) => n++ == 0
            ? _problem(401, 'urn:stube:problem:unauthenticated')
            : _json({
                'items': [_album(_albumId)],
                'next_cursor': null,
              });

        final page = await client().listPage();

        expect(page.items, hasLength(1));
        expect(refreshes, 1);
        expect(seen, hasLength(2));
        expect(seen.map((r) => r.method), ['GET', 'GET']);
        expect(seen.last.headers['authorization'], 'Bearer fresh-token');
      },
    );

    test('on the list twice ends the session and throws', () async {
      refreshAnswer = goodRefresh;
      answer = (_) => _problem(401, 'urn:stube:problem:unauthenticated');
      final error = await thrown(client().listPage());
      expect(error, isA<StubeProblem>());
      expect(seen, hasLength(2));
      expect(authFailures, 1);
    });

    test('on the add is never replayed: the body stream is spent', () async {
      refreshAnswer = goodRefresh;
      answer = (_) => _problem(401, 'urn:stube:problem:unauthenticated');

      final error = await thrown(
        client().addAssets(_albumId, [_asset(1)], idempotencyKey: _key),
      );

      expect(error, isA<StubeProblem>());
      expect((error! as StubeProblem).status, 401);
      expect(seen, hasLength(1), reason: 'no second POST');
      expect(refreshes, 1, reason: 'the token is refreshed, the POST is not');
      expect(seen.single.method, 'POST');
    });

    test(
      'on the add with a failing refresh is still one POST and a problem',
      () async {
        answer = (_) => _problem(401, 'urn:stube:problem:unauthenticated');
        final error = await thrown(
          client().addAssets(_albumId, [_asset(1)], idempotencyKey: _key),
        );
        expect(error, isA<StubeProblem>());
        expect(seen, hasLength(1));
      },
    );
  });

  group('a token that is not a usable bearer credential', () {
    final bearer = RegExp(r'^Bearer [\x21-\x7e]+$');
    final unusable = <String>[
      '',
      '   ',
      '\t',
      ' padded ',
      'tok\r\nX-Evil: 1',
      'a b',
      'tök',
    ];
    for (final token in unusable) {
      test('${jsonEncode(token)} sends nothing', () async {
        session = await openSession(token: token);
        answer = (_) => _json({'items': <Object?>[], 'next_cursor': null});

        final listed = await thrown(client().listPage());
        final added = await thrown(
          client().addAssets(_albumId, [_asset(1)], idempotencyKey: _key),
        );

        expect(listed, isNotNull);
        expect(added, isNotNull);
        expect(seen, isEmpty);
        expect('$listed$added', isNot(contains('X-Evil')));
      });
    }

    test('a usable token is sent as held', () async {
      for (final token in ['a.b-c_d~e+f/g==', 'x']) {
        seen.clear();
        session = await openSession(token: token);
        await client().listPage();
        expect(seen.single.headers['authorization'], 'Bearer $token');
        expect(seen.single.headers['authorization'], matches(bearer));
      }
    });

    test('no token at all sends nothing', () async {
      session = await openSession(withToken: false);
      expect(await thrown(client().listPage()), isNotNull);
      expect(seen, isEmpty);
    });
  });

  group('what an error says', () {
    test('holds no body, token, or URL of the request', () async {
      answer = (_) => _problem(500, 'urn:stube:problem:internal');
      final errors = [
        await thrown(client().listPage()),
        await thrown(
          client().addAssets(_albumId, [_asset(1)], idempotencyKey: _key),
        ),
        await thrown(client().addAssets(_albumId, [], idempotencyKey: _key)),
      ];
      for (final error in errors) {
        expect('$error', isNot(contains('active-token')));
        expect('$error', isNot(contains(_key)));
      }
    });
  });
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show id, owner;

const _origin = 'https://home.example';
const _tokenPath = '/oauth/token';
const _accountId = 'acct';
final _server = Uri.parse(_origin);

class _Secrets implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

class _TestClock {
  Duration mono = Duration.zero;
  DateTime wall = DateTime.utc(2030);

  Duration monotonic() => mono;
  DateTime wallTime() => wall;
}

class _BytesSource implements UploadSource {
  _BytesSource(this.bytes);
  final List<int> bytes;

  @override
  Stream<List<int>> open(int offset, int length) =>
      Stream.value(bytes.sublist(offset, offset + length));
}

String _jwt(String value, {String household = 'home'}) {
  String encode(Object value) =>
      base64Url.encode(utf8.encode(jsonEncode(value))).replaceAll('=', '');
  return '${encode({'alg': 'none'})}.${encode({'sub': value, 'hh': household})}.sig';
}

http.Response _tokenOk({
  String access = 'access-1',
  String refresh = 'refresh-1',
  String household = 'home',
  int expiresIn = 600,
}) => http.Response(
  jsonEncode({
    'access_token': _jwt(access, household: household),
    'refresh_token': refresh,
    'expires_in': expiresIn,
    'scope': 'files:read files:write',
  }),
  200,
  headers: {'content-type': 'application/json'},
);

http.Response _json(Object value, {int status = 200}) => http.Response(
  jsonEncode(value),
  status,
  headers: {'content-type': 'application/json'},
);

void main() {
  late Directory temp;
  late _Secrets secrets;
  late List<http.Request> tokenPosts;
  late List<http.Request> fileRequests;
  final uri = Uri.parse('$_origin/api/files/v1/spaces');

  setUp(() {
    temp = Directory.systemTemp.createTempSync('stube-refresh-test-');
    secrets = _Secrets();
    tokenPosts = [];
    fileRequests = [];
  });

  tearDown(() => temp.deleteSync(recursive: true));

  MockClient transport(
    Future<http.Response> Function(http.Request request) answerToken, {
    Future<http.Response> Function(http.Request request)? answerFile,
  }) => MockClient((request) async {
    if (request.url.path == _tokenPath) {
      tokenPosts.add(request);
      return answerToken(request);
    }
    fileRequests.add(request);
    return answerFile?.call(request) ?? http.Response('ok', 200);
  });

  Future<TokenManager> seededManager(
    http.Client httpClient, {
    DateTime Function()? clock,
    String household = 'home',
    bool expired = true,
  }) async {
    final manager = TokenManager.forAccount(
      server: _server,
      accountId: _accountId,
      secrets: secrets,
      tokenEndpoint: Uri.parse('$_origin$_tokenPath'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: httpClient,
      clock: clock,
    );
    final now = (clock ?? DateTime.now)();
    await manager.adopt(
      TokenSet(
        accessToken: _jwt('access-old', household: household),
        refreshToken: 'refresh-0',
        expiresAt: expired
            ? now.subtract(const Duration(seconds: 1))
            : now.add(const Duration(minutes: 10)),
        scopes: const ['files:read', 'files:write'],
      ),
      SignedInAccount(
        subject: _accountId,
        sessionId: 'sid',
        household: household,
      ),
      server: _server,
    );
    return manager;
  }

  Future<BoundClient> boundClient(
    http.Client httpClient,
    TokenManager manager, {
    _TestClock? clock,
  }) async => BoundClient.forManager(
    httpClient,
    manager,
    'home',
    wallClock: clock?.wallTime,
    monotonicClock: clock?.monotonic,
  );

  Future<void> expectLatched(BoundClient client, int tokenPostCount) async {
    await expectLater(client.get(uri), throwsA(isA<SignedOut>()));
    expect(tokenPosts, hasLength(tokenPostCount));
    expect(fileRequests, isEmpty);
  }

  test('timed_out_refresh_retries_once_then_authorizes_one_request', () async {
    final clock = _TestClock();
    final access = _jwt('access-2');
    final clientTransport = transport((request) async {
      if (tokenPosts.length == 1) {
        clock.mono = const Duration(milliseconds: 34999);
        clock.wall = clock.wall.add(const Duration(milliseconds: 34999));
        throw TimeoutException('lost');
      }
      return _tokenOk(access: 'access-2', refresh: 'refresh-2');
    });
    final manager = await seededManager(clientTransport);
    final client = await boundClient(clientTransport, manager, clock: clock);

    final response = await client.get(
      Uri.parse('$_origin/api/files/v1/spaces'),
    );

    expect(response.statusCode, 200);
    expect(tokenPosts, hasLength(2));
    expect(tokenPosts[0].body, tokenPosts[1].body);
    expect(tokenPosts[0].body, contains('grant_type=refresh_token'));
    expect(tokenPosts[0].body, contains('refresh_token=refresh-0'));
    expect(fileRequests, hasLength(1));
    expect(fileRequests.single.headers['Authorization'], 'Bearer $access');
  });

  final retryFailures = <String, Future<http.Response> Function()>{
    'timeout': () async => throw TimeoutException('still lost'),
    'client_exception': () async =>
        throw http.ClientException('offline', Uri.parse(_origin)),
    'service_unavailable': () async => http.Response('{}', 503),
    'malformed_success': () async => http.Response('not json', 200),
    'invalid_grant': () async => _json({'error': 'invalid_grant'}, status: 400),
  };
  for (final entry in retryFailures.entries) {
    test(
      'failed_timeout_retry_${entry.key}_latches_without_further_sends',
      () async {
        final clientTransport = transport((request) async {
          if (tokenPosts.length == 1) throw TimeoutException('lost');
          return entry.value();
        });
        final manager = await seededManager(clientTransport);
        final client = await boundClient(clientTransport, manager);

        await expectLatched(client, 2);
        await expectLatched(client, 2);
      },
    );
  }

  Future<void> expectDeniedAfterLateClock(
    void Function(_TestClock clock) advance,
  ) async {
    final clock = _TestClock();
    final clientTransport = transport((request) async {
      if (tokenPosts.length == 1) {
        advance(clock);
        throw TimeoutException('lost');
      }
      return _tokenOk();
    });
    final manager = await seededManager(clientTransport);
    final client = await boundClient(clientTransport, manager, clock: clock);

    await expectLatched(client, 1);
    await expectLatched(client, 1);
  }

  test('retry_is_denied_when_monotonic_elapsed_reaches_35s', () async {
    await expectDeniedAfterLateClock((clock) {
      clock.mono = const Duration(seconds: 35);
      clock.wall = clock.wall.add(const Duration(seconds: 1));
    });
  });

  test('retry_is_denied_when_wall_elapsed_reaches_35s', () async {
    await expectDeniedAfterLateClock((clock) {
      clock.mono = const Duration(seconds: 1);
      clock.wall = clock.wall.add(const Duration(seconds: 35));
    });
  });

  final firstFailures = <String, Future<http.Response> Function()>{
    'service_unavailable': () async => http.Response('{}', 503),
    'invalid_grant': () async => _json({'error': 'invalid_grant'}, status: 400),
  };
  for (final entry in firstFailures.entries) {
    test('first_${entry.key}_sends_no_retry', () async {
      final clientTransport = transport((request) async => entry.value());
      final manager = await seededManager(clientTransport);
      final client = await boundClient(clientTransport, manager);

      await expectLater(client.get(uri), throwsA(isA<SignedOut>()));
      expect(tokenPosts, hasLength(1));
      expect(fileRequests, isEmpty);
    });
  }

  test('first_handshake_failure_then_timeout_does_not_retry', () async {
    final clientTransport = transport((request) async {
      if (tokenPosts.length == 1) {
        throw const HandshakeException('Connection terminated');
      }
      throw TimeoutException('lost');
    });
    final manager = await seededManager(clientTransport);
    final client = await boundClient(clientTransport, manager);

    await expectLater(client.get(uri), throwsA(isA<HandshakeException>()));
    expect(tokenPosts, hasLength(1));
    expect(fileRequests, isEmpty);

    await expectLatched(client, 2);
    await expectLatched(client, 2);
  });

  test('timeout_after_unreachable_latches_without_retry', () async {
    final clientTransport = transport((request) async {
      if (tokenPosts.length == 1) {
        throw http.ClientException('offline', Uri.parse(_origin));
      }
      if (tokenPosts.length == 2) throw TimeoutException('lost');
      return _tokenOk(access: 'access-3', refresh: 'refresh-3');
    });
    final manager = await seededManager(clientTransport);
    final client = await boundClient(clientTransport, manager);

    await expectLater(client.get(uri), throwsA(isA<http.ClientException>()));
    expect(tokenPosts, hasLength(1));
    expect(fileRequests, isEmpty);

    await expectLatched(client, 2);
    await expectLatched(client, 2);
  });

  test('concurrent_callers_share_one_refresh_retry', () async {
    final firstStarted = Completer<void>();
    final firstGate = Completer<void>();
    final access = _jwt('access-shared');
    final clientTransport = transport((request) async {
      if (tokenPosts.length == 1) {
        firstStarted.complete();
        await firstGate.future;
        throw TimeoutException('lost');
      }
      return _tokenOk(access: 'access-shared', refresh: 'refresh-shared');
    });
    final manager = await seededManager(clientTransport);
    final client = await boundClient(clientTransport, manager);
    final first = client.get(Uri.parse('$_origin/api/files/v1/spaces'));
    await firstStarted.future;
    final second = client.get(Uri.parse('$_origin/api/files/v1/spaces'));
    await Future<void>.delayed(Duration.zero);
    firstGate.complete();
    final responses = await Future.wait([first, second]);

    expect(responses.map((r) => r.statusCode), [200, 200]);
    expect(tokenPosts, hasLength(2));
    expect(tokenPosts[0].body, tokenPosts[1].body);
    expect(fileRequests, hasLength(2));
    expect(
      fileRequests.map((r) => r.headers['Authorization']),
      everyElement('Bearer $access'),
    );
  });

  test(
    'timeout_retry_with_changed_household_latches_signed_out_without_sending',
    () async {
      final clientTransport = transport((request) async {
        if (tokenPosts.length == 1) throw TimeoutException('lost');
        return _tokenOk(
          access: 'access-other',
          refresh: 'refresh-other',
          household: 'other',
        );
      });
      final manager = await seededManager(clientTransport);
      final client = await boundClient(clientTransport, manager);

      await expectLatched(client, 2);
      await expectLatched(client, 2);
    },
  );

  test(
    'timeout_with_wrong_household_at_first_failure_latches_signed_out',
    () async {
      final clientTransport = transport((request) async {
        throw TimeoutException('lost');
      });
      final manager = await seededManager(clientTransport, household: 'other');
      final client = await boundClient(clientTransport, manager);

      await expectLatched(client, 1);
      await expectLatched(client, 1);
    },
  );

  test(
    'repeated_offline_refresh_errors_retry_later_and_recover_without_latch',
    () async {
      var now = DateTime.utc(2030);
      final access1 = _jwt('access-1');
      final access2 = _jwt('access-2');
      final clientTransport = transport((request) async {
        return switch (tokenPosts.length) {
          1 || 2 => throw http.ClientException('offline', Uri.parse(_origin)),
          3 => _tokenOk(access: 'access-1', refresh: 'refresh-1'),
          4 => throw TimeoutException('lost'),
          _ => _tokenOk(access: 'access-2', refresh: 'refresh-2'),
        };
      });
      final manager = await seededManager(clientTransport, clock: () => now);
      final client = await boundClient(clientTransport, manager);

      await expectLater(client.get(uri), throwsA(isA<http.ClientException>()));
      await expectLater(client.get(uri), throwsA(isA<http.ClientException>()));
      expect(tokenPosts, hasLength(2));
      expect(fileRequests, isEmpty);

      final first = await client.get(uri);
      expect(first.statusCode, 200);
      expect(tokenPosts, hasLength(3));
      expect(fileRequests, hasLength(1));
      expect(fileRequests.single.headers['Authorization'], 'Bearer $access1');

      now = now.add(const Duration(seconds: 541));
      final second = await client.get(uri);
      expect(second.statusCode, 200);
      expect(tokenPosts, hasLength(5));
      expect(tokenPosts[3].body, tokenPosts[4].body);
      expect(fileRequests, hasLength(2));
      expect(fileRequests.last.headers['Authorization'], 'Bearer $access2');
    },
  );

  test(
    'timed_out_refresh_retry_publishes_queued_edit_once_and_keeps_pairing',
    () async {
      var now = DateTime.utc(2030);
      var body = 'train';
      var version = 1;
      final writes = <http.Request>[];
      String hashOf(String text) => digest(utf8.encode(text));
      Map<String, Object> node() => {
        'id': id,
        'parent': folder,
        'kind': 'file',
        'name': 'Trip.txt',
        'origin': 'managed',
        'version': 78,
        'content_version': version,
        'blake3': hashOf(body),
      };
      final edited = 'bus';
      final editedHash = hashOf(edited);
      final access = _jwt('access-2');
      final clientTransport = transport(
        (request) async {
          if (tokenPosts.length == 1) throw TimeoutException('lost');
          return _tokenOk(access: 'access-2', refresh: 'refresh-2');
        },
        answerFile: (request) async {
          if (request.url.path.endsWith('/blobs/check')) {
            return _json({
              'present': [
                {'blake3': editedHash, 'expires_at': '2099-01-02T03:04:05Z'},
              ],
              'absent': <String>[],
            });
          }
          if (request.url.path.endsWith('/content') &&
              request.method == 'PUT') {
            writes.add(request);
            if (request.headers['if-match'] != '"$version"') {
              return http.Response('{}', 412);
            }
            body = edited;
            version++;
            return _json(node());
          }
          if (request.url.path.endsWith('/content')) {
            return http.Response(body, 200);
          }
          if (request.url.path.contains('/nodes/')) return _json(node());
          return _json({
            'items': [node()],
            'next_cursor': null,
          });
        },
      );
      // Start with a live token, then expire it for the queued check.
      final manager = await seededManager(
        clientTransport,
        clock: () => now,
        expired: false,
      );
      final home = Directory('${temp.path}/journal')..createSync();
      final client = StubeClient(
        baseUrl: _server,
        httpClient: await boundClient(clientTransport, manager),
      );
      final pair = Pair(home, client, owner);
      await pair.start(folder);
      expect(pair.folder, folder);
      final draft = File('${pair.local.path}/Trip.txt')
        ..writeAsStringSync(edited);

      now = now.add(const Duration(seconds: 541));
      await pair.check();

      expect(tokenPosts, hasLength(2));
      expect(tokenPosts[0].body, tokenPosts[1].body);
      expect(writes, hasLength(1));
      expect(writes.single.headers['If-Match'], '"1"');
      expect(writes.single.headers['Authorization'], 'Bearer $access');
      expect(body, edited);
      expect(version, 2);
      expect(draft.readAsStringSync(), edited);
      expect(pair.folder, folder);
      expect(File('${home.path}/pair.json').existsSync(), isTrue);
      final journal = jsonDecode(
        File('${home.path}/pair.json').readAsStringSync(),
      ) as Map<String, dynamic>;
      final entry =
          (journal['entries'] as Map<String, dynamic>)['Trip.txt']
              as Map<String, dynamic>;
      expect(entry['pending'], isNull);
    },
  );

  test(
    'uploader_deadline_during_refresh_lookup_sends_no_cancelled_upload',
    () async {
      final retryStarted = Completer<void>();
      final retryGate = Completer<http.Response>();
      final clientTransport = transport((request) async {
        if (tokenPosts.length == 1) throw TimeoutException('lost');
        retryStarted.complete();
        return retryGate.future;
      });
      final manager = await seededManager(clientTransport);
      final client = await boundClient(clientTransport, manager);
      final store = InMemoryUploadStateStore();
      final bytes = List<int>.generate(10, (i) => i + 1);
      final hash = 'ab' * 32;
      const itemKey = 'item';
      const uploadPath = '/api/v1/uploads/00000000-0000-4000-8000-000000000001';
      final saved = UploadState(
        blake3: hash,
        size: 10,
        idempotencyKey: 'key',
        uploadPath: uploadPath,
      );
      await store.save(itemKey, saved);
      final stube = StubeClient(baseUrl: _server, httpClient: client);
      final uploader = ResumableUploader(
        client: stube,
        store: store,
        chunkBytes: 4,
        newIdempotencyKey: () => 'key',
        timeouts: UploadTimeouts(
          request: const Duration(milliseconds: 20),
          chunkBase: const Duration(milliseconds: 20),
          noProgress: const Duration(milliseconds: 20),
          abortGrace: const Duration(milliseconds: 10),
        ),
      );

      final upload = uploader.upload(
        itemKey: itemKey,
        blake3: hash,
        size: bytes.length,
        source: _BytesSource(bytes),
        presence: PresenceChecked(present: const {}, absent: {hash}),
      );
      await retryStarted.future;
      final result = await upload;
      expect((result as UploadFailed).kind, UploadFailureKind.timedOut);
      expect(tokenPosts, hasLength(2));

      final followUp = client.get(uri);
      retryGate.complete(_tokenOk(access: 'access-2', refresh: 'refresh-2'));
      final response = await followUp;
      await Future<void>.delayed(Duration.zero);

      expect(response.statusCode, 200);
      expect(tokenPosts, hasLength(2));
      expect(fileRequests, hasLength(1));
      expect(fileRequests.single.url, uri);
      expect(
        fileRequests.single.headers['Authorization'],
        'Bearer ${_jwt('access-2')}',
      );
      expect(await store.load(itemKey), saved);
    },
  );
}

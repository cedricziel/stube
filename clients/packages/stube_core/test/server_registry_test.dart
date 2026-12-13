import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _home = 'https://home.example.org';
const _moved = 'https://moved.example.org';
const _openIdPath = '/.well-known/openid-configuration';

http.Response _json(Object? body, {String? cacheControl}) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json', 'cache-control': ?cacheControl},
);

Map<String, Object?> _discovery({
  String name = 'Home',
  String? publicUrl = _home,
  Map<String, Object?>? links = const {
    'openid-configuration': '$_home$_openIdPath',
  },
}) => {
  'name': name,
  'version': '0.1.0',
  'public_url': ?publicUrl,
  'modules': [
    {'id': 'files', 'version': '0.1.0', 'api': '/api/files/v1'},
  ],
  'links': ?links,
};

Map<String, Object?> _metadata({
  String origin = _home,
  String? issuer,
  String? authorizationEndpoint,
  String? tokenEndpoint,
  String? jwksUri,
}) => {
  'issuer': issuer ?? origin,
  'authorization_endpoint': authorizationEndpoint ?? '$origin/oauth/authorize',
  'token_endpoint': tokenEndpoint ?? '$origin/oauth/token',
  'jwks_uri': jwksUri ?? '$origin/.well-known/jwks.json',
};

/// A clock the tests move by hand.
class _TestClock {
  _TestClock(this._now);

  DateTime _now;

  DateTime now() => _now;

  void advance(Duration duration) => _now = _now.add(duration);
}

/// A server list that keeps what it is given and can be made to fail.
class _FlakyStorage implements ServerStorage {
  _FlakyStorage(this.failing);

  final bool Function() failing;
  List<Server> saved = [];

  @override
  Future<List<Server>> load() async => List.of(saved);

  @override
  Future<void> save(List<Server> servers) async {
    if (failing()) {
      throw StateError('SENTINEL disk full');
    }
    saved = List.of(servers);
  }
}

void main() {
  test('adds_https_server_from_bare_host', () async {
    final requests = <Uri>[];
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return switch (request.url.path) {
          '/.well-known/stube' => _json(_discovery()),
          _openIdPath => _json(_metadata(), cacheControl: 'max-age=300'),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
      storage: storage,
    );

    final result = await registry.add('home.example.org');

    expect(result, isA<ServerAdded>());
    final server = (result as ServerAdded).server;
    expect(server.origin, Uri.parse(_home));
    expect(server.info.name, 'Home');
    expect(server.info.version, '0.1.0');
    expect(server.info.hasModule('files'), isTrue);
    expect(server.metadata!.issuer, Uri.parse(_home));
    expect(server.metadata!.tokenEndpoint, Uri.parse('$_home/oauth/token'));
    expect(requests, [
      Uri.parse('$_home/.well-known/stube'),
      Uri.parse('$_home$_openIdPath'),
    ]);
    expect(registry.servers.map((server) => server.origin), [Uri.parse(_home)]);
    expect(
      (await storage.load()).single.origin,
      Uri.parse(_home),
      reason: 'the added server is persisted',
    );
  });

  test('release_build_rejects_plain_http', () async {
    final requests = <Uri>[];
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return _json(_discovery());
      }),
      storage: storage,
    );

    final result = await registry.add('http://192.168.1.10:8080');

    expect(result, isA<AddServerRejected>());
    final rejected = result as AddServerRejected;
    expect(rejected.problem, AddServerProblem.httpsRequired);
    expect(rejected.message, 'This server needs HTTPS');
    expect(requests, isEmpty, reason: 'no plain-http request is made');
    expect(registry.servers, isEmpty);
    expect(await storage.load(), isEmpty);
  });

  test('debug_build_accepts_emulator_loopback', () async {
    final registry = ServerRegistry.debug(
      httpClient: MockClient((request) async {
        final origin = request.url.origin;
        return switch (request.url.path) {
          '/.well-known/stube' => _json(
            _discovery(
              publicUrl: origin,
              links: {'openid-configuration': '$origin$_openIdPath'},
            ),
          ),
          _openIdPath => _json(
            _metadata(origin: origin),
            cacheControl: 'max-age=300',
          ),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
    );

    for (final origin in [
      'http://10.0.2.2:8080',
      'http://localhost:8080',
      'http://127.0.0.1:8080',
      'http://[::1]:8080',
    ]) {
      final result = await registry.add(origin);
      expect(result, isA<ServerAdded>(), reason: origin);
      expect((result as ServerAdded).server.origin, Uri.parse(origin));
    }

    final other = await registry.add('http://192.168.1.10:8080');
    expect(other, isA<AddServerRejected>());
    expect(
      (other as AddServerRejected).problem,
      AddServerProblem.httpsRequired,
      reason:
          'debug builds accept plain http only on loopback and the emulator',
    );
  });

  test('not_a_stube_server_stores_nothing', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => http.Response('not found', 404),
      ),
      storage: storage,
    );

    final result = await registry.add('https://example.com');

    expect(result, isA<AddServerRejected>());
    final rejected = result as AddServerRejected;
    expect(rejected.problem, AddServerProblem.notAStubeServer);
    expect(rejected.message, 'No Stube server found at this address');
    expect(registry.servers, isEmpty);
    expect(await storage.load(), isEmpty);
  });

  test('public_url_mismatch_requires_confirmation', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => _json(_discovery(publicUrl: _home)),
      ),
      storage: storage,
    );

    final result = await registry.add('https://192.168.1.10');

    expect(result, isA<ServerSwitchRequired>());
    final proposal = result as ServerSwitchRequired;
    expect(proposal.publicUrl, Uri.parse(_home));
    expect(proposal.name, 'Home');
    expect(
      registry.servers,
      isEmpty,
      reason: 'nothing is stored before the person confirms',
    );
    expect(await storage.load(), isEmpty);
  });

  test('metadata_cached_for_cache_control_lifetime', () async {
    final clock = _TestClock(DateTime.utc(2026, 1, 1, 12));
    var metadataRequests = 0;
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        switch (request.url.path) {
          case '/.well-known/stube':
            return _json(_discovery());
          case _openIdPath:
            metadataRequests++;
            return _json(_metadata(), cacheControl: 'max-age=300');
          default:
            throw StateError('unexpected request ${request.url}');
        }
      }),
      clock: clock.now,
    );

    await registry.add('home.example.org');
    expect(metadataRequests, 1);

    clock.advance(const Duration(seconds: 299));
    await registry.add('home.example.org');
    expect(
      metadataRequests,
      1,
      reason: 'the metadata is reused inside its Cache-Control lifetime',
    );

    clock.advance(const Duration(seconds: 2));
    await registry.add('home.example.org');
    expect(
      metadataRequests,
      2,
      reason: 'the metadata is fetched again once stale',
    );
  });

  test('missing_openid_link_is_error', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        if (request.url.path == '/.well-known/stube') {
          return _json(_discovery(links: null));
        }
        throw StateError('unexpected request ${request.url}');
      }),
      storage: storage,
    );

    final result = await registry.add('home.example.org');

    expect(result, isA<AddServerRejected>());
    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.signInConfigurationInvalid,
    );
    expect(await storage.load(), isEmpty);
  });

  test('confirmed_switch_refetches_metadata_and_sends_no_token_request_to_entered_origin', () async {
    const evil = 'https://evil.example';
    final requests = <Uri>[];
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return switch ((request.url.host, request.url.path)) {
          ('evil.example', '/.well-known/stube') => _json(
            _discovery(
              name: 'Hostile',
              publicUrl: _home,
              links: {'openid-configuration': '$evil$_openIdPath'},
            ),
          ),
          ('evil.example', _openIdPath) => _json(
            _metadata(
              issuer: _home,
              tokenEndpoint: '$evil/oauth/token',
              authorizationEndpoint: '$evil/oauth/authorize',
              jwksUri: '$evil/.well-known/jwks.json',
            ),
          ),
          ('home.example.org', '/.well-known/stube') => _json(_discovery()),
          ('home.example.org', _openIdPath) => _json(
            _metadata(),
            cacheControl: 'max-age=300',
          ),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
      storage: storage,
    );

    final proposed = await registry.add(evil);
    expect(proposed, isA<ServerSwitchRequired>());
    final beforeConfirm = requests.length;

    final result = await registry.confirmSwitch(
      proposed as ServerSwitchRequired,
    );

    expect(result, isA<ServerAdded>());
    final server = (result as ServerAdded).server;
    expect(server.origin, Uri.parse(_home));
    expect(server.metadata!.tokenEndpoint, Uri.parse('$_home/oauth/token'));
    expect(
      requests.skip(beforeConfirm).where((url) => url.host == 'evil.example'),
      isEmpty,
      reason: 'every document is fetched again from public_url',
    );
    expect(
      requests.where((url) => url.path.contains('token')),
      isEmpty,
      reason: 'no token request is made before sign-in',
    );
    expect((await storage.load()).single.origin, Uri.parse(_home));
  });

  test('cross_origin_token_endpoint_is_refused', () async {
    final requests = <Uri>[];
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return switch (request.url.path) {
          '/.well-known/stube' => _json(_discovery()),
          _openIdPath => _json(
            _metadata(tokenEndpoint: 'https://other.example/token'),
            cacheControl: 'max-age=300',
          ),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
    );

    final result = await registry.add('home.example.org');

    expect(result, isA<AddServerRejected>());
    final rejected = result as AddServerRejected;
    expect(rejected.problem, AddServerProblem.signInConfigurationInvalid);
    expect(rejected.message, "This server's sign-in configuration is invalid");
    expect(registry.servers, isEmpty);
    expect(
      requests.where((url) => url.host == 'other.example'),
      isEmpty,
      reason: 'a hostile endpoint is never contacted',
    );
  });

  test('issuer_differing_from_public_url_is_refused', () async {
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        return switch (request.url.path) {
          '/.well-known/stube' => _json(_discovery()),
          _openIdPath => _json(
            _metadata(issuer: 'https://other.example'),
            cacheControl: 'max-age=300',
          ),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
    );

    final result = await registry.add('home.example.org');

    expect(result, isA<AddServerRejected>());
    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.signInConfigurationInvalid,
    );
    expect(registry.servers, isEmpty);
  });

  test('rejects_a_public_url_that_is_not_an_http_url', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => _json(_discovery(publicUrl: 'javascript:alert(1)')),
      ),
      storage: storage,
    );

    final result = await registry.add('home.example.org');

    expect(result, isA<AddServerRejected>());
    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.signInConfigurationInvalid,
    );
    expect(await storage.load(), isEmpty);
  });

  test('public_url_userinfo_is_refused', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => _json(
          _discovery(publicUrl: 'https://home.example.org@evil.example'),
        ),
      ),
      storage: storage,
    );

    final result = await registry.add('home.example.org');

    expect(
      result,
      isA<AddServerRejected>(),
      reason: 'the prompt would show one host and contact another',
    );
    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.signInConfigurationInvalid,
    );
    expect(await storage.load(), isEmpty);
  });

  test('public_url_with_a_path_prompts_for_its_origin', () async {
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => _json(_discovery(publicUrl: '$_home/sub')),
      ),
    );

    final result = await registry.add('https://192.168.1.10');

    expect(result, isA<ServerSwitchRequired>());
    expect(
      (result as ServerSwitchRequired).publicUrl,
      Uri.parse(_home),
      reason: 'the prompt names the origin the app will talk to',
    );
  });

  test('confirm_switch_to_plain_http_is_refused', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => _json(_discovery(publicUrl: 'http://10.0.2.2:8080')),
      ),
      storage: storage,
    );

    final proposed = await registry.add('https://192.168.1.10');
    expect(proposed, isA<ServerSwitchRequired>());

    final result = await registry.confirmSwitch(
      proposed as ServerSwitchRequired,
    );

    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.httpsRequired,
      reason: 'a hostile discovery cannot opt a release build out of https',
    );
    expect(await storage.load(), isEmpty);
  });

  test('timed_out_server_is_unreachable', () async {
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => throw TimeoutException('the server never answered'),
      ),
    );

    final result = await registry.add('home.example.org');

    expect((result as AddServerRejected).problem, AddServerProblem.unreachable);
  });

  test('oversized_document_is_refused', () async {
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => http.Response('x' * 300000, 200),
      ),
      storage: storage,
    );

    final result = await registry.add('home.example.org');

    expect(
      (result as AddServerRejected).problem,
      AddServerProblem.notAStubeServer,
    );
    expect(await storage.load(), isEmpty);
  });

  test(
    'stored_metadata_that_no_longer_belongs_to_its_server_is_dropped',
    () async {
      final info = ServerInfo.fromJson(_discovery());
      final storage = InMemoryServerStorage([
        Server(
          origin: Uri.parse(_home),
          info: info,
          metadata: OpenIdMetadata(
            issuer: Uri.parse('https://other.example'),
            authorizationEndpoint: Uri.parse(
              'https://other.example/oauth/authorize',
            ),
            tokenEndpoint: Uri.parse('https://other.example/oauth/token'),
            jwksUri: Uri.parse('https://other.example/.well-known/jwks.json'),
          ),
          metadataExpiresAt: DateTime.utc(2027),
        ),
      ]);
      final registry = ServerRegistry.release(
        httpClient: MockClient(
          (request) async => throw StateError('unexpected request'),
        ),
        storage: storage,
      );

      await registry.load();

      final restored = registry.servers.single;
      expect(restored.origin, Uri.parse(_home));
      expect(restored.info.name, 'Home');
      expect(
        restored.metadata,
        isNull,
        reason: 'the discovery document survives; the metadata is refetched',
      );
    },
  );

  test('try_from_json_returns_null_for_a_corrupt_entry', () {
    expect(Server.tryFromJson(null), isNull);
    expect(Server.tryFromJson('not a server'), isNull);
    expect(Server.tryFromJson({'info': 'not a document'}), isNull);
  });

  test('persists_servers_for_the_next_launch', () async {
    final storage = InMemoryServerStorage();
    http.Client client() => MockClient((request) async {
      return switch (request.url.path) {
        '/.well-known/stube' => _json(_discovery()),
        _openIdPath => _json(_metadata(), cacheControl: 'max-age=300'),
        _ => throw StateError('unexpected request ${request.url}'),
      };
    });
    await ServerRegistry.release(
      httpClient: client(),
      storage: storage,
    ).add('home.example.org');

    final next = ServerRegistry.release(
      httpClient: MockClient(
        (request) async => throw StateError('unexpected request'),
      ),
      storage: storage,
    );
    await next.load();

    final restored = next.servers.single;
    expect(restored.origin, Uri.parse(_home));
    expect(restored.info.name, 'Home');
    expect(restored.info.modules.keys, ['files']);
    expect(
      restored.metadata!.jwksUri,
      Uri.parse('$_home/.well-known/jwks.json'),
    );
  });

  group('which origins the app may talk to', () {
    ServerRegistry registry({required bool debug}) => debug
        ? ServerRegistry.debug(httpClient: MockClient((_) async => _json({})))
        : ServerRegistry.release(
            httpClient: MockClient((_) async => _json({})),
          );

    test(
      'a_debug_registry_allows_plain_http_on_loopback_and_the_emulator_only',
      () {
        final debug = registry(debug: true);
        for (final allowed in [
          'http://localhost:8080',
          'http://127.0.0.1:8080',
          'http://[::1]:8080',
          'http://10.0.2.2:8080',
        ]) {
          expect(
            debug.allowsOrigin(Uri.parse(allowed)),
            isTrue,
            reason: allowed,
          );
        }
        for (final refused in [
          'http://moved.example.org',
          'http://127.0.0.2',
          'http://0.0.0.0',
          'http://10.0.2.3',
          'http://192.168.1.2',
          'http://192.168.1.20',
          'http://localhost.example.org',
          'http://xlocalhost',
        ]) {
          expect(
            debug.allowsOrigin(Uri.parse(refused)),
            isFalse,
            reason: refused,
          );
        }
        expect(debug.allowsOrigin(Uri.parse(_home)), isTrue, reason: 'https');
      },
    );

    test('a_release_registry_allows_https_only', () {
      final release = registry(debug: false);
      expect(release.allowsOrigin(Uri.parse(_home)), isTrue);
      for (final refused in [
        'http://localhost:8080',
        'http://127.0.0.1',
        'http://10.0.2.2',
      ]) {
        expect(
          release.allowsOrigin(Uri.parse(refused)),
          isFalse,
          reason: refused,
        );
      }
    });
  });

  group('a server list that cannot be written', () {
    test('the_server_is_refused_and_leaves_no_trace_in_memory', () async {
      var failing = true;
      final storage = _FlakyStorage(() => failing);
      final registry = ServerRegistry.release(
        httpClient: MockClient((request) async {
          return switch (request.url.path) {
            '/.well-known/stube' => _json(_discovery()),
            _openIdPath => _json(_metadata()),
            _ => throw StateError('unexpected request ${request.url}'),
          };
        }),
        storage: storage,
      );

      final first = await registry.add(_home);

      expect(first, isA<AddServerRejected>());
      expect(
        (first as AddServerRejected).problem,
        AddServerProblem.storageFailed,
      );
      expect(registry.servers, isEmpty, reason: 'memory matches disk');

      failing = false;
      final second = await registry.add(_home);
      expect(second, isA<ServerAdded>());
      expect(registry.servers, hasLength(1));
      expect(storage.saved, hasLength(1));
    });

    Server old(String origin) => Server(
      origin: Uri.parse(origin),
      info: ServerInfo(name: 'Old name', version: '0.0.1', modules: const {}),
    );

    http.Client answers({bool moves = true}) => MockClient((request) async {
      final origin = request.url.origin;
      if (request.url.path == '/.well-known/stube') {
        return _json(
          _discovery(
            publicUrl: moves && origin == _home ? _moved : origin,
            links: {'openid-configuration': '$origin$_openIdPath'},
          ),
        );
      }
      return _json(_metadata(origin: origin));
    });

    test('a_failed_save_names_only_the_canonical_origin', () async {
      final registry = ServerRegistry.release(
        httpClient: MockClient((request) async {
          final origin = request.url.origin;
          return request.url.path == '/.well-known/stube'
              ? _json(
                  _discovery(
                    publicUrl: origin,
                    links: {'openid-configuration': '$origin$_openIdPath'},
                  ),
                )
              : _json(_metadata(origin: origin));
        }),
        storage: _FlakyStorage(() => true),
      );

      final result = await registry.add(
        'HTTPS://Home.Example.org/invite/abc?token=SECRET#frag',
      );

      expect(result, isA<AddServerRejected>());
      final rejected = result as AddServerRejected;
      expect(rejected.origin, Uri.parse(_home));
      for (final said in [rejected.origin.toString(), rejected.message]) {
        expect(said, isNot(contains('invite')));
        expect(said, isNot(contains('SECRET')));
      }
    });

    test(
      'a_failed_save_puts_back_the_older_entry_for_the_same_origin',
      () async {
        final storage = _FlakyStorage(() => true)..saved = [old(_home)];
        final registry = ServerRegistry.release(
          httpClient: answers(moves: false),
          storage: storage,
        );
        await registry.load();
        final before = registry.servers.single;

        final result = await registry.add(_home);

        expect(
          (result as AddServerRejected).problem,
          AddServerProblem.storageFailed,
        );
        expect(
          registry.servers,
          hasLength(1),
          reason: 'not removed, not added',
        );
        expect(registry.servers.single.info.name, 'Old name');
        expect(registry.servers.single.metadata, isNull);
        expect(identical(registry.servers.single, before), isTrue);
      },
    );

    test(
      'a_failed_switch_keeps_the_old_origin_and_does_not_add_the_new',
      () async {
        final storage = _FlakyStorage(() => true)..saved = [old(_home)];
        final registry = ServerRegistry.release(
          httpClient: answers(),
          storage: storage,
        );
        await registry.load();
        final proposal = await registry.add(_home) as ServerSwitchRequired;
        expect(proposal.publicUrl, Uri.parse(_moved));

        final result = await registry.confirmSwitch(proposal);

        final rejected = result as AddServerRejected;
        expect(rejected.problem, AddServerProblem.storageFailed);
        expect(
          rejected.origin,
          Uri.parse(_moved),
          reason: 'the new destination',
        );
        expect(registry.servers.map((s) => s.origin), [Uri.parse(_home)]);
        expect(registry.servers.single.info.name, 'Old name');
      },
    );
  });
}

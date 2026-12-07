import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _home = 'https://home.example.org';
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
    final requests = <Uri>[];
    final registry = ServerRegistry.debug(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return switch (request.url.path) {
          '/.well-known/stube' => _json(
            _discovery(
              publicUrl: 'http://10.0.2.2:8080',
              links: {
                'openid-configuration': 'http://10.0.2.2:8080$_openIdPath',
              },
            ),
          ),
          _openIdPath => _json(
            _metadata(origin: 'http://10.0.2.2:8080'),
            cacheControl: 'max-age=300',
          ),
          _ => throw StateError('unexpected request ${request.url}'),
        };
      }),
    );

    final result = await registry.add('http://10.0.2.2:8080');

    expect(result, isA<ServerAdded>());
    expect(
      (result as ServerAdded).server.origin,
      Uri.parse('http://10.0.2.2:8080'),
    );
    expect(requests.first.host, '10.0.2.2');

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
}

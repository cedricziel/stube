import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _home = 'https://home.example.org';

http.Response _json(Object? body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

Map<String, Object?> _discovery({
  String name = 'Home',
  String? publicUrl = _home,
}) => {
  'name': name,
  'version': '0.1.0',
  'public_url': ?publicUrl,
  'modules': [
    {'id': 'files', 'version': '0.1.0', 'api': '/api/files/v1'},
  ],
};

void main() {
  test('adds_https_server_from_bare_host', () async {
    final requests = <Uri>[];
    final storage = InMemoryServerStorage();
    final registry = ServerRegistry.release(
      httpClient: MockClient((request) async {
        requests.add(request.url);
        return _json(_discovery());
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
    expect(requests, [Uri.parse('$_home/.well-known/stube')]);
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
        return _json(_discovery(publicUrl: 'http://10.0.2.2:8080'));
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

  test('persists_servers_for_the_next_launch', () async {
    final storage = InMemoryServerStorage();
    await ServerRegistry.release(
      httpClient: MockClient((request) async => _json(_discovery())),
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
  });
}

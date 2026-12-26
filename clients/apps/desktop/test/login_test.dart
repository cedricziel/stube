import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';

class _Secrets implements SecretStore {
  @override
  Future<String?> read(String key) async => 'synthetic';
  @override
  Future<void> write(String key, String value) async {}
  @override
  Future<void> delete(String key) async {}
}

void main() {
  test('offline_refresh_is_retryable', () async {
    final dir = Directory.systemTemp.createTempSync();
    addTearDown(() => dir.deleteSync(recursive: true));
    final transport = MockClient((request) async {
      expect(request.url.path, '/token');
      throw http.ClientException('offline');
    });
    final manager = TokenManager(
      secrets: _Secrets(),
      accountKey: 'test',
      tokenEndpoint: Uri.https('example.org', '/token'),
      clientId: 'desktop',
      lockDirectory: dir,
      httpClient: transport,
    );
    final client = BoundClient.forManager(transport, manager, 'home');
    await expectLater(
      client.get(Uri.https('example.org')),
      throwsA(isA<http.ClientException>()),
    );
  });

  test('loopback_redirect_survives_callback', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final browser = LoopbackBrowser(server, 'id');
    final uri = browser.redirectUri;
    final callback = browser.callback();
    expect((await http.get(uri)).body, 'Return to Stube Files.');
    expect(await callback, uri);
    expect(browser.redirectUri, uri);
  });
  test('only_direct_home_folders_are_offered', () async {
    final client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        final spaces = request.url.path.endsWith('/spaces');
        return http.Response(
          jsonEncode(
            spaces
                ? {
                    'items': [
                      {'kind': 'home', 'root': root},
                    ],
                  }
                : {
                    'items': [
                      {
                        'id': folder,
                        'parent': root,
                        'kind': 'folder',
                        'name': 'Trip',
                        'origin': 'managed',
                      },
                      {
                        'id': folder.replaceFirst('folder', 'file'),
                        'parent': root,
                        'kind': 'file',
                        'name': 'Map',
                      },
                    ],
                    'next_cursor': null,
                  },
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    expect((await choices(client)).single.id, folder);
  });
  test('wrong_household_stops_before_request', () async {
    final client = BoundClient(
      MockClient((_) async => fail('sent request')),
      () async => ('token', 'other'),
      'home',
    );
    await expectLater(
      client.get(Uri.https('example.org')),
      throwsA(isA<SignedOut>()),
    );
  });
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

/// A store that remembers every write, for the "what is persisted" tests.
class _RecordingStore implements SecretStore {
  final values = <String, String>{};
  final writes = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async {
    values[key] = value;
    writes[key] = value;
  }

  @override
  Future<void> delete(String key) async {
    values.remove(key);
  }
}

/// A store in one file, so two isolates can share it.
class _FileStore implements SecretStore {
  _FileStore(this.path);

  final String path;

  @override
  Future<String?> read(String key) async {
    final file = File(path);
    if (!await file.exists()) {
      return null;
    }
    final json = jsonDecode(await file.readAsString()) as Map<String, dynamic>;
    return json[key] as String?;
  }

  @override
  Future<void> write(String key, String value) async {
    final file = File(path);
    final json = await file.exists()
        ? jsonDecode(await file.readAsString()) as Map<String, dynamic>
        : <String, dynamic>{};
    json[key] = value;
    final handle = await file.open(mode: FileMode.write);
    try {
      await handle.writeString(jsonEncode(json));
      await handle.flush();
    } finally {
      await handle.close();
    }
  }

  @override
  Future<void> delete(String key) async {
    final file = File(path);
    if (!await file.exists()) {
      return;
    }
    final json = jsonDecode(await file.readAsString()) as Map<String, dynamic>
      ..remove(key);
    await file.writeAsString(jsonEncode(json));
  }
}

/// A token endpoint that rotates and records what it was sent.
class _TokenServer {
  _TokenServer._(this._server);

  final HttpServer _server;
  final requests = <String>[];

  static Future<_TokenServer> start({
    int Function(int request)? status,
    String Function(String refreshToken)? body,
    bool dropResponse = false,
  }) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final tokenServer = _TokenServer._(server);
    var issued = 0;
    unawaited(() async {
      await for (final request in server) {
        final form = Uri.splitQueryString(
          await utf8.decoder.bind(request).join(),
        );
        final presented = form['refresh_token'] ?? '';
        tokenServer.requests.add(presented);
        if (dropResponse) {
          final socket = await request.response.detachSocket();
          socket.destroy();
          continue;
        }
        issued++;
        final code = status?.call(issued) ?? 200;
        request.response.statusCode = code;
        request.response.headers.contentType = ContentType.json;
        request.response.write(
          code == 200
              ? body?.call(presented) ??
                    jsonEncode({
                      'access_token': 'access-$issued',
                      'refresh_token': 'refresh-$issued',
                      'expires_in': 3600,
                      'token_type': 'Bearer',
                    })
              : jsonEncode({'error': 'invalid_grant'}),
        );
        await request.response.close();
      }
    }());
    return tokenServer;
  }

  Uri get tokenEndpoint => Uri.parse('http://127.0.0.1:${_server.port}/token');

  Future<void> close() => _server.close(force: true);
}

/// Refreshes from one isolate; only sendable values cross the boundary.
Future<String?> _refreshInIsolate(List<String> args) => Isolate.run(() async {
  final manager = TokenManager(
    secrets: _FileStore(args[0]),
    accountKey: 'account-1',
    tokenEndpoint: Uri.parse(args[1]),
    clientId: 'stube-app',
    lockDirectory: Directory(args[2]),
  );
  return manager.refresh();
});

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-token-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  test('refresh_token_is_never_written_to_shared_preferences', () async {
    final store = _RecordingStore()..values['stube.refresh.account-1'] = 'r1';
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(await manager.refresh(), 'access-1');

    expect(store.writes, {'stube.refresh.account-1': 'refresh-1'});
    // The token lives in the platform keystore, never in a preferences store.
    for (final pubspec in [
      'pubspec.yaml',
      '../../apps/photos/pubspec.yaml',
      '../../apps/general/pubspec.yaml',
    ]) {
      expect(
        File(pubspec).readAsStringSync(),
        isNot(contains('shared_preferences')),
        reason: '$pubspec must not use shared preferences for secrets',
      );
    }
  });

  test('access_token_is_not_persisted', () async {
    final store = _RecordingStore()..values['stube.refresh.account-1'] = 'r1';
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(await manager.refresh(), 'access-1');

    expect(store.writes.values, isNot(contains('access-1')));
    // A fresh manager (the next launch, another isolate) has no access token.
    final next = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );
    expect(next.accessToken, isNull);
    expect(await next.accessTokenFor(), 'access-2');
  });

  test('concurrent_isolates_send_one_refresh_request', () async {
    final store = File('${temp.path}/secrets.json');
    await _FileStore(store.path).write('stube.refresh.account-1', 'refresh-0');
    final server = await _TokenServer.start();
    addTearDown(server.close);

    final results = await Future.wait([
      for (var i = 0; i < 2; i++)
        _refreshInIsolate([
          store.path,
          server.tokenEndpoint.toString(),
          temp.path,
        ]),
    ]);

    expect(results, everyElement(isNotNull));
    expect(
      server.requests.where((token) => token == 'refresh-0'),
      hasLength(1),
      reason: 'the stale token is spent exactly once',
    );
    expect(
      server.requests,
      hasLength(2),
      reason: 'the second isolate refreshes with the token the first stored',
    );
    expect(
      server.requests[1],
      'refresh-1',
      reason: 'never the already rotated token',
    );
    expect(
      await _FileStore(store.path).read('stube.refresh.account-1'),
      'refresh-2',
    );
  });

  test('lost_refresh_response_keeps_stored_token', () async {
    final store = _RecordingStore()..values['stube.refresh.account-1'] = 'r1';
    final server = await _TokenServer.start(dropResponse: true);
    addTearDown(server.close);
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(await manager.refresh(), isNull);

    expect(store.values['stube.refresh.account-1'], 'r1');
    expect(store.writes, isEmpty);
    expect(manager.accessToken, isNull);
  });

  test('invalid_grant_marks_account_signed_out', () async {
    final store = _RecordingStore()..values['stube.refresh.account-1'] = 'r1';
    final server = await _TokenServer.start(status: (issued) => 400);
    addTearDown(server.close);
    var signedOut = 0;
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
      onSignedOut: () => signedOut++,
    );

    expect(await manager.refresh(), isNull);

    expect(store.values, isEmpty, reason: 'the dead token is deleted');
    expect(signedOut, 1);
  });
}

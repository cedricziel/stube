import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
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

/// A token endpoint that rotates, records what it was sent, and refuses a
/// token it already spent, as identity does for one it cannot retry.
class _TokenServer {
  _TokenServer._(this._server, this.current);

  final HttpServer _server;

  /// The only refresh token that still works.
  String current;
  final requests = <String>[];
  int rejections = 0;

  static Future<_TokenServer> start({
    String initial = 'refresh-0',
    int Function(int request)? status,
    Map<String, Object?> Function(String refreshToken)? body,
    bool dropResponse = false,
  }) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final tokenServer = _TokenServer._(server, initial);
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
        if (code == 200 && presented != tokenServer.current) {
          // Reuse of a spent token: identity revokes the family.
          tokenServer.rejections++;
          request.response.statusCode = 400;
          request.response.headers.contentType = ContentType.json;
          request.response.write(jsonEncode({'error': 'invalid_grant'}));
          await request.response.close();
          continue;
        }
        request.response.statusCode = code;
        request.response.headers.contentType = ContentType.json;
        if (code != 200) {
          request.response.write(jsonEncode({'error': 'invalid_grant'}));
          await request.response.close();
          continue;
        }
        tokenServer.current = 'refresh-$issued';
        request.response.write(
          jsonEncode(
            body?.call(presented) ??
                {
                  'access_token': 'access-$issued',
                  'refresh_token': 'refresh-$issued',
                  'expires_in': 3600,
                  'token_type': 'Bearer',
                },
          ),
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

  test('scope_follows_only_the_current_session', () async {
    final secrets = _RecordingStore()..values['stube.refresh.a'] = 'first';
    String? scope;
    var n = 0;
    TokenManager manager(String key) => TokenManager(
      secrets: secrets,
      accountKey: key,
      tokenEndpoint: Uri.https('example.org', '/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient(
        (_) async => http.Response(
          jsonEncode({
            'access_token': 'access-${++n}',
            'refresh_token': 'refresh-$n',
            'expires_in': 3600,
            'scope': ?scope,
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      ),
    );
    final a = manager('a');
    await a.refresh();
    expect(a.hasScope('core:write'), isFalse);
    scope = 'core:write files:write';
    await a.refresh();
    expect(a.hasScope('core:write'), isTrue);
    expect(manager('b').hasScope('core:write'), isFalse);
    scope = null;
    await a.refresh();
    expect(a.hasScope('core:write'), isTrue);
    final cold = manager('a');
    await cold.refresh();
    expect(cold.hasScope('core:write'), isFalse);
    await a.refresh();
    expect(
      a.hasScope('core:write'),
      isFalse,
      reason: 'another session rotated the stored token',
    );
    scope = 'core:write files:write';
    await a.refresh();
    scope = null;
    expect(await a.switchHousehold('other'), HouseholdSwitch.switched);
    expect(a.hasScope('core:write'), isFalse);
    scope = 'files:write';
    await a.switchHousehold('third');
    expect(a.hasScope('files:write'), isTrue);
    expect(a.hasScope('core:write'), isFalse);
    await a.signOut();
    expect(a.hasScope('files:write'), isFalse);
  });

  test('refresh_token_is_never_written_to_shared_preferences', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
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
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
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
      server.rejections,
      0,
      reason: 'a reuse would revoke the family and sign the person out',
    );
    expect(
      await _FileStore(store.path).read('stube.refresh.account-1'),
      'refresh-2',
    );
  });

  test('a_busy_lock_refreshes_nothing_and_returns', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    final server = await _TokenServer.start();
    addTearDown(server.close);
    // Another isolate holds the account lock.
    final lock = File(
      '${temp.path}/${base64Url.encode(utf8.encode('account-1')).replaceAll('=', '')}.lock',
    )..writeAsStringSync('another-owner');
    addTearDown(() {
      if (lock.existsSync()) {
        lock.deleteSync();
      }
    });
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
      lockTimeout: const Duration(milliseconds: 150),
    );

    expect(await manager.refresh(), isNull);

    expect(server.requests, isEmpty, reason: 'a held lock is not stolen');
    expect(store.values['stube.refresh.account-1'], 'refresh-0');
    expect(lock.existsSync(), isTrue, reason: 'the holder still owns it');
  });

  Future<TokenManager> lockedManager(_TokenServer server) async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    return TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
      lockTimeout: const Duration(milliseconds: 100),
    );
  }

  String lockPath() =>
      '${temp.path}/${base64Url.encode(utf8.encode('account-1')).replaceAll('=', '')}.lock';

  test('a_lock_left_by_a_killed_process_is_recovered_at_start', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final manager = await lockedManager(server);
    // A process that died mid-refresh left its lock behind.
    final holder = await Process.start(Platform.resolvedExecutable, [
      'test/support/lock_holder.dart',
      lockPath(),
    ]);
    await holder.stdout
        .transform(utf8.decoder)
        .firstWhere((text) => text.contains('held'));
    expect(await manager.refresh(), isNull);
    holder.kill(ProcessSignal.sigkill);
    await holder.exitCode;

    expect(await manager.recoverLock(), LockRecovery.recovered);

    expect(await manager.refresh(), 'access-1');
  });

  test('a_lock_that_may_be_live_is_not_cleared_at_start', () async {
    final server = await _TokenServer.start();
    addTearDown(server.close);
    final manager = await lockedManager(server);
    File(lockPath()).writeAsStringSync('dead-owner');

    expect(await manager.recoverLock(), LockRecovery.unprovable);

    expect(await manager.refresh(), isNull);
    expect(File(lockPath()).readAsStringSync(), 'dead-owner');
  });

  test('a_rotation_without_expires_in_is_still_stored', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    final server = await _TokenServer.start(
      body: (refreshToken) => {
        'access_token': 'access-1',
        'refresh_token': 'refresh-1',
        'token_type': 'Bearer',
      },
    );
    addTearDown(server.close);
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(await manager.refresh(), 'access-1');

    expect(
      store.values['stube.refresh.account-1'],
      'refresh-1',
      reason: 'the old token is spent, so losing the rotation ends the session',
    );
    // Without a lifetime the token is not trusted past this call.
    await manager.accessTokenFor();
    expect(server.requests, hasLength(2));
    expect(server.requests[1], 'refresh-1');
  });

  test('lost_refresh_response_keeps_stored_token', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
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

    expect(store.values['stube.refresh.account-1'], 'refresh-0');
    expect(store.writes, isEmpty);
    expect(manager.accessToken, isNull);
    expect(manager.serverUnreachable, isTrue);
  });

  test('a_refresh_that_timed_out_is_cancelled_and_asked_again', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    final cancelled = Completer<void>();
    final presented = <String?>[];
    server.listen((request) async {
      final body = await utf8.decoder.bind(request).join();
      presented.add(Uri.splitQueryString(body)['refresh_token']);
      if (presented.length == 1) {
        // Never answered: only the client can end the connection.
        final socket = await request.response.detachSocket(writeHeaders: false);
        await socket.drain<void>();
        socket.destroy();
        cancelled.complete();
        return;
      }
      request.response.write(
        jsonEncode({
          'access_token': 'access-1',
          'refresh_token': 'refresh-1',
          'expires_in': 3600,
        }),
      );
      await request.response.close();
    });
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: Uri.http('127.0.0.1:${server.port}', '/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      requestTimeout: const Duration(milliseconds: 300),
    );

    expect(await manager.refresh(), isNull);
    expect(manager.lastRefreshFailure, RefreshFailure.timedOut);
    await cancelled.future.timeout(const Duration(seconds: 5));
    expect(await manager.refresh(), 'access-1');
    expect(presented, ['refresh-0', 'refresh-0']);
    expect(store.values['stube.refresh.account-1'], 'refresh-1');
  });

  test('an_error_answer_to_a_refresh_is_not_an_unreachable_server', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    final server = await _TokenServer.start(status: (issued) => 503);
    addTearDown(server.close);
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: server.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: temp,
    );

    expect(await manager.refresh(), isNull);
    expect(manager.serverUnreachable, isFalse);
  });

  group('lastRefreshFailure', () {
    TokenManager managerWith(
      _RecordingStore store,
      Future<http.Response> Function(http.Request) answer,
    ) => TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: Uri.parse('https://home.example.org/oauth/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient(answer),
    );

    _RecordingStore withToken() =>
        _RecordingStore()..values['stube.refresh.account-1'] = 'refresh-0';

    test('no_answer_at_all_is_unreachable', () async {
      final manager = managerWith(
        withToken(),
        (_) async => throw http.ClientException('offline'),
      );
      expect(await manager.refresh(), isNull);
      expect(manager.lastRefreshFailure, RefreshFailure.unreachable);
    });

    test('a_request_that_timed_out_is_told_apart_from_no_answer', () async {
      final manager = managerWith(
        withToken(),
        (_) async => throw TimeoutException('slow'),
      );
      expect(await manager.refresh(), isNull);
      expect(manager.lastRefreshFailure, RefreshFailure.timedOut);
    });

    test('an_error_answer_is_refused_and_a_dead_token_is_revoked', () async {
      final refused = managerWith(
        withToken(),
        (_) async => http.Response('', 503),
      );
      expect(await refused.refresh(), isNull);
      expect(refused.lastRefreshFailure, RefreshFailure.refused);

      final revoked = managerWith(
        withToken(),
        (_) async => http.Response(
          jsonEncode({'error': 'invalid_grant'}),
          400,
          headers: {'content-type': 'application/json'},
        ),
      );
      expect(await revoked.refresh(), isNull);
      expect(revoked.lastRefreshFailure, RefreshFailure.revoked);
    });

    test('no_stored_refresh_token_is_signed_out', () async {
      final manager = managerWith(_RecordingStore(), (_) async {
        fail('nothing to ask the server with');
      });
      expect(await manager.refresh(), isNull);
      expect(manager.lastRefreshFailure, RefreshFailure.noToken);
    });

    test('a_refresh_that_worked_clears_it', () async {
      var offline = true;
      final manager = managerWith(withToken(), (_) async {
        if (offline) throw http.ClientException('offline');
        return http.Response(
          jsonEncode({
            'access_token': 'a',
            'refresh_token': 'refresh-1',
            'expires_in': 3600,
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      });
      await manager.refresh();
      offline = false;
      expect(await manager.refresh(), 'a');
      expect(manager.lastRefreshFailure, isNull);
    });
  });

  test('a_refresh_that_waited_reports_its_own_answer', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    var calls = 0;
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: Uri.parse('https://home.example.org/oauth/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async {
        if (calls++ == 0) throw http.ClientException('unreachable');
        return http.Response('', 503);
      }),
    );

    await Future.wait([manager.refresh(), manager.refresh()]);
    expect(calls, 2);
    expect(manager.serverUnreachable, isFalse);
  });

  test('a_starting_refresh_keeps_what_the_last_one_reported', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
    var calls = 0;
    final answer = Completer<http.Response>();
    final asked = Completer<void>();
    final manager = TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: Uri.parse('https://home.example.org/oauth/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async {
        if (calls++ == 0) throw http.ClientException('unreachable');
        asked.complete();
        return answer.future;
      }),
    );

    await manager.refresh();
    final next = manager.refresh();
    expect(manager.serverUnreachable, isTrue);
    await asked.future;
    expect(manager.serverUnreachable, isTrue);
    answer.complete(http.Response('', 503));
    await next;
    expect(manager.serverUnreachable, isFalse);
  });

  test('invalid_grant_marks_account_signed_out', () async {
    final store = _RecordingStore()
      ..values['stube.refresh.account-1'] = 'refresh-0';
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

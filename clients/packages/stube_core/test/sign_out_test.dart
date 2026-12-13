import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _key = 'stube.refresh.account-1';

class _RecordingStore implements SecretStore {
  _RecordingStore([Map<String, String>? initial]) {
    values.addAll(initial ?? const {});
  }

  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

class _RecordingHooks implements SignOutHooks {
  _RecordingHooks({this.failing = const {}});

  final Set<String> failing;
  final calls = <String>[];

  @override
  Future<void> clearWebviewCookies() async {
    calls.add('webview');
    if (failing.contains('webview')) {
      throw Exception('the webview is gone');
    }
  }

  @override
  Future<void> cancelScheduledWork() async {
    calls.add('backup');
    if (failing.contains('backup')) {
      throw Exception('the scheduler is gone');
    }
  }
}

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-sign-out-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  TokenManager manager(SecretStore store, Uri tokenEndpoint) => TokenManager(
    secrets: store,
    accountKey: 'account-1',
    tokenEndpoint: tokenEndpoint,
    clientId: 'stube-app',
    lockDirectory: temp,
  );

  test('sign_out_offline_deletes_secret', () async {
    // A server that is not listening: revocation cannot succeed.
    final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = socket.port;
    await socket.close();
    final store = _RecordingStore({_key: 'refresh-0'});
    final tokens = manager(store, Uri.parse('http://127.0.0.1:$port/token'));

    final result = await SignOut(
      tokens: tokens,
      revocationEndpoint: Uri.parse('http://127.0.0.1:$port/oauth/revoke'),
      hooks: _RecordingHooks(),
    ).signOut();

    expect(result.revoked, isFalse);
    expect(
      store.values,
      isEmpty,
      reason: 'signing out works offline: the secret is deleted anyway',
    );
    expect(
      tokens.accessToken,
      isNull,
      reason: 'a later call in this isolate must not use the old token',
    );
  });

  test('sign_out_invokes_backup_cancel_and_webview_clear_hooks', () async {
    final requests = <Map<String, String>>[];
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    unawaited(() async {
      await for (final request in server) {
        requests.add(
          Uri.splitQueryString(await utf8.decoder.bind(request).join()),
        );
        request.response.statusCode = 200;
        await request.response.close();
      }
    }());
    final store = _RecordingStore({_key: 'refresh-0'});
    final hooks = _RecordingHooks();

    final result = await SignOut(
      tokens: manager(
        store,
        Uri.parse('http://127.0.0.1:${server.port}/token'),
      ),
      revocationEndpoint: Uri.parse(
        'http://127.0.0.1:${server.port}/oauth/revoke',
      ),
      hooks: hooks,
    ).signOut();

    expect(result.revoked, isTrue);
    expect(requests.single['token'], 'refresh-0');
    expect(requests.single['token_type_hint'], 'refresh_token');
    expect(requests.single['client_id'], 'stube-app');
    expect(hooks.calls, containsAll(['webview', 'backup']));
    expect(store.values, isEmpty);
  });

  test('a_failing_hook_does_not_stop_the_others', () async {
    final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = socket.port;
    await socket.close();
    final store = _RecordingStore({_key: 'refresh-0'});
    final hooks = _RecordingHooks(failing: {'webview'});

    final result = await SignOut(
      tokens: manager(store, Uri.parse('http://127.0.0.1:$port/token')),
      revocationEndpoint: Uri.parse('http://127.0.0.1:$port/oauth/revoke'),
      hooks: hooks,
    ).signOut();

    expect(result.revoked, isFalse);
    expect(store.values, isEmpty);
    expect(hooks.calls, [
      'webview',
      'backup',
    ], reason: 'the backup hook still runs after the webview hook throws');
  });

  test('sign_out_keeps_backup_ledger', () async {
    final socket = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = socket.port;
    await socket.close();
    final caches = Directory('${temp.path}/caches')..createSync();
    File('${caches.path}/objects.db').writeAsStringSync('cache');
    final ledger = File('${temp.path}/backup-ledger.db')
      ..writeAsStringSync('ledger');
    final store = _RecordingStore({_key: 'refresh-0'});
    final tokens = manager(store, Uri.parse('http://127.0.0.1:$port/token'));

    await SignOut(
      tokens: tokens,
      revocationEndpoint: Uri.parse('http://127.0.0.1:$port/oauth/revoke'),
      hooks: _RecordingHooks(),
    ).signOut(deleteCaches: caches);

    expect(caches.existsSync(), isFalse, reason: 'the confirmed caches go');
    expect(
      ledger.existsSync(),
      isTrue,
      reason: 'the ledger is kept, so signing in again does not re-upload',
    );

    // Without confirmation the caches stay.
    final kept = Directory('${temp.path}/kept')..createSync();
    await SignOut(
      tokens: tokens,
      revocationEndpoint: Uri.parse('http://127.0.0.1:$port/oauth/revoke'),
      hooks: _RecordingHooks(),
    ).signOut();
    expect(kept.existsSync(), isTrue);
  });

  group('without the account lock', () {
    late List<String> revokes;
    late _RecordingHooks hooks;
    late Directory caches;

    setUp(() {
      revokes = [];
      hooks = _RecordingHooks();
      caches = Directory('${temp.path}/caches')..createSync();
      File('${caches.path}/objects.db').writeAsStringSync('cache');
    });

    SignOut signOutOf(TokenManager tokens) => SignOut(
      tokens: tokens,
      revocationEndpoint: Uri.parse('https://x.example.test/oauth/revoke'),
      hooks: hooks,
      httpClient: MockClient((request) async {
        revokes.add(request.bodyFields['token']!);
        return http.Response('{}', 200);
      }),
    );

    void expectNothingDone(_RecordingStore store, TokenManager tokens) {
      expect(store.values, {_key: 'refresh-0'}, reason: 'secret kept');
      expect(revokes, isEmpty, reason: 'nothing revoked');
      expect(hooks.calls, isEmpty, reason: 'no hook ran');
      expect(File('${caches.path}/objects.db').existsSync(), isTrue);
    }

    test('sign_out_while_the_lock_is_held_keeps_everything', () async {
      final store = _RecordingStore({_key: 'refresh-0'});
      final tokens = TokenManager(
        secrets: store,
        accountKey: 'account-1',
        tokenEndpoint: Uri.parse('https://x.example.test/oauth/token'),
        clientId: 'stube-app',
        lockDirectory: temp,
        lockTimeout: const Duration(milliseconds: 100),
      );
      final holder = await LockFile.acquire(
        File(
          '${temp.path}/${base64Url.encode(utf8.encode('account-1')).replaceAll('=', '')}.lock',
        ),
        timeout: const Duration(seconds: 1),
      );
      addTearDown(holder.release);

      final result = await signOutOf(tokens).signOut(deleteCaches: caches);

      expect(result.blocked, SignOutBlock.accountLocked);
      expect(result.revoked, isFalse);
      expect(result.cachesDeleted, isFalse);
      expectNothingDone(store, tokens);
      await expectLater(
        tokens.signOut(),
        throwsA(
          isA<SignOutBlocked>().having(
            (e) => e.reason,
            'reason',
            SignOutBlock.accountLocked,
          ),
        ),
      );
    });

    test('sign_out_when_the_lock_cannot_be_taken_keeps_everything', () async {
      final blocker = File('${temp.path}/not-a-directory')
        ..writeAsStringSync('x');
      final store = _RecordingStore({_key: 'refresh-0'});
      final tokens = TokenManager(
        secrets: store,
        accountKey: 'account-1',
        tokenEndpoint: Uri.parse('https://x.example.test/oauth/token'),
        clientId: 'stube-app',
        lockDirectory: Directory('${blocker.path}/locks'),
        lockTimeout: const Duration(milliseconds: 100),
      );

      final result = await signOutOf(tokens).signOut(deleteCaches: caches);

      expect(result.blocked, SignOutBlock.lockUnavailable);
      expectNothingDone(store, tokens);
    });
  });
}

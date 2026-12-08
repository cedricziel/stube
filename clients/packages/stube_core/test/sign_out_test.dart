import 'dart:async';
import 'dart:convert';
import 'dart:io';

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
  final calls = <String>[];

  @override
  Future<void> clearWebviewCookies() async => calls.add('webview');

  @override
  Future<void> cancelScheduledWork() async => calls.add('backup');
}

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-sign-out-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  test('sign_out_offline_deletes_secret', () async {
    // A server that is not listening: revocation cannot succeed.
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final port = server.port;
    await server.close();
    final store = _RecordingStore({_key: 'refresh-0'});
    final hooks = _RecordingHooks();

    final result = await SignOut(
      secrets: store,
      accountKey: 'account-1',
      revocationEndpoint: Uri.parse('http://127.0.0.1:$port/oauth/revoke'),
      hooks: hooks,
    ).signOut();

    expect(result.revoked, isFalse);
    expect(
      store.values,
      isEmpty,
      reason: 'signing out works offline: the secret is deleted anyway',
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
      secrets: store,
      accountKey: 'account-1',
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

  test('sign_out_keeps_backup_ledger', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    unawaited(() async {
      await for (final request in server) {
        await request.drain<void>();
        request.response.statusCode = 200;
        await request.response.close();
      }
    }());
    final caches = Directory('${temp.path}/caches')..createSync();
    File('${caches.path}/objects.db').writeAsStringSync('cache');
    final ledger = File('${temp.path}/backup-ledger.db')
      ..writeAsStringSync('ledger');
    final store = _RecordingStore({_key: 'refresh-0'});

    await SignOut(
      secrets: store,
      accountKey: 'account-1',
      revocationEndpoint: Uri.parse(
        'http://127.0.0.1:${server.port}/oauth/revoke',
      ),
      hooks: _RecordingHooks(),
    ).signOut(deleteCaches: caches);

    expect(caches.existsSync(), isFalse, reason: 'the confirmed caches go');
    expect(
      ledger.existsSync(),
      isTrue,
      reason: 'the ledger is kept, so signing in again does not re-upload',
    );
  });
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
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

/// Passes token requests on to the real server. While [lose] is set it reads the whole answer, so
/// the server has committed, and then cuts the connection instead of sending it.
class _LossyLink {
  _LossyLink._(this._server, this._target);

  final HttpServer _server;
  final Uri _target;
  bool lose = false;

  /// The refresh token of each answer that was lost.
  final lost = <String>[];

  Uri get tokenEndpoint =>
      Uri.parse('http://127.0.0.1:${_server.port}/oauth/token');

  static Future<_LossyLink> start(String origin) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final link = _LossyLink._(server, Uri.parse('$origin/oauth/token'));
    unawaited(server.forEach(link._pass));
    return link;
  }

  Future<void> _pass(HttpRequest request) async {
    final answer = await http.post(
      _target,
      headers: {'content-type': request.headers.contentType.toString()},
      body: await utf8.decoder.bind(request).join(),
    );
    if (lose) {
      expect(answer.statusCode, 200);
      final json = jsonDecode(answer.body) as Map<String, dynamic>;
      lost.add(json['refresh_token'] as String);
      (await request.response.detachSocket(writeHeaders: false)).destroy();
      return;
    }
    request.response
      ..statusCode = answer.statusCode
      ..headers.contentType = ContentType.json
      ..write(answer.body);
    await request.response.close();
  }

  Future<void> close() => _server.close(force: true);
}

/// Runs only against a disposable server. From `clients/packages/stube_core`:
/// `python3 ../../../scripts/live-server.py path/to/stube -- dart test test/refresh_retry_live_test.dart`
void main() {
  final live = Platform.environment['STUBE_LIVE'];

  test('a_refresh_whose_answer_was_lost_keeps_the_person_signed_in', () async {
    final server =
        jsonDecode(await File(live!).readAsString()) as Map<String, dynamic>;
    final origin = server['origin'] as String;
    final hub = server['hub'] as Map<String, dynamic>;
    final first = hub['refresh_token'] as String;
    final key = refreshTokenKey('account-1');
    final store = _Store()..values[key] = first;
    final link = await _LossyLink.start(origin);
    addTearDown(link.close);
    final locks = await Directory.systemTemp.createTemp('stube-refresh-live');
    addTearDown(() => locks.delete(recursive: true));
    var signedOut = 0;
    TokenManager manager() => TokenManager(
      secrets: store,
      accountKey: 'account-1',
      tokenEndpoint: link.tokenEndpoint,
      clientId: 'stube-app',
      lockDirectory: locks,
      onSignedOut: () => signedOut++,
    );
    Future<int> asks(String token) async => (await http.get(
      Uri.parse('$origin/api/v1/me'),
      headers: {'authorization': 'Bearer $token'},
    )).statusCode;

    link.lose = true;
    final app = manager();
    expect(await app.refresh(), isNull);
    expect(link.lost, hasLength(1));
    expect(store.values[key], first, reason: 'the app never saw the new one');

    // The app was ended meanwhile: a new process has only what was stored.
    link.lose = false;
    final restarted = manager();
    final access = await restarted.accessTokenFor();
    expect(access, isNotNull);
    expect(await asks(access!), 200);
    final stored = store.values[key];
    expect(stored, isNot(first));
    expect(stored, isNot(link.lost.single));

    // The stored token is the live one.
    expect(await restarted.refresh(), isNotNull);
    expect(signedOut, 0);

    // The lost answer's token is not: using it ends the sign-in.
    store.values[key] = link.lost.single;
    expect(await manager().refresh(), isNull);
    expect(signedOut, 1);
  }, skip: live == null ? 'needs a disposable server' : false);
}

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _refresh = 'refresh-SECRET-1';
const _access = 'access-SECRET-1';

/// A store that remembers every read and write, for the "what is persisted"
/// tests.
class _RecordingStore implements SecretStore {
  final values = <String, String>{};
  final writes = <String, String>{};
  final reads = <String>[];

  @override
  Future<String?> read(String key) async {
    reads.add(key);
    return values[key];
  }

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

/// A token endpoint that only counts the requests it gets.
class _CountingEndpoint {
  _CountingEndpoint._(this._server);

  final HttpServer _server;
  var requests = 0;

  static Future<_CountingEndpoint> start() async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final endpoint = _CountingEndpoint._(server);
    unawaited(() async {
      await for (final request in server) {
        endpoint.requests++;
        request.response.statusCode = 500;
        await request.response.close();
      }
    }());
    return endpoint;
  }

  Uri get uri => Uri.parse('http://127.0.0.1:${_server.port}/token');

  Future<void> close() => _server.close(force: true);
}

TokenSet _tokens({
  String access = _access,
  String? refresh = _refresh,
  DateTime? expiresAt,
}) => TokenSet(
  accessToken: access,
  refreshToken: refresh,
  expiresAt: expiresAt ?? DateTime.now().add(const Duration(hours: 1)),
  scopes: const ['openid', 'offline_access'],
);

SignedInAccount _account({String subject = 'stube:identity:account:a'}) =>
    SignedInAccount(
      subject: subject,
      sessionId: 'session-1',
      name: 'Alex',
      email: 'alex@example.test',
      household: 'stube:identity:household:h1',
    );

String _lockFileName(String accountKey) =>
    '${base64Url.encode(utf8.encode(accountKey)).replaceAll('=', '')}.lock';

void main() {
  late Directory temp;
  late _CountingEndpoint endpoint;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-adopt-test');
    endpoint = await _CountingEndpoint.start();
  });

  tearDown(() async {
    await endpoint.close();
    await temp.delete(recursive: true);
  });

  TokenManager managerFor(
    SecretStore store,
    String accountKey, {
    Duration lockTimeout = const Duration(seconds: 40),
  }) => TokenManager(
    secrets: store,
    accountKey: accountKey,
    tokenEndpoint: endpoint.uri,
    clientId: 'stube-app',
    lockDirectory: Directory('${temp.path}/locks'),
    lockTimeout: lockTimeout,
  );

  test('adopt_writes_only_refresh_token_to_secret_store', () async {
    final store = _RecordingStore();
    final manager = managerFor(store, 'account-1');

    await manager.adopt(_tokens(), _account());

    expect(store.writes, {'stube.refresh.account-1': _refresh});
    expect(manager.household, 'stube:identity:household:h1');
  });

  test('adopt_keeps_access_token_in_memory_only', () async {
    final store = _RecordingStore();
    final manager = managerFor(store, 'account-1');

    await manager.adopt(_tokens(), _account());

    expect(manager.accessToken, _access);
    expect(store.values.values, isNot(contains(_access)));
    for (final entity in temp.listSync(recursive: true)) {
      if (entity is File) {
        expect(
          entity.readAsStringSync(),
          isNot(contains(_access)),
          reason: '${entity.path} must not hold the access token',
        );
      }
    }
    // A fresh manager (the next launch, another isolate) has no access token.
    expect(managerFor(store, 'account-1').accessToken, isNull);
  });

  test('adopt_does_not_refresh', () async {
    final store = _RecordingStore();
    final manager = managerFor(store, 'account-1');

    await manager.adopt(_tokens(), _account());

    expect(await manager.accessTokenFor(), _access);
    expect(endpoint.requests, 0);
    expect(store.reads, isEmpty);
  });

  test('adopt_without_refresh_token_is_refused_and_writes_nothing', () async {
    for (final missing in <String?>[null, '']) {
      final store = _RecordingStore();
      final manager = managerFor(store, 'account-1');

      await expectLater(
        manager.adopt(_tokens(refresh: missing), _account()),
        throwsA(
          isA<AdoptRefused>().having(
            (e) => e.problem,
            'problem',
            AdoptProblem.noRefreshToken,
          ),
        ),
      );

      expect(store.writes, isEmpty);
      expect(manager.accessToken, isNull);
      expect(manager.household, isNull);
      expect(
        Directory('${temp.path}/locks').existsSync(),
        isFalse,
        reason: 'a refused token set must not even take the lock',
      );
    }
  });

  test('adopt_waits_for_account_lock', () async {
    final store = _RecordingStore();
    final manager = managerFor(store, 'account-1');
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    final held = File('${locks.path}/${_lockFileName('account-1')}')
      ..writeAsStringSync('another-holder');

    var done = false;
    final adopting = manager
        .adopt(_tokens(), _account())
        .whenComplete(() => done = true);
    await Future<void>.delayed(const Duration(milliseconds: 300));

    expect(done, isFalse);
    expect(store.writes, isEmpty);

    held.deleteSync();
    await adopting;

    expect(store.writes, {'stube.refresh.account-1': _refresh});
    expect(held.existsSync(), isFalse, reason: 'adopt releases the lock');
  });

  test('adopt_gives_up_when_the_lock_stays_held', () async {
    final store = _RecordingStore();
    final manager = managerFor(
      store,
      'account-1',
      lockTimeout: const Duration(milliseconds: 100),
    );
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    File('${locks.path}/${_lockFileName('account-1')}')
        .writeAsStringSync('another-holder');

    await expectLater(
      manager.adopt(_tokens(), _account()),
      throwsA(
        isA<AdoptRefused>().having(
          (e) => e.problem,
          'problem',
          AdoptProblem.accountLocked,
        ),
      ),
    );

    expect(store.writes, isEmpty);
    expect(manager.accessToken, isNull);
  });

  test('adopt_keeps_accounts_and_servers_isolated', () async {
    final server = Uri.parse('https://x.example.test');
    final other = Uri.parse('https://y.example.test');
    final keyA = accountKeyFor(server, 'stube:identity:account:a');
    final keyB = accountKeyFor(other, 'stube:identity:account:b');
    final keyAOnY = accountKeyFor(other, 'stube:identity:account:a');
    expect({keyA, keyB, keyAOnY}, hasLength(3));

    final store = _RecordingStore()
      ..values[refreshTokenKey(keyA)] = 'refresh-of-A-on-X';
    final managerA = managerFor(store, keyA);
    final managerB = managerFor(store, keyB);

    // Account A's lock is held; B's adopt must neither wait for it nor touch
    // A's secret.
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    File('${locks.path}/${_lockFileName(keyA)}').writeAsStringSync('holder');
    await managerB.adopt(
      _tokens(access: 'access-of-B', refresh: 'refresh-of-B-on-Y'),
      _account(subject: 'stube:identity:account:b'),
    );

    expect(store.reads, isEmpty);
    expect(store.writes, {refreshTokenKey(keyB): 'refresh-of-B-on-Y'});
    expect(store.values[refreshTokenKey(keyA)], 'refresh-of-A-on-X');
    expect(managerA.accessToken, isNull);
    expect(managerB.accessToken, 'access-of-B');
  });

  test('account_record_and_logs_contain_no_secrets', () async {
    final server = Uri.parse('https://x.example.test');
    final store = _RecordingStore();
    final recordFile = File('${temp.path}/accounts.json');
    final serverFile = File('${temp.path}/servers.json');
    final logs = <String>[];

    await runZoned(
      () async {
        final account = _account();
        final record = AccountRecord.fromSignedIn(server, account);
        final manager = managerFor(store, record.accountKey);
        await manager.adopt(_tokens(), account);
        await FileAccountStorage(recordFile).upsert(record);
        await expectLater(
          manager.adopt(_tokens(refresh: null), account),
          throwsA(isA<AdoptRefused>()),
        );
        Zone.current.print('$record');
        Zone.current.print('${await FileAccountStorage(recordFile).load()}');
      },
      zoneSpecification: ZoneSpecification(
        print: (self, parent, zone, line) => logs.add(line),
      ),
    );

    final records = await FileAccountStorage(recordFile).load();
    expect(records.single.accountId, 'stube:identity:account:a');
    expect(records.single.household, 'stube:identity:household:h1');
    expect(records.single.name, 'Alex');
    final everything = [
      recordFile.readAsStringSync(),
      if (serverFile.existsSync()) serverFile.readAsStringSync(),
      ...logs,
    ].join('\n');
    expect(everything, isNot(contains(_refresh)));
    expect(everything, isNot(contains(_access)));
  });
}

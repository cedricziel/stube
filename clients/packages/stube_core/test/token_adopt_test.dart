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

final _serverX = Uri.parse('https://x.example.test');
final _serverY = Uri.parse('https://y.example.test');
const _subjectA = 'stube:identity:account:a';
const _subjectB = 'stube:identity:account:b';
final _keyA = accountKeyFor(_serverX, _subjectA);

SignedInAccount _account({String subject = _subjectA}) => SignedInAccount(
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
    SecretStore store, {
    Uri? server,
    String accountId = _subjectA,
    Duration lockTimeout = const Duration(seconds: 40),
  }) => TokenManager.forAccount(
    server: server ?? _serverX,
    accountId: accountId,
    secrets: store,
    tokenEndpoint: endpoint.uri,
    clientId: 'stube-app',
    lockDirectory: Directory('${temp.path}/locks'),
    lockTimeout: lockTimeout,
  );

  test('adopt_writes_only_refresh_token_to_secret_store', () async {
    final store = _RecordingStore();
    final manager = managerFor(store);

    await manager.adopt(_tokens(), _account(), server: _serverX);

    expect(store.writes, {refreshTokenKey(_keyA): _refresh});
    expect(manager.household, 'stube:identity:household:h1');
  });

  test('adopt_keeps_access_token_in_memory_only', () async {
    final store = _RecordingStore();
    final manager = managerFor(store);

    await manager.adopt(_tokens(), _account(), server: _serverX);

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
    expect(managerFor(store).accessToken, isNull);
  });

  test('adopt_does_not_refresh', () async {
    final store = _RecordingStore();
    final manager = managerFor(store);

    await manager.adopt(_tokens(), _account(), server: _serverX);

    expect(await manager.accessTokenFor(), _access);
    expect(endpoint.requests, 0);
    // It reads only its own account's token, to be able to roll back.
    expect(store.reads, [refreshTokenKey(_keyA)]);
  });

  test('adopt_with_a_guard_and_a_commit_needs_a_rollback', () async {
    var commits = 0;
    Future<void> commit() async => commits++;
    Future<void> rollback() async {}

    final unsafe = _RecordingStore();
    await expectLater(
      managerFor(unsafe).adoptWith(
        _tokens(),
        _account(),
        server: _serverX,
        isCurrent: () => true,
        steps: AdoptSteps(commit: commit),
      ),
      throwsArgumentError,
    );
    expect(unsafe.writes, isEmpty);
    expect(unsafe.reads, isEmpty);
    expect(commits, 0);
    expect(
      Directory('${temp.path}/locks').existsSync(),
      isFalse,
      reason: 'a refused call must not even take the lock',
    );

    final unguarded = _RecordingStore();
    await managerFor(unguarded).adoptWith(
      _tokens(),
      _account(),
      server: _serverX,
      steps: AdoptSteps(commit: commit),
    );
    expect(unguarded.values.values, contains(_refresh));
    final guarded = _RecordingStore();
    await managerFor(guarded).adoptWith(
      _tokens(),
      _account(),
      server: _serverX,
      isCurrent: () => true,
      steps: AdoptSteps(commit: commit, rollback: rollback),
    );
    expect(guarded.values.values, contains(_refresh));
    final noCommit = _RecordingStore();
    await managerFor(noCommit).adoptWith(
      _tokens(),
      _account(),
      server: _serverX,
      isCurrent: () => true,
      steps: const AdoptSteps(),
    );
    expect(noCommit.values.values, contains(_refresh));
    expect(commits, 2);
  });

  test('adopt_without_refresh_token_is_refused_and_writes_nothing', () async {
    for (final missing in <String?>[null, '']) {
      final store = _RecordingStore();
      final manager = managerFor(store);

      await expectLater(
        manager.adopt(_tokens(refresh: missing), _account(), server: _serverX),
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
    final manager = managerFor(store);
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    final held = File('${locks.path}/${_lockFileName(_keyA)}')
      ..writeAsStringSync('another-holder');

    var done = false;
    final adopting = manager
        .adopt(_tokens(), _account(), server: _serverX)
        .whenComplete(() => done = true);
    await Future<void>.delayed(const Duration(milliseconds: 300));

    expect(done, isFalse);
    expect(store.writes, isEmpty);

    held.deleteSync();
    await adopting;

    expect(store.writes, {refreshTokenKey(_keyA): _refresh});
    expect(held.existsSync(), isFalse, reason: 'adopt releases the lock');
  });

  test('adopt_gives_up_when_the_lock_stays_held', () async {
    final store = _RecordingStore();
    final manager = managerFor(
      store,
      lockTimeout: const Duration(milliseconds: 100),
    );
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    File('${locks.path}/${_lockFileName(_keyA)}')
        .writeAsStringSync('another-holder');

    await expectLater(
      manager.adopt(_tokens(), _account(), server: _serverX),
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
    final keyB = accountKeyFor(_serverY, _subjectB);
    final keyAOnY = accountKeyFor(_serverY, _subjectA);
    expect({_keyA, keyB, keyAOnY}, hasLength(3));

    final store = _RecordingStore()
      ..values[refreshTokenKey(_keyA)] = 'refresh-of-A-on-X';
    final managerA = managerFor(store);
    final managerB = managerFor(store, server: _serverY, accountId: _subjectB);

    // Account A's lock is held; B's adopt must neither wait for it nor touch
    // A's secret.
    final locks = Directory('${temp.path}/locks')..createSync(recursive: true);
    File('${locks.path}/${_lockFileName(_keyA)}').writeAsStringSync('holder');
    await managerB.adopt(
      _tokens(access: 'access-of-B', refresh: 'refresh-of-B-on-Y'),
      _account(subject: _subjectB),
      server: _serverY,
    );

    expect(store.reads, [
      refreshTokenKey(keyB),
    ], reason: 'only the adopting account\'s own key is read');
    expect(store.writes, {refreshTokenKey(keyB): 'refresh-of-B-on-Y'});
    expect(store.values[refreshTokenKey(_keyA)], 'refresh-of-A-on-X');
    expect(managerA.accessToken, isNull);
    expect(managerB.accessToken, 'access-of-B');
  });

  /// Adopts [tokens] for [account] on [server] through a manager bound to
  /// account A on server X and expects it to be refused with [problem] before
  /// anything happened, both on a fresh manager and on one that already holds
  /// A's session.
  Future<void> expectMismatchRefused({
    required AdoptProblem problem,
    required SignedInAccount account,
    required Uri server,
    required String otherKey,
  }) async {
    final otherSecret = refreshTokenKey(otherKey);
    final locks = Directory('${temp.path}/locks');

    Matcher refused() => throwsA(
      isA<AdoptRefused>().having((e) => e.problem, 'problem', problem),
    );

    // A fresh manager: no lock directory, no secret, no session.
    final fresh = _RecordingStore()
      ..values[refreshTokenKey(_keyA)] = 'refresh-of-A';
    final freshManager = managerFor(fresh);
    await expectLater(
      freshManager.adopt(
        _tokens(access: 'access-of-B', refresh: 'refresh-of-B'),
        account,
        server: server,
      ),
      refused(),
    );
    expect(locks.existsSync(), isFalse, reason: 'no lock directory');
    expect(fresh.writes, isEmpty);
    expect(fresh.reads, isEmpty);
    expect(fresh.values, {refreshTokenKey(_keyA): 'refresh-of-A'});
    expect(fresh.values, isNot(contains(otherSecret)));
    expect(freshManager.accessToken, isNull);
    expect(freshManager.accessTokenExpiresAt, isNull);
    expect(freshManager.household, isNull);

    // A manager that already adopted A: nothing it holds changes.
    final store = _RecordingStore();
    final manager = managerFor(store);
    await manager.adopt(_tokens(), _account(), server: _serverX);
    final access = manager.accessToken;
    final expiresAt = manager.accessTokenExpiresAt;
    final household = manager.household;
    final writes = Map.of(store.writes);
    final listing = locks.listSync().map((e) => e.path).toList();

    await expectLater(
      manager.adopt(
        _tokens(
          access: 'access-of-B',
          refresh: 'refresh-of-B',
          expiresAt: DateTime.now().add(const Duration(days: 1)),
        ),
        account,
        server: server,
      ),
      refused(),
    );

    expect(store.writes, writes);
    expect(store.values, {refreshTokenKey(_keyA): _refresh});
    expect(store.values, isNot(contains(otherSecret)));
    expect(locks.listSync().map((e) => e.path), listing);
    expect(manager.accessToken, access);
    expect(manager.accessTokenExpiresAt, expiresAt);
    expect(manager.household, household);
  }

  test('adopt_refuses_other_account_subject', () async {
    await expectMismatchRefused(
      problem: AdoptProblem.accountMismatch,
      account: _account(subject: _subjectB),
      server: _serverX,
      otherKey: accountKeyFor(_serverX, _subjectB),
    );
  });

  test('adopt_refuses_other_server_origin', () async {
    await expectMismatchRefused(
      problem: AdoptProblem.serverMismatch,
      account: _account(),
      server: _serverY,
      otherKey: accountKeyFor(_serverY, _subjectA),
    );
  });

  test('adopt_refuses_a_manager_that_is_not_bound_to_an_account', () async {
    final store = _RecordingStore();
    final manager = TokenManager(
      secrets: store,
      accountKey: _keyA,
      tokenEndpoint: endpoint.uri,
      clientId: 'stube-app',
      lockDirectory: Directory('${temp.path}/locks'),
    );

    await expectLater(
      manager.adopt(_tokens(), _account(), server: _serverX),
      throwsA(
        isA<AdoptRefused>().having(
          (e) => e.problem,
          'problem',
          AdoptProblem.notBound,
        ),
      ),
    );

    expect(store.writes, isEmpty);
    expect(Directory('${temp.path}/locks').existsSync(), isFalse);
    expect(manager.accessToken, isNull);
  });

  test('adopt_accepts_matching_pair_with_equivalent_origin', () async {
    final store = _RecordingStore();
    final manager = managerFor(store, server: Uri.parse('https://example.org'));

    await manager.adopt(
      _tokens(),
      _account(),
      server: Uri.parse('HTTPS://Example.org:443/'),
    );

    final key = accountKeyFor(Uri.parse('https://example.org'), _subjectA);
    expect(store.writes, {refreshTokenKey(key): _refresh});
    expect(manager.accessToken, _access);
  });

  test('for_account_key_matches_the_account_record_key', () async {
    final store = _RecordingStore();
    final manager = managerFor(
      store,
      server: Uri.parse('HTTPS://X.Example.test:443/'),
    );
    final record = AccountRecord.fromSignedIn(_serverX, _account());

    await manager.adopt(_tokens(), _account(), server: _serverX);

    expect(store.writes.keys, [refreshTokenKey(record.accountKey)]);
  });

  test('canonical_origin_normalises_scheme_host_port_and_path', () {
    String canon(String url) => canonicalOrigin(Uri.parse(url)).toString();

    expect(canon('HTTPS://Example.org:443/'), 'https://example.org');
    expect(canon('https://example.org'), 'https://example.org');
    expect(canon('http://Example.org:80/a/b?q=1#f'), 'http://example.org');
    expect(canon('https://example.org:8443/x'), 'https://example.org:8443');
    expect(canon('https://example.org:80'), 'https://example.org:80');
    expect(canon('http://example.org:443'), 'http://example.org:443');
    expect(canon('https://user:pw@example.org/'), 'https://example.org');
    expect(canon('http://[::1]:8080/'), 'http://[::1]:8080');
    expect(canon('http://127.0.0.1:80'), 'http://127.0.0.1');
  });

  test('account_record_and_logs_contain_no_secrets', () async {
    final server = _serverX;
    final store = _RecordingStore();
    final recordFile = File('${temp.path}/accounts.json');
    final serverFile = File('${temp.path}/servers.json');
    final logs = <String>[];

    await runZoned(
      () async {
        final account = _account();
        final record = AccountRecord.fromSignedIn(server, account);
        final manager = managerFor(store);
        await manager.adopt(_tokens(), account, server: server);
        await FileAccountStorage(recordFile).upsert(record);
        await expectLater(
          manager.adopt(_tokens(refresh: null), account, server: server),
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

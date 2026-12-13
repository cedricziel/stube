import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _origin = 'https://x.example.test';
const _subject = 'stube:identity:account:a';
const _refresh = 'refresh-SECRET-1';
const _access = 'access-SECRET-1';

class _ListableStore implements ListableSecretStore {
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
  Future<void> delete(String key) async => values.remove(key);

  @override
  Future<List<String>> keys() async => values.keys.toList();
}

class _Hooks implements SignOutHooks {
  final calls = <String>[];

  @override
  Future<void> clearWebviewCookies() async => calls.add('webview');

  @override
  Future<void> cancelScheduledWork() async => calls.add('backup');
}

Server _server({String origin = _origin, String? issuer}) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo(name: 'Home', version: '1.0.0', modules: const {}),
  metadata: OpenIdMetadata(
    issuer: Uri.parse(issuer ?? origin),
    authorizationEndpoint: Uri.parse('$origin/oauth/authorize'),
    tokenEndpoint: Uri.parse('$origin/oauth/token'),
    jwksUri: Uri.parse('$origin/oauth/jwks'),
  ),
);

SignInSucceeded _signedIn({
  String subject = _subject,
  String? refresh = _refresh,
}) => SignInSucceeded(
  tokens: TokenSet(
    accessToken: _access,
    refreshToken: refresh,
    expiresAt: DateTime.now().add(const Duration(hours: 1)),
    scopes: const ['openid'],
  ),
  account: SignedInAccount(
    subject: subject,
    sessionId: 'session-1',
    name: 'Alex',
    household: 'stube:identity:household:h1',
  ),
);

Matcher _failed(AdoptFailure failure) =>
    isA<AdoptFailed>().having((r) => r.failure, 'failure', failure);

void main() {
  late Directory base;
  late _ListableStore store;
  late List<Uri> revoked;

  setUp(() async {
    base = await Directory.systemTemp.createTemp('stube-sessions-test');
    store = _ListableStore();
    revoked = [];
  });

  tearDown(() async {
    await base.delete(recursive: true);
  });

  http.Client client() => MockClient((request) async {
    if (request.url.path == '/oauth/revoke') {
      revoked.add(request.url);
      return http.Response('{}', 200);
    }
    return http.Response('{}', 404);
  });

  AccountSessions sessions({
    Duration lock = const Duration(seconds: 5),
    Duration storageLock = const Duration(seconds: 5),
  }) => AccountSessions(
    base: base,
    secrets: store,
    hooks: _Hooks(),
    httpClient: client(),
    adoptLockTimeout: lock,
    storageLockTimeout: storageLock,
  );

  File accountsFile() => File('${base.path}/accounts.json');

  List<String> everythingOnDisk() => [
    for (final e in base.listSync(recursive: true))
      if (e is File) e.readAsStringSync(),
  ];

  void expectNothingStored() {
    expect(store.values, isEmpty);
    expect(store.writes, isEmpty);
    expect(accountsFile().existsSync(), isFalse);
    expect(
      base.listSync(recursive: true).whereType<File>(),
      isEmpty,
      reason: 'no record, lock or private file',
    );
  }

  test('adopt_stores_secret_record_and_private_directory', () async {
    final result = await sessions().adopt(_server(), _signedIn());

    final session = (result as SessionAdopted).session;
    expect(store.values, {
      refreshTokenKey(session.record.accountKey): _refresh,
    });
    expect(session.record.accountId, _subject);
    expect(session.record.household, 'stube:identity:household:h1');
    expect(session.tokens.accessToken, _access);
    expect(
      Directory('${base.path}/accounts/${session.record.accountKey}')
          .existsSync(),
      isTrue,
    );
    final disk = everythingOnDisk().join('\n');
    expect(disk, isNot(contains(_refresh)));
    expect(disk, isNot(contains(_access)));
  });

  test('adopt_refuses_an_issuer_that_is_not_the_server_origin', () async {
    final result = await sessions().adopt(
      _server(issuer: 'https://evil.example.test'),
      _signedIn(),
    );

    expect(result, _failed(AdoptFailure.issuerMismatch));
    expectNothingStored();
  });

  test('adopt_accepts_an_issuer_spelled_differently', () async {
    final result = await sessions().adopt(
      _server(issuer: 'HTTPS://X.Example.test:443/'),
      _signedIn(),
    );

    expect(result, isA<SessionAdopted>());
  });

  test('adopt_without_refresh_token_writes_nothing', () async {
    final result = await sessions().adopt(_server(), _signedIn(refresh: null));

    expect(result, _failed(AdoptFailure.noRefreshToken));
    expectNothingStored();
  });

  test('adopt_with_blank_subject_writes_nothing', () async {
    final result = await sessions().adopt(_server(), _signedIn(subject: ' '));

    expect(result, _failed(AdoptFailure.invalidAccount));
    expectNothingStored();
  });

  test('adopt_reports_account_locked_quickly', () async {
    final key = accountKeyFor(Uri.parse(_origin), _subject);
    final locks = Directory('${base.path}/locks')..createSync();
    File(
      '${locks.path}/${base64Url.encode(utf8.encode(key)).replaceAll('=', '')}.lock',
    ).writeAsStringSync('another sign-in');

    final stopwatch = Stopwatch()..start();
    final result = await sessions(lock: const Duration(milliseconds: 150))
        .adopt(_server(), _signedIn());

    expect(result, _failed(AdoptFailure.accountLocked));
    expect(stopwatch.elapsed, lessThan(const Duration(seconds: 3)));
    expect(store.values, isEmpty);
    expect(accountsFile().existsSync(), isFalse);
  });

  test('adopt_rolls_back_the_secret_when_the_record_write_fails', () async {
    // A directory where the record file belongs: the final rename fails.
    Directory(accountsFile().path).createSync();

    final result = await sessions().adopt(_server(), _signedIn());

    expect(result, _failed(AdoptFailure.accountNotSaved));
    expect(store.values, isEmpty, reason: 'the new secret is rolled back');
    expect(revoked, [
      Uri.parse('$_origin/oauth/revoke'),
    ], reason: 'the unsaved refresh token is revoked');
    expect(Directory('${base.path}/accounts').listSync(), isEmpty);
  });

  group('restore', () {
    Future<AccountRecord> signedIn() async {
      final result = await sessions().adopt(_server(), _signedIn());
      return (result as SessionAdopted).session.record;
    }

    test('restore_returns_the_signed_in_account', () async {
      final record = await signedIn();

      final restored = await sessions().restore([_server()]);

      expect(restored, hasLength(1));
      expect(restored.single.record.accountKey, record.accountKey);
      expect(restored.single.record.household, 'stube:identity:household:h1');
      expect(restored.single.tokens.accessToken, isNull);
      expect(store.values, hasLength(1));
    });

    test('restore_removes_a_record_without_a_secret', () async {
      final record = await signedIn();
      store.values.clear();

      final restored = await sessions().restore([_server()]);

      expect(restored, isEmpty);
      expect(await FileAccountStorage(accountsFile()).load(), isEmpty);
      expect(
        Directory('${base.path}/accounts/${record.accountKey}').existsSync(),
        isFalse,
      );
    });

    test('restore_deletes_a_secret_without_a_record', () async {
      final record = await signedIn();
      store.values[refreshTokenKey('orphan')] = 'orphan-refresh';
      store.values['unrelated.key'] = 'kept';

      final restored = await sessions().restore([_server()]);

      expect(restored, hasLength(1));
      expect(store.values, {
        refreshTokenKey(record.accountKey): _refresh,
        'unrelated.key': 'kept',
      });
    });

    test('restore_treats_a_corrupt_record_file_as_signed_out', () async {
      final record = await signedIn();
      accountsFile().writeAsStringSync('{nope');

      final restored = await sessions().restore([_server()]);

      expect(restored, isEmpty);
      expect(
        base.listSync().any((e) => e.path.contains('accounts.json.corrupt-')),
        isTrue,
      );
      expect(
        store.values.containsKey(refreshTokenKey(record.accountKey)),
        isFalse,
        reason: 'the secret of a lost record is an orphan',
      );
    });

    test('restore_keeps_an_account_whose_server_is_not_known_yet', () async {
      await signedIn();

      final restored = await sessions().restore([]);

      expect(restored, isEmpty);
      expect(store.values, hasLength(1));
      expect(await FileAccountStorage(accountsFile()).load(), hasLength(1));
    });

    test('restore_clears_a_lock_a_dead_process_left', () async {
      final key = accountKeyFor(Uri.parse(_origin), _subject);
      final locks = Directory('${base.path}/locks')..createSync();
      File(
        '${locks.path}/${base64Url.encode(utf8.encode(key)).replaceAll('=', '')}.lock',
      ).writeAsStringSync('dead');
      File('${accountsFile().path}.lock').writeAsStringSync('dead');

      await sessions().restore([_server()]);
      final result = await sessions(lock: const Duration(milliseconds: 150))
          .adopt(_server(), _signedIn());

      expect(result, isA<SessionAdopted>());
    });
  });

  group('AccountDirectories', () {
    test('account_directory_is_private_and_per_account', () async {
      final directories = AccountDirectories(Directory('${base.path}/base'));
      final a = await directories.create(
        Uri.parse('https://x.example.test'),
        'a',
      );
      final b = await directories.create(
        Uri.parse('https://y.example.test'),
        'a',
      );
      final c = await directories.create(
        Uri.parse('HTTPS://X.example.test:443'),
        'a',
      );

      expect(a.path, isNot(b.path));
      expect(c.path, a.path, reason: 'the same account, spelled differently');
      expect(a.path, startsWith('${base.path}/base'));
      if (Platform.isLinux || Platform.isMacOS) {
        expect(a.statSync().mode & 0x1ff, 0x1c0, reason: 'rwx------ (0700)');
        expect(a.parent.statSync().mode & 0x1ff, 0x1c0);
      }

      await directories.delete(Uri.parse('https://x.example.test'), 'a');
      expect(a.existsSync(), isFalse);
      expect(b.existsSync(), isTrue);
    });
  });
}

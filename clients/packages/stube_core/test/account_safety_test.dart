import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

AccountRecord _record(String id, {String server = 'https://x.example.test'}) =>
    AccountRecord(server: Uri.parse(server), accountId: id);

const _server = 'https://x.example.test';
const _subject = 'stube:identity:account:a';

TokenSet _tokens() => TokenSet(
  accessToken: 'access',
  refreshToken: 'refresh',
  expiresAt: DateTime.now().add(const Duration(hours: 1)),
  scopes: const [],
);

TokenManager _manager(
  Object server,
  String accountId,
  Map<String, String> values,
  Directory locks,
) => TokenManager.forAccount(
  server: server is Uri ? server : Uri.parse('$server'),
  accountId: accountId,
  secrets: _MapStore(values),
  tokenEndpoint: Uri.parse('$_server/token'),
  clientId: 'stube-app',
  lockDirectory: locks,
);

Matcher _refused(AdoptProblem problem) =>
    isA<AdoptRefused>().having((e) => e.problem, 'problem', problem);

/// Upserts from another isolate; only sendable values cross the boundary.
Future<void> _upsertInIsolate(List<String> args) => Isolate.run(() async {
  final storage = FileAccountStorage(
    File(args[0]),
    lockTimeout: const Duration(seconds: 20),
  );
  for (var i = 0; i < 10; i++) {
    await storage.upsert(_record('${args[1]}-$i'));
  }
});

void main() {
  late Directory temp;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-safety-test');
  });

  tearDown(() async {
    await temp.delete(recursive: true);
  });

  Directory locks() => Directory('${temp.path}/locks');

  group('account keys', () {
    test('account_key_canonicalises_the_server', () {
      expect(
        accountKeyFor(Uri.parse('HTTPS://X.Example.test:443/'), 'a'),
        accountKeyFor(Uri.parse(_server), 'a'),
      );
      expect(
        accountKeyFor(Uri.parse('$_server:8443'), 'a'),
        isNot(accountKeyFor(Uri.parse(_server), 'a')),
      );
    });

    test(
      'record_key_and_manager_key_agree_for_a_noncanonical_server',
      () async {
        final record = _record(_subject, server: 'HTTPS://X.Example.test:443/');
        final values = <String, String>{};
        final manager = _manager(
          record.server,
          record.accountId,
          values,
          locks(),
        );

        await manager.adopt(
          _tokens(),
          const SignedInAccount(subject: _subject, sessionId: 's'),
          server: Uri.parse(_server),
        );

        expect(values.keys, [refreshTokenKey(record.accountKey)]);
      },
    );
  });

  group('subject', () {
    for (final blank in ['', ' \t\n ']) {
      test('for_account_refuses_a_blank_subject', () {
        expect(
          () => _manager(Uri.parse(_server), blank, {}, temp),
          throwsA(_refused(AdoptProblem.invalidAccount)),
        );
      });

      test('adopt_refuses_a_blank_subject', () async {
        final values = <String, String>{};
        final manager = _manager(Uri.parse(_server), _subject, values, locks());

        await expectLater(
          manager.adopt(
            _tokens(),
            SignedInAccount(subject: blank, sessionId: 's'),
            server: Uri.parse(_server),
          ),
          throwsA(_refused(AdoptProblem.invalidAccount)),
        );

        expect(values, isEmpty);
        expect(locks().existsSync(), isFalse);
        expect(manager.accessToken, isNull);
      });
    }
  });

  test('adopt_reports_account_locked_after_the_short_timeout', () async {
    final values = <String, String>{};
    final manager = _manager(Uri.parse(_server), _subject, values, locks());
    final name = accountKeyFor(Uri.parse(_server), _subject);
    File('${(locks()..createSync()).path}/${base64LockName(name)}.lock')
        .writeAsStringSync('other');

    await expectLater(
      manager.adopt(
        _tokens(),
        const SignedInAccount(subject: _subject, sessionId: 's'),
        server: Uri.parse(_server),
        lockTimeout: const Duration(milliseconds: 150),
      ),
      throwsA(_refused(AdoptProblem.accountLocked)),
    );

    expect(values, isEmpty);
  });

  group('FileAccountStorage', () {
    test('file_account_storage_serialises_writes_within_an_isolate', () async {
      // A 1 ms lock timeout: calls of one isolate queue behind each other
      // instead of polling the lock file, so none of them runs out of time.
      final storage = FileAccountStorage(
        File('${temp.path}/accounts.json'),
        lockTimeout: const Duration(milliseconds: 1),
      );

      await Future.wait([
        for (var i = 0; i < 25; i++) storage.upsert(_record('account-$i')),
      ]);

      expect(await storage.load(), hasLength(25));
      expect(Directory(temp.path).listSync().map((e) => e.path), [
        '${temp.path}/accounts.json',
      ], reason: 'no lock or temp file is left behind');
    });

    test('file_account_storage_serialises_writes_across_isolates', () async {
      final path = '${temp.path}/accounts.json';

      await Future.wait([
        for (final prefix in ['a', 'b', 'c']) _upsertInIsolate([path, prefix]),
      ]);

      expect(await FileAccountStorage(File(path)).load(), hasLength(30));
    });

    test('file_account_storage_reports_busy_and_keeps_the_file', () async {
      final file = File('${temp.path}/accounts.json');
      final storage = FileAccountStorage(
        file,
        lockTimeout: const Duration(milliseconds: 150),
      );
      await storage.upsert(_record('kept'));
      final before = file.readAsStringSync();
      File('${file.path}.lock').writeAsStringSync('another-process');

      await expectLater(
        storage.upsert(_record('lost')),
        throwsA(isA<AccountStorageBusy>()),
      );

      expect(file.readAsStringSync(), before);
    });

    test('corrupt_account_file_is_moved_aside_and_read_as_empty', () async {
      for (final garbage in ['{nope', '[1,2]', '{"accounts": 7}']) {
        final dir = await temp.createTemp('corrupt');
        final file = File('${dir.path}/accounts.json')
          ..writeAsStringSync(garbage);
        final storage = FileAccountStorage(file);

        expect(await storage.load(), isEmpty);

        expect(file.existsSync(), isFalse, reason: 'moved aside: $garbage');
        final aside = dir
            .listSync()
            .whereType<File>()
            .where((f) => f.path.contains('accounts.json.corrupt-'))
            .toList();
        expect(aside, hasLength(1));
        expect(aside.single.readAsStringSync(), garbage);

        // The next write starts a clean file next to the evidence.
        await storage.upsert(_record('fresh'));
        expect(await storage.load(), hasLength(1));
      }
    });
  });
}

class _MapStore implements SecretStore {
  _MapStore(this.values);

  final Map<String, String> values;

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

String base64LockName(String accountKey) =>
    base64Url.encode(utf8.encode(accountKey)).replaceAll('=', '');

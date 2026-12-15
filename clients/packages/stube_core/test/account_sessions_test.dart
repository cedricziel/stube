import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _origin = 'https://x.example.test';
const _subject = 'stube:identity:account:a';
const _other = 'stube:identity:account:b';
const _refresh = 'refresh-SECRET-1';
const _access = 'access-SECRET-1';

bool get _isRoot =>
    Platform.isLinux &&
    Process.runSync('id', ['-u']).stdout.toString().trim() == '0';

/// A keystore that can fail, record what is read, and pause after a write.
class _Store implements SecretStore {
  final values = <String, String>{};
  final reads = <String>[];
  final deletes = <String>[];
  bool failReads = false;
  bool failDeletes = false;
  Future<void> Function(String key)? beforeRead;
  Future<void> Function()? beforeDelete;
  bool Function(String value)? failWriteOf;
  Future<void> Function(String value)? afterWrite;

  @override
  Future<String?> read(String key) async {
    reads.add(key);
    await beforeRead?.call(key);
    if (failReads) {
      throw StateError('keystore unavailable');
    }
    return values[key];
  }

  @override
  Future<void> write(String key, String value) async {
    if (failWriteOf?.call(value) ?? false) {
      throw StateError('keystore write failed');
    }
    values[key] = value;
    await afterWrite?.call(value);
  }

  @override
  Future<void> delete(String key) async {
    deletes.add(key);
    await beforeDelete?.call();
    if (failDeletes) {
      throw StateError('keystore delete failed');
    }
    values.remove(key);
  }
}

class _Hooks {
  final calls = <String>[];

  /// `hook:accountId` for every call, to tell whose hook ran.
  final accounts = <String>[];

  /// Thrown by the first hook when set; the second still has to run.
  Object? failFirstWith;
  Future<void> Function()? beforeSecond;

  AccountSignOutHooks get scoped => AccountSignOutHooks(
    clearWebviewCookies: clearWebviewCookies,
    cancelScheduledWork: cancelScheduledWork,
  );

  Future<void> clearWebviewCookies(AccountRecord account) async {
    calls.add('webview');
    accounts.add('webview:${account.accountId}');
    final failure = failFirstWith;
    if (failure != null) {
      throw failure;
    }
  }

  Future<void> cancelScheduledWork(AccountRecord account) async {
    await beforeSecond?.call();
    calls.add('backup');
    accounts.add('backup:${account.accountId}');
  }
}

Server _server({String? issuer, String? revocation, String? tokenEndpoint}) =>
    Server(
      origin: Uri.parse(_origin),
      info: ServerInfo(name: 'Home', version: '1.0.0', modules: const {}),
      metadata: OpenIdMetadata(
        issuer: Uri.parse(issuer ?? _origin),
        authorizationEndpoint: Uri.parse('$_origin/oauth/authorize'),
        tokenEndpoint: Uri.parse(tokenEndpoint ?? '$_origin/oauth/token'),
        jwksUri: Uri.parse('$_origin/oauth/jwks'),
        revocationEndpoint: revocation == null ? null : Uri.parse(revocation),
      ),
    );

SignInSucceeded _signedIn({
  String subject = _subject,
  String? refresh = _refresh,
  String sid = 'session-1',
}) => SignInSucceeded(
  tokens: TokenSet(
    accessToken: _access,
    refreshToken: refresh,
    expiresAt: DateTime.now().add(const Duration(hours: 1)),
    scopes: const ['openid'],
  ),
  account: SignedInAccount(
    subject: subject,
    sessionId: sid,
    name: 'Alex',
    household: 'stube:identity:household:h1',
  ),
);

Matcher _failed(AdoptFailure failure) =>
    isA<AdoptFailed>().having((r) => r.failure, 'failure', failure);

String _lockName(String key) =>
    base64Url.encode(utf8.encode(key)).replaceAll('=', '');

void main() {
  late Directory base;
  late _Store store;
  late _Hooks hooks;
  late List<String> revoked;
  late List<String> refreshed;
  Completer<void>? tokenGate;
  late int tokenStatus;
  late int revokeStatus;

  setUp(() async {
    base = await Directory.systemTemp.createTemp('stube-sessions-test');
    store = _Store();
    hooks = _Hooks();
    revoked = [];
    refreshed = [];
    tokenGate = null;
    tokenStatus = 200;
    revokeStatus = 200;
  });

  tearDown(() async {
    await Process.run('chmod', ['-R', 'u+rwx', base.path]);
    await base.delete(recursive: true);
  });

  http.Client client() => MockClient((request) async {
    if (request.url.path == '/oauth/revoke') {
      revoked.add(request.bodyFields['token']!);
      return http.Response('{}', revokeStatus);
    }
    if (request.url.path == '/oauth/token') {
      refreshed.add(
        request.bodyFields['refresh_token'] ??
            request.bodyFields['subject_token']!,
      );
      await tokenGate?.future;
      if (tokenStatus != 200) {
        return http.Response(
          jsonEncode({'error': 'invalid_grant'}),
          tokenStatus,
        );
      }
      return http.Response(
        jsonEncode({
          'access_token': 'access-rotated',
          'refresh_token': 'refresh-rotated-${refreshed.length}',
          'expires_in': 3600,
        }),
        200,
      );
    }
    return http.Response('{}', 404);
  });

  AccountSessions sessions({
    Duration lock = const Duration(seconds: 5),
    Duration storageLock = const Duration(seconds: 5),
    Duration restoreLock = const Duration(seconds: 5),
    Duration signOutLock = const Duration(seconds: 5),
    void Function(AccountRecord)? onRevoked,
    Future<void> Function(Directory)? deleteTree,
  }) => AccountSessions(
    base: base,
    secrets: store,
    hooks: hooks.scoped,
    httpClient: client(),
    adoptLockTimeout: lock,
    restoreLockTimeout: restoreLock,
    storageLockTimeout: storageLock,
    signOutLockTimeout: signOutLock,
    onRevoked: onRevoked,
    deleteTree: deleteTree,
  );

  File accountsFile() => File('${base.path}/accounts.json');
  String keyOf(String subject) => accountKeyFor(Uri.parse(_origin), subject);
  Directory folderOf(String subject) =>
      Directory('${base.path}/accounts/${keyOf(subject)}');
  File markerOf(String subject) =>
      File('${folderOf(subject).path}/${AccountSessions.pendingMarker}');
  String secretOf(String subject) =>
      store.values[refreshTokenKey(keyOf(subject))] ?? '';

  /// Makes the accounts file busy: an upsert gives up after [storageLock].
  File holdAccountsFileLock() =>
      File('${accountsFile().path}.lock')..writeAsStringSync('another process');

  List<String> everythingOnDisk() => [
    for (final e in base.listSync(recursive: true))
      if (e is File) e.readAsStringSync(),
  ];

  Future<SessionAdopted> adoptOk(
    AccountSessions s, {
    String subject = _subject,
    String refresh = _refresh,
    String sid = 'session-1',
    Server? server,
  }) async {
    final result = await s.adopt(
      server ?? _server(),
      _signedIn(subject: subject, refresh: refresh, sid: sid),
    );
    return result as SessionAdopted;
  }

  void expectNothingStored() {
    expect(store.values, isEmpty);
    expect(accountsFile().existsSync(), isFalse);
    expect(base.listSync(recursive: true).whereType<File>(), isEmpty);
  }

  test('adopt_stores_secret_record_and_private_directory', () async {
    final session = (await adoptOk(sessions())).session;

    expect(store.values, {
      refreshTokenKey(session.record.accountKey): _refresh,
    });
    expect(session.record.accountId, _subject);
    expect(session.record.household, 'stube:identity:household:h1');
    expect(session.record.sessionId, 'session-1');
    expect(session.tokens.accessToken, _access);
    expect(folderOf(_subject).existsSync(), isTrue);
    expect(markerOf(_subject).existsSync(), isFalse, reason: 'committed');
    expect(hooks.calls, isEmpty);
  });

  test(
    'adopt_abandoned_after_secret_write_rolls_back_every_side_effect',
    () async {
      var current = true;
      store.afterWrite = (_) async {
        current = false;
      };

      final result = await sessions().adopt(
        _server(),
        _signedIn(),
        isCurrent: () => current,
      );

      expect(result, _failed(AdoptFailure.abandoned));
      expectNothingStored();
    },
  );

  test('adopt_reports_the_commit_before_the_journal_is_cleaned', () async {
    var markerThen = false;
    var secretThen = '';
    var recordThen = false;

    final result = await sessions().adopt(
      _server(),
      _signedIn(),
      onCommitAccepted: () {
        markerThen = markerOf(_subject).existsSync();
        secretThen = secretOf(_subject);
        recordThen = accountsFile().readAsStringSync().contains(_subject);
      },
    );

    expect(result, isA<SessionAdopted>());
    expect(markerThen, isTrue, reason: 'journal cleanup comes after');
    expect(secretThen, _refresh);
    expect(recordThen, isTrue);
    expect(markerOf(_subject).existsSync(), isFalse);
  });

  test('adopt_survives_a_commit_callback_that_throws', () async {
    final result = await sessions().adopt(
      _server(),
      _signedIn(),
      onCommitAccepted: () => throw StateError('the screen is gone'),
    );

    expect(result, isA<SessionAdopted>());
    expect(secretOf(_subject), _refresh);
    expect(markerOf(_subject).existsSync(), isFalse);
  });

  test('adopt_abandoned_before_the_commit_never_reports_one', () async {
    var current = true;
    var reported = 0;
    store.afterWrite = (_) async {
      current = false;
    };

    final result = await sessions().adopt(
      _server(),
      _signedIn(),
      isCurrent: () => current,
      onCommitAccepted: () => reported++,
    );

    expect(result, _failed(AdoptFailure.abandoned));
    expect(reported, 0);
    expectNothingStored();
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

  test('adopt_refusals_before_any_write_store_nothing', () async {
    expect(
      await sessions().adopt(_server(), _signedIn(refresh: null)),
      _failed(AdoptFailure.noRefreshToken),
    );
    expect(
      await sessions().adopt(_server(), _signedIn(subject: ' ')),
      _failed(AdoptFailure.invalidAccount),
    );
    expectNothingStored();
  });

  test('adopt_reports_account_locked_quickly', () async {
    final locks = Directory('${base.path}/locks')..createSync();
    File('${locks.path}/${_lockName(keyOf(_subject))}.lock')
        .writeAsStringSync('another sign-in');

    final stopwatch = Stopwatch()..start();
    final result = await sessions(lock: const Duration(milliseconds: 150))
        .adopt(_server(), _signedIn());

    expect(result, _failed(AdoptFailure.accountLocked));
    expect(stopwatch.elapsed, lessThan(const Duration(seconds: 3)));
    expect(store.values, isEmpty);
    expect(accountsFile().existsSync(), isFalse);
  });

  test('adopt_storage_failures_are_typed_and_change_nothing', () async {
    store.failReads = true;
    expect(
      await sessions().adopt(_server(), _signedIn()),
      _failed(AdoptFailure.storageUnavailable),
      reason: 'keystore',
    );
    store.failReads = false;
    expectNothingStored();

    if (!_isRoot) {
      Directory('${base.path}/locks').createSync();
      Process.runSync('chmod', ['555', '${base.path}/locks']);
      addTearDown(
        () => Process.runSync('chmod', ['755', '${base.path}/locks']),
      );
      expect(
        await sessions().adopt(_server(), _signedIn()),
        _failed(AdoptFailure.storageUnavailable),
        reason: 'lock directory',
      );
      Process.runSync('chmod', ['755', '${base.path}/locks']);
      expect(store.values, isEmpty);
    }
  });

  test(
    'adopt_rolls_back_a_first_sign_in_whose_record_cannot_be_saved',
    () async {
      holdAccountsFileLock();

      final result = await sessions(
        storageLock: const Duration(milliseconds: 100),
      ).adopt(_server(), _signedIn());

      expect(result, _failed(AdoptFailure.accountNotSaved));
      expect(store.values, isEmpty, reason: 'the new secret is deleted');
      expect(
        folderOf(_subject).existsSync(),
        isFalse,
        reason: 'its new folder',
      );
      expect(hooks.calls, isEmpty);
      expect(revoked, isEmpty);
    },
  );

  group('a failed repeat sign-in', () {
    Future<AccountSession> signedIn() async {
      final s = (await adoptOk(sessions(), refresh: 'refresh-PRIOR')).session;
      File('${folderOf(_subject).path}/cache.db').writeAsStringSync('cache');
      return s;
    }

    void expectPriorStateIntact(AccountSession prior, String record) {
      expect(secretOf(_subject), 'refresh-PRIOR');
      expect(accountsFile().readAsStringSync(), record);
      expect(
        File('${folderOf(_subject).path}/cache.db').readAsStringSync(),
        'cache',
      );
      expect(markerOf(_subject).existsSync(), isFalse);
      expect(hooks.calls, isEmpty, reason: 'no sign-out hook ran');
      expect(revoked, isEmpty);
    }

    test(
      'record_write_failure_keeps_secret_record_folder_and_session',
      () async {
        final prior = await signedIn();
        final record = accountsFile().readAsStringSync();
        holdAccountsFileLock();

        final result = await sessions(
          storageLock: const Duration(milliseconds: 100),
        ).adopt(_server(), _signedIn(refresh: 'refresh-NEW', sid: 'session-2'));

        expect(result, _failed(AdoptFailure.accountNotSaved));
        expectPriorStateIntact(prior, record);
        expect(await prior.tokens.refresh(), 'access-rotated');
        expect(refreshed, [
          'refresh-PRIOR',
        ], reason: 'the prior token still works');
      },
    );

    test('begin_failure_writes_no_secret_and_keeps_the_prior_state', () async {
      final prior = await signedIn();
      final record = accountsFile().readAsStringSync();
      // A directory where the journal marker belongs: writing it fails.
      markerOf(_subject).createSync();
      File(markerOf(_subject).path).deleteSync();
      Directory(markerOf(_subject).path).createSync();

      final result = await sessions().adopt(
        _server(),
        _signedIn(refresh: 'refresh-NEW'),
      );

      expect(result, _failed(AdoptFailure.storageUnavailable));
      Directory(markerOf(_subject).path).deleteSync();
      expectPriorStateIntact(prior, record);
    });

    test('another_accounts_failed_sign_in_never_touches_this_one', () async {
      await signedIn();
      final record = accountsFile().readAsStringSync();
      holdAccountsFileLock();

      final result = await sessions(
        storageLock: const Duration(milliseconds: 100),
      ).adopt(_server(), _signedIn(subject: _other, refresh: 'refresh-B'));

      expect(result, _failed(AdoptFailure.accountNotSaved));
      expect(secretOf(_subject), 'refresh-PRIOR');
      expect(secretOf(_other), '');
      expect(accountsFile().readAsStringSync(), record);
      expect(folderOf(_other).existsSync(), isFalse);
      expect(hooks.calls, isEmpty);
    });

    test('rollback_failure_is_inconsistent_and_keeps_everything', () async {
      await signedIn();
      final record = accountsFile().readAsStringSync();
      holdAccountsFileLock();
      store.failWriteOf = (value) => value == 'refresh-PRIOR';

      final result = await sessions(
        storageLock: const Duration(milliseconds: 100),
      ).adopt(_server(), _signedIn(refresh: 'refresh-NEW', sid: 'session-2'));

      expect(result, _failed(AdoptFailure.inconsistent));
      expect(markerOf(_subject).existsSync(), isTrue, reason: 'journal stays');
      expect(secretOf(_subject), 'refresh-NEW', reason: 'nothing cleaned up');
      expect(accountsFile().readAsStringSync(), record);
      expect(File('${folderOf(_subject).path}/cache.db').existsSync(), isTrue);
      expect(hooks.calls, isEmpty);
    });
  });

  group('after an unfinished sign-in', () {
    const endpoint = '$_origin/oauth/revoke';
    Server server() => _server(revocation: endpoint);

    /// A first sign-in, then a second one (session 2) whose rollback fails:
    /// the keystore may hold session 2's token while the record says 1.
    Future<void> interrupted() async {
      await adoptOk(
        sessions(),
        refresh: 'refresh-S1',
        sid: 'session-1',
        server: server(),
      );
      File('${folderOf(_subject).path}/cache.db').writeAsStringSync('cache');
      holdAccountsFileLock();
      store.failWriteOf = (value) => value == 'refresh-S1';
      final result = await sessions(
        storageLock: const Duration(milliseconds: 100),
      ).adopt(server(), _signedIn(refresh: 'refresh-S2', sid: 'session-2'));
      expect(result, _failed(AdoptFailure.inconsistent));
      expect(markerOf(_subject).existsSync(), isTrue);
      store.failWriteOf = null;
      File('${accountsFile().path}.lock').deleteSync();
    }

    Future<void> expectRetryIsSafe({
      required String refresh,
      required String sid,
    }) async {
      final s = sessions();
      final session = (await adoptOk(
        s,
        refresh: refresh,
        sid: sid,
        server: server(),
      )).session;
      await s.settled();

      expect(revoked, isEmpty, reason: 'the stored token may be this session');
      expect(markerOf(_subject).existsSync(), isFalse, reason: 'committed');
      expect(secretOf(_subject), refresh);
      expect(session.record.sessionId, sid);
      expect(await session.tokens.refresh(), 'access-rotated');
      expect(refreshed, [refresh]);
    }

    test('a_same_session_retry_revokes_nothing', () async {
      await interrupted();
      await expectRetryIsSafe(refresh: 'refresh-S2b', sid: 'session-2');
    });

    test('a_retry_from_another_session_revokes_nothing', () async {
      await interrupted();
      await expectRetryIsSafe(refresh: 'refresh-S3', sid: 'session-3');
    });

    test('a_clean_prior_state_with_another_session_revokes_once', () async {
      final s = sessions();
      await adoptOk(
        s,
        refresh: 'refresh-S1',
        sid: 'session-1',
        server: server(),
      );
      await adoptOk(
        s,
        refresh: 'refresh-S2',
        sid: 'session-2',
        server: server(),
      );
      await s.settled();

      expect(revoked, ['refresh-S1']);
    });

    test('failed_retries_keep_the_marker_and_revoke_nothing', () async {
      await interrupted();
      final record = accountsFile().readAsStringSync();
      holdAccountsFileLock();

      // Rolls back to what the keystore held when the retry began.
      var s = sessions(storageLock: const Duration(milliseconds: 100));
      final rolledBack = await s.adopt(
        server(),
        _signedIn(refresh: 'refresh-S2b', sid: 'session-2'),
      );
      expect(rolledBack, _failed(AdoptFailure.accountNotSaved));
      expect(markerOf(_subject).existsSync(), isTrue);
      expect(secretOf(_subject), 'refresh-S2');

      // A rollback that fails too.
      store.failWriteOf = (value) => value == 'refresh-S2';
      s = sessions(storageLock: const Duration(milliseconds: 100));
      final stuck = await s.adopt(
        server(),
        _signedIn(refresh: 'refresh-S2c', sid: 'session-2'),
      );
      await s.settled();
      expect(stuck, _failed(AdoptFailure.inconsistent));
      expect(markerOf(_subject).existsSync(), isTrue);
      expect(secretOf(_subject), 'refresh-S2c', reason: 'nothing deleted');

      expect(revoked, isEmpty);
      expect(accountsFile().readAsStringSync(), record);
      expect(File('${folderOf(_subject).path}/cache.db').existsSync(), isTrue);
      expect(hooks.calls, isEmpty);
    });
  });

  test(
    'a_marker_that_cannot_be_removed_after_the_commit_is_reported',
    () async {
      store.afterWrite = (value) async {
        // Turns the journal into something deleting it fails on.
        final marker = markerOf(_subject);
        if (marker.existsSync()) {
          marker.deleteSync();
          Directory(marker.path).createSync();
        }
      };

      final result = await sessions().adopt(_server(), _signedIn());

      expect(result, isA<SessionAdopted>());
      expect((result as SessionAdopted).pendingMarkerLeft, isTrue);
      expect(secretOf(_subject), _refresh, reason: 'the sign-in committed');
      expect(
        await FileAccountStorage(accountsFile()).load(),
        hasLength(1),
        reason: 'the record is durable',
      );
      expect(
        FileSystemEntity.typeSync(markerOf(_subject).path),
        isNot(FileSystemEntityType.notFound),
        reason: 'left for the next sign-in to clear',
      );
    },
  );

  test('overlapping_adopts_keep_the_later_winner', () async {
    final loserWritten = Completer<void>();
    final openGate = Completer<void>();
    store.afterWrite = (value) async {
      if (value == 'refresh-LOSER') {
        loserWritten.complete();
        await openGate.future;
      }
    };
    final lock = holdAccountsFileLock();
    final s = sessions(storageLock: const Duration(milliseconds: 100));

    final loser = s.adopt(_server(), _signedIn(refresh: 'refresh-LOSER'));
    await loserWritten.future;
    final winner = s.adopt(
      _server(),
      _signedIn(refresh: 'refresh-WINNER', sid: 'session-2'),
    );
    await Future<void>.delayed(const Duration(milliseconds: 100));
    openGate.complete();

    expect(await loser, _failed(AdoptFailure.accountNotSaved));
    lock.deleteSync();
    expect(await winner, isA<SessionAdopted>());

    expect(secretOf(_subject), 'refresh-WINNER');
    final records = await FileAccountStorage(accountsFile()).load();
    expect(records.single.sessionId, 'session-2');
    expect(markerOf(_subject).existsSync(), isFalse);
  });

  test('a_refresh_racing_a_failed_adopt_never_sends_the_new_token', () async {
    final prior = (await adoptOk(sessions(), refresh: 'refresh-PRIOR')).session;
    final written = Completer<void>();
    final openGate = Completer<void>();
    store.afterWrite = (value) async {
      if (value == 'refresh-NEW') {
        written.complete();
        await openGate.future;
      }
    };
    holdAccountsFileLock();

    final adopting = sessions(storageLock: const Duration(milliseconds: 100))
        .adopt(_server(), _signedIn(refresh: 'refresh-NEW', sid: 'session-2'));
    await written.future;
    final refreshing = prior.tokens.refresh();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(
      refreshed,
      isEmpty,
      reason: 'the refresh waits for the account lock',
    );
    openGate.complete();

    expect(await adopting, _failed(AdoptFailure.accountNotSaved));
    expect(await refreshing, 'access-rotated');
    expect(refreshed, ['refresh-PRIOR']);
    expect(refreshed, isNot(contains('refresh-NEW')));
  });

  group('revoking the replaced token', () {
    const endpoint = '$_origin/oauth/revoke';

    Future<void> repeatSignIn({
      String? revocation = endpoint,
      String firstSid = 'session-1',
      String secondSid = 'session-2',
    }) async {
      final s = sessions();
      await adoptOk(
        s,
        refresh: 'refresh-PRIOR',
        sid: firstSid,
        server: _server(revocation: revocation),
      );
      await adoptOk(
        s,
        refresh: 'refresh-NEW',
        sid: secondSid,
        server: _server(revocation: revocation),
      );
      await s.settled();
    }

    test('revokes_after_durable_success_with_a_different_session', () async {
      await repeatSignIn();

      expect(revoked, ['refresh-PRIOR']);
      expect(secretOf(_subject), 'refresh-NEW');
    });

    test('does_not_revoke_the_same_session', () async {
      await repeatSignIn(secondSid: 'session-1');
      expect(revoked, isEmpty);
    });

    test('does_not_revoke_when_the_prior_session_is_unknown', () async {
      await repeatSignIn(firstSid: '');
      expect(revoked, isEmpty);
    });

    test('does_not_revoke_at_an_endpoint_on_another_origin', () async {
      await repeatSignIn(revocation: 'https://evil.example.test/oauth/revoke');
      expect(revoked, isEmpty);
    });

    test('does_not_revoke_without_an_advertised_endpoint', () async {
      await repeatSignIn(revocation: null);
      expect(revoked, isEmpty);
    });

    test('does_not_revoke_when_the_adopt_fails', () async {
      final s = sessions(storageLock: const Duration(milliseconds: 100));
      await adoptOk(
        s,
        refresh: 'refresh-PRIOR',
        server: _server(revocation: endpoint),
      );
      holdAccountsFileLock();

      final result = await s.adopt(
        _server(revocation: endpoint),
        _signedIn(refresh: 'refresh-NEW', sid: 'session-2'),
      );
      await s.settled();

      expect(result, isA<AdoptFailed>());
      expect(revoked, isEmpty);
    });
  });

  test('no_secret_reaches_records_logs_or_errors', () async {
    final logs = <String>[];
    final texts = <String>[];
    await runZoned(
      () async {
        final s = sessions(storageLock: const Duration(milliseconds: 100));
        // success
        final ok = await s.adopt(_server(), _signedIn());
        texts.add('$ok ${(ok as SessionAdopted).session.record}');
        // rollback
        final lock = holdAccountsFileLock();
        final failed = await s.adopt(
          _server(),
          _signedIn(refresh: 'refresh-SECRET-2', sid: 'session-2'),
        );
        texts.add('$failed');
        // rollback failure, which leaves the marker behind
        store.failWriteOf = (value) => value == _refresh;
        final stuck = await s.adopt(
          _server(),
          _signedIn(refresh: 'refresh-SECRET-3', sid: 'session-3'),
        );
        texts.add('$stuck');
        lock.deleteSync();
        for (final line in texts) {
          Zone.current.print(line);
        }
      },
      zoneSpecification: ZoneSpecification(
        print: (self, parent, zone, line) => logs.add(line),
      ),
    );

    expect(markerOf(_subject).existsSync(), isTrue);
    final everything = [...everythingOnDisk(), ...logs, ...texts].join('\n');
    for (final secret in [
      _refresh,
      'refresh-SECRET-2',
      'refresh-SECRET-3',
      _access,
    ]) {
      expect(everything, isNot(contains(secret)));
    }
  });

  group('restore', () {
    const short = Duration(milliseconds: 100);

    Future<AccountRecord> signedIn({
      String subject = _subject,
      String refresh = _refresh,
      String sid = 'session-1',
    }) async {
      final record = (await adoptOk(
        sessions(),
        subject: subject,
        refresh: refresh,
        sid: sid,
      )).session.record;
      File('${folderOf(subject).path}/cache.db').writeAsStringSync('cache');
      return record;
    }

    /// Every file under the base, and what the keystore holds.
    Map<String, String> snapshot() => {
      for (final e in base.listSync(recursive: true))
        if (e is File) e.path: e.readAsStringSync(),
      for (final e in store.values.entries) 'secret:${e.key}': e.value,
    };

    Future<RestoreResult> restore({
      Duration lock = short,
      Duration storageLock = const Duration(seconds: 5),
      List<Server>? servers,
    }) => sessions(
      restoreLock: lock,
      storageLock: storageLock,
    ).restore(servers ?? [_server()]);

    void expectNothingDeleted(Map<String, String> before) {
      expect(store.deletes, isEmpty);
      expect(snapshot(), before);
    }

    test('restore_returns_a_usable_session_and_changes_nothing', () async {
      final record = await signedIn();
      final before = snapshot();

      final result = await restore();

      expect(result.storage, RestoreStorage.ok);
      expect(result.signedOut, isEmpty);
      expect(result.unavailable, isEmpty);
      final session = result.sessions.single;
      expect(session.record.accountKey, record.accountKey);
      expect(session.record.sessionId, 'session-1');
      expect(await session.tokens.refresh(), 'access-rotated');
      expect(refreshed, [_refresh]);
      expect(before.keys.where((k) => k.endsWith('.lock')), isEmpty);
    });

    test('restore_account_rechecks_only_the_requested_saved_account', () async {
      final record = await signedIn();
      await signedIn(
        subject: _other,
        refresh: 'refresh-OTHER',
        sid: 'session-other',
      );

      final result = await sessions().restoreAccount(record.accountKey, [
        _server(),
      ]);

      expect(result.storage, RestoreStorage.ok);
      expect(result.sessions.single.record.accountKey, record.accountKey);
      expect(result.signedOut, isEmpty);
      expect(result.unavailable, isEmpty);
    });

    test(
      'restore_account_reports_accounts_file_busy_on_fresh_reread',
      () async {
        final record = await signedIn();
        File? held;
        store.beforeRead = (key) async {
          if (key == refreshTokenKey(record.accountKey)) {
            held = holdAccountsFileLock();
          }
        };

        final result = await sessions(storageLock: short)
            .restoreAccount(record.accountKey, [_server()]);

        expect(result.storage, RestoreStorage.busy);
        expect(result.sessions, isEmpty);
        expect(result.signedOut, isEmpty);
        expect(result.unavailable, isEmpty);
        expect(held, isNotNull);
        held!.deleteSync();
        store.beforeRead = null;
        expect(
          (await sessions().restoreAccount(record.accountKey, [
            _server(),
          ])).sessions,
          hasLength(1),
        );

        store.beforeRead = (key) async {
          if (key == refreshTokenKey(record.accountKey)) {
            held = holdAccountsFileLock();
          }
        };
        final broad = await restore(storageLock: short);
        expect(broad.storage, RestoreStorage.ok);
        expect(broad.sessions, isEmpty);
        expect(
          broad.unavailable.single.reason,
          UnavailableReason.storageUnavailable,
        );
        held!.deleteSync();
        store.beforeRead = null;
      },
    );

    test(
      'restore_account_keeps_account_lock_as_per_account_unavailable',
      () async {
        final record = await signedIn();
        final lock = await LockFile.acquire(
          File('${base.path}/locks/${_lockName(record.accountKey)}.lock'),
          timeout: short,
        );
        try {
          final result = await sessions(restoreLock: short)
              .restoreAccount(record.accountKey, [_server()]);

          expect(result.storage, RestoreStorage.ok);
          expect(result.sessions, isEmpty);
          expect(
            result.unavailable.single.reason,
            UnavailableReason.accountLocked,
          );
        } finally {
          await lock.release();
        }
      },
    );

    test(
      'a_missing_secret_is_signed_out_and_keeps_record_and_folder',
      () async {
        final record = await signedIn();
        store.values.clear();
        final before = snapshot();

        for (var restart = 0; restart < 2; restart++) {
          final result = await restore();

          expect(result.sessions, isEmpty);
          expect(result.signedOut.single.accountKey, record.accountKey);
          expect(result.unavailable, isEmpty);
          expectNothingDeleted(before);
        }
        expect(folderOf(_subject).existsSync(), isTrue);
      },
    );

    test('a_keystore_read_failure_is_typed_and_deletes_nothing', () async {
      await signedIn();
      final before = snapshot();
      store.failReads = true;

      final result = await restore();

      expect(result.sessions, isEmpty);
      expect(result.signedOut, isEmpty);
      expect(
        result.unavailable.single.reason,
        UnavailableReason.keystoreUnavailable,
      );
      expectNothingDeleted(before);

      store.failReads = false;
      expect((await restore()).sessions, hasLength(1));
    });

    group('a server that does not match the account', () {
      Future<void> expectUnavailable(
        Server server,
        UnavailableReason reason,
      ) async {
        await signedIn();
        final before = snapshot();
        store.reads.clear();

        final result = await restore(servers: [server]);

        expect(result.sessions, isEmpty);
        expect(result.signedOut, isEmpty);
        expect(result.unavailable.single.reason, reason);
        expect(store.reads, isEmpty, reason: 'no credential was read');
        expectNothingDeleted(before);
      }

      test('invalid_issuer_reads_no_secret_and_deletes_nothing', () async {
        await expectUnavailable(
          _server(issuer: 'https://evil.example.test'),
          UnavailableReason.issuerMismatch,
        );
      });

      test(
        'invalid_token_endpoint_reads_no_secret_and_deletes_nothing',
        () async {
          await expectUnavailable(
            _server(tokenEndpoint: 'https://evil.example.test/oauth/token'),
            UnavailableReason.endpointMismatch,
          );
        },
      );

      test('an_unconfigured_server_is_unavailable_not_forgotten', () async {
        await expectUnavailable(
          Server(
            origin: Uri.parse(_origin),
            info: ServerInfo(name: 'Home', version: '1.0.0', modules: const {}),
          ),
          UnavailableReason.serverNotConfigured,
        );
      });
    });

    test('a_corrupt_accounts_file_then_a_restart_deletes_nothing', () async {
      await signedIn();
      accountsFile().writeAsStringSync('{{{ not json');
      final before = Map.of(store.values);

      for (var restart = 0; restart < 2; restart++) {
        final result = await restore();

        expect(result.storage, RestoreStorage.ok);
        expect(result.sessions, isEmpty);
        expect(result.signedOut, isEmpty);
      }

      expect(store.deletes, isEmpty);
      expect(store.values, before, reason: 'the secret is kept');
      expect(folderOf(_subject).existsSync(), isTrue);
      expect(File('${folderOf(_subject).path}/cache.db').existsSync(), isTrue);
      final aside = base.listSync().whereType<File>().where(
        (f) => f.path.contains('accounts.json.corrupt-'),
      );
      expect(aside.single.readAsStringSync(), '{{{ not json');
    });

    test('a_partly_unreadable_accounts_file_restores_the_rest', () async {
      await signedIn();
      final file = accountsFile();
      final stored =
          jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
      (stored['accounts'] as List<Object?>).add({'from': 'a newer version'});
      file.writeAsStringSync(jsonEncode(stored));
      final before = snapshot();

      for (var restart = 0; restart < 2; restart++) {
        final result = await restore();

        expect(result.sessions, hasLength(1));
        expect(result.unreadableEntries, 1);
      }

      expectNothingDeleted(before);
    });

    test('an_unreadable_accounts_file_is_typed_and_deletes_nothing', () async {
      await signedIn();
      holdAccountsFileLock();
      final before = snapshot();

      final result = await restore(storageLock: short);

      expect(result.storage, RestoreStorage.busy);
      expect(result.sessions, isEmpty);
      expect(store.deletes, isEmpty);
      expect(snapshot(), before);
    });

    group('against a sign-in or a refresh in progress', () {
      Future<void> waitFor(bool Function() condition) async {
        for (var i = 0; i < 200 && !condition(); i++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
        }
        expect(condition(), isTrue);
      }

      test('restore_waits_for_a_sign_in_and_sees_it_whole', () async {
        await signedIn(refresh: 'refresh-PRIOR');
        final written = Completer<void>();
        final release = Completer<void>();
        store.afterWrite = (value) async {
          if (value == 'refresh-NEW') {
            written.complete();
            await release.future;
          }
        };
        final adopting = sessions().adopt(
          _server(),
          _signedIn(refresh: 'refresh-NEW', sid: 'session-2'),
        );
        await written.future;
        store.reads.clear();
        var done = false;
        final restoring = restore(lock: const Duration(seconds: 5))
            .whenComplete(() => done = true);

        await Future<void>.delayed(const Duration(milliseconds: 300));
        expect(done, isFalse, reason: 'it waits for the account lock');
        expect(store.reads, isEmpty, reason: 'no credential read meanwhile');
        release.complete();
        await adopting;
        final result = await restoring;

        final session = result.sessions.single;
        expect(session.record.sessionId, 'session-2', reason: 'new record');
        expect(secretOf(_subject), 'refresh-NEW', reason: 'new token');
        expect(store.deletes, isEmpty);
      });

      test(
        'restore_waits_for_a_rolled_back_sign_in_and_sees_the_prior',
        () async {
          await signedIn(refresh: 'refresh-PRIOR');
          final written = Completer<void>();
          final release = Completer<void>();
          store.afterWrite = (value) async {
            if (value == 'refresh-NEW') {
              written.complete();
              await release.future;
            }
          };
          final adopting = sessions(storageLock: short).adopt(
            _server(),
            _signedIn(refresh: 'refresh-NEW', sid: 'session-2'),
          );
          await written.future;
          final restoring = restore(lock: const Duration(seconds: 5));
          await Future<void>.delayed(const Duration(milliseconds: 200));
          final fileLock = holdAccountsFileLock();
          release.complete();

          expect(await adopting, _failed(AdoptFailure.accountNotSaved));
          fileLock.deleteSync();
          final result = await restoring;

          final session = result.sessions.single;
          expect(session.record.sessionId, 'session-1');
          expect(secretOf(_subject), 'refresh-PRIOR', reason: 'never the new');
          expect(await session.tokens.refresh(), 'access-rotated');
          expect(refreshed, ['refresh-PRIOR']);
          expect(store.deletes, isEmpty);
        },
      );

      test('restore_waits_for_a_refresh_and_keeps_its_rotation', () async {
        final first = (await adoptOk(sessions())).session;
        tokenGate = Completer<void>();
        final refreshing = first.tokens.refresh();
        await waitFor(() => refreshed.isNotEmpty);
        var done = false;
        final restoring = restore(lock: const Duration(seconds: 5))
            .whenComplete(() => done = true);

        await Future<void>.delayed(const Duration(milliseconds: 300));
        expect(done, isFalse);
        tokenGate!.complete();
        await refreshing;
        final result = await restoring;

        expect(result.sessions, hasLength(1));
        expect(secretOf(_subject), 'refresh-rotated-1', reason: 'the winner');
        expect(store.deletes, isEmpty);
      });
    });

    group('a sign-in that did not finish', () {
      test(
        'a_crash_between_token_and_record_is_pending_and_untouched',
        () async {
          await signedIn(refresh: 'refresh-PRIOR');
          // The process died after writing the new token, before the record.
          store.values[refreshTokenKey(keyOf(_subject))] = 'refresh-N';
          markerOf(_subject).writeAsStringSync('{"account_key":"x"}');
          final before = snapshot();
          store.reads.clear();

          for (var restart = 0; restart < 2; restart++) {
            final result = await restore();

            expect(result.sessions, isEmpty);
            expect(result.signedOut, isEmpty);
            expect(
              result.unavailable.single.reason,
              UnavailableReason.pendingAdopt,
            );
          }

          expect(store.reads, isEmpty, reason: 'the secret was never read');
          expectNothingDeleted(before);

          await adoptOk(sessions(), refresh: 'refresh-AFTER', sid: 'session-2');
          expect(markerOf(_subject).existsSync(), isFalse);
          expect((await restore()).sessions, hasLength(1));
        },
      );

      test('a_rollback_failure_is_pending_after_a_restart', () async {
        await signedIn(refresh: 'refresh-PRIOR');
        holdAccountsFileLock();
        store.failWriteOf = (value) => value == 'refresh-PRIOR';
        final stuck = await sessions(
          storageLock: short,
        ).adopt(_server(), _signedIn(refresh: 'refresh-NEW', sid: 'session-2'));
        expect(stuck, _failed(AdoptFailure.inconsistent));
        File('${accountsFile().path}.lock').deleteSync();
        store.failWriteOf = null;
        final before = snapshot();
        store.reads.clear();

        final result = await restore();

        expect(
          result.unavailable.single.reason,
          UnavailableReason.pendingAdopt,
        );
        expect(result.sessions, isEmpty);
        expect(store.reads, isEmpty);
        expectNothingDeleted(before);
      });
    });

    group('a lock that may be live', () {
      String lockPath() =>
          '${base.path}/locks/${_lockName(keyOf(_subject))}.lock';

      Future<Process> holdInAnotherProcess(String path) async {
        final holder = await Process.start(Platform.resolvedExecutable, [
          'test/support/lock_holder.dart',
          path,
        ]);
        await holder.stdout
            .transform(utf8.decoder)
            .firstWhere((text) => text.contains('held'));
        return holder;
      }

      test(
        'another_process_holding_the_account_lock_is_never_cleared',
        () async {
          await signedIn();
          final holder = await holdInAnotherProcess(lockPath());
          addTearDown(() => holder.kill(ProcessSignal.sigkill));
          final lockBefore = File(lockPath()).readAsStringSync();
          final before = snapshot();
          store.reads.clear();

          final result = await restore();

          expect(
            result.unavailable.single.reason,
            UnavailableReason.accountLocked,
          );
          expect(File(lockPath()).readAsStringSync(), lockBefore);
          expect(store.reads, isEmpty, reason: 'no credential use without it');
          expect(store.deletes, isEmpty);
          expect(
            {
              for (final e in snapshot().entries)
                if (!e.key.contains('/locks/')) e.key: e.value,
            },
            {
              for (final e in before.entries)
                if (!e.key.contains('/locks/')) e.key: e.value,
            },
          );
        },
      );

      test(
        'a_killed_process_lock_is_recovered_and_the_account_restores',
        () async {
          await signedIn();
          final holder = await holdInAnotherProcess(lockPath());
          holder.kill(ProcessSignal.sigkill);
          await holder.exitCode;
          expect(File(lockPath()).existsSync(), isTrue);

          final result = await restore();

          expect(result.sessions, hasLength(1));
          expect(store.deletes, isEmpty);
        },
      );

      test('a_lock_held_in_this_process_is_never_cleared', () async {
        await signedIn();
        final held = await LockFile.acquire(
          File(lockPath()),
          timeout: const Duration(seconds: 1),
        );
        final lockBefore = File(lockPath()).readAsStringSync();
        store.reads.clear();

        final result = await restore();

        expect(
          result.unavailable.single.reason,
          UnavailableReason.accountLocked,
        );
        expect(File(lockPath()).readAsStringSync(), lockBefore);
        expect(store.reads, isEmpty);
        await held.release();
        expect((await restore()).sessions, hasLength(1));
      });

      test(
        'the_accounts_file_lock_of_another_process_is_never_cleared',
        () async {
          await signedIn();
          final path = '${accountsFile().path}.lock';
          final holder = await holdInAnotherProcess(path);
          addTearDown(() => holder.kill(ProcessSignal.sigkill));
          final lockBefore = File(path).readAsStringSync();

          final result = await restore(storageLock: short);

          expect(result.storage, RestoreStorage.busy);
          expect(File(path).readAsStringSync(), lockBefore);
          expect(store.deletes, isEmpty);
        },
      );
    });

    test('no_secret_reaches_restore_results_files_or_logs', () async {
      final logs = <String>[];
      final texts = <String>[];
      await runZoned(
        () async {
          await signedIn(refresh: 'refresh-SECRET-A');
          // crash path: a pending marker with an unfinished token
          await signedIn(
            subject: _other,
            refresh: 'refresh-SECRET-B',
            sid: 'session-b',
          );
          store.values[refreshTokenKey(keyOf(_other))] = 'refresh-SECRET-N';
          markerOf(_other).writeAsStringSync('{"account_key":"x"}');
          for (final result in [
            await restore(),
            await restore(servers: [_server(issuer: 'https://evil.test')]),
          ]) {
            for (final session in result.sessions) {
              texts.add('${session.record} ${session.tokens.accessToken}');
            }
            texts.addAll([
              for (final record in result.signedOut) '$record',
              for (final account in result.unavailable) '$account',
              '${result.storage} ${result.unreadableEntries}',
            ]);
          }
          store.failReads = true;
          texts.add('${(await restore()).unavailable}');
          for (final line in texts) {
            Zone.current.print(line);
          }
        },
        zoneSpecification: ZoneSpecification(
          print: (self, parent, zone, line) => logs.add(line),
        ),
      );

      final everything = [...everythingOnDisk(), ...logs, ...texts].join('\n');
      for (final secret in [
        'refresh-SECRET-A',
        'refresh-SECRET-B',
        'refresh-SECRET-N',
        _access,
      ]) {
        expect(everything, isNot(contains(secret)));
      }
    });
  });

  group('sign out', () {
    Directory cacheOf(String subject) =>
        Directory('${folderOf(subject).path}/session-cache');
    Directory durableOf(String subject) =>
        Directory('${folderOf(subject).path}/durable');

    /// Gives [subject]'s folder the files sign-out must keep and drop.
    void seed(String subject) {
      cacheOf(subject).createSync(recursive: true);
      File('${cacheOf(subject).path}/thumbs/t1')
        ..createSync(recursive: true)
        ..writeAsStringSync('cached thumbnail');
      durableOf(subject).createSync(recursive: true);
      File('${durableOf(subject).path}/ledger.db')
          .writeAsStringSync('ledger of $subject');
      File('${folderOf(subject).path}/unrelated.txt')
          .writeAsStringSync('not ours $subject');
    }

    Map<String, String> keptOf(String subject) => {
      for (final e in folderOf(subject).listSync(recursive: true))
        if (e is File && !e.path.contains('/session-cache/'))
          e.path: e.readAsStringSync(),
    };

    Server noRevocation() => _server();
    Server revocable() => _server(revocation: '$_origin/oauth/revoke');

    test(
      'sign_out_removes_only_that_accounts_secret_record_and_cache',
      () async {
        final s = sessions();
        final a = (await adoptOk(s, server: revocable())).session;
        final b = (await adoptOk(
          s,
          subject: _other,
          refresh: 'refresh-SECRET-B',
          sid: 'session-b',
          server: revocable(),
        )).session;
        seed(_subject);
        seed(_other);
        final keptA = keptOf(_subject);
        final keptB = keptOf(_other);
        final cacheB = cacheOf(_other).listSync(recursive: true).length;

        final outcome = await s.signOut(a);

        expect(outcome, isA<AccountSignedOut>());
        expect((outcome as AccountSignedOut).revoked, isTrue);
        expect(revoked, [_refresh], reason: 'only this account is revoked');
        expect(secretOf(_subject), '');
        expect(secretOf(_other), 'refresh-SECRET-B');
        expect(cacheOf(_subject).existsSync(), isFalse);
        expect(cacheOf(_other).listSync(recursive: true), hasLength(cacheB));
        expect(keptOf(_subject), keptA, reason: 'durable and unknown files');
        expect(keptOf(_other), keptB);
        final restored = await sessions().restore([revocable()]);
        expect(restored.sessions.map((e) => e.record.accountId), [_other]);
        expect(restored.signedOut, isEmpty);
        expect(hooks.calls, ['webview', 'backup'], reason: 'once');
        expect(await b.tokens.refresh(), isNotNull, reason: 'B still works');
      },
    );

    test(
      'sign_out_leaves_durable_and_unrelated_files_byte_identical',
      () async {
        final s = sessions();
        final a = (await adoptOk(s)).session;
        seed(_subject);
        final before = <String, List<int>>{
          for (final e in folderOf(_subject).listSync(recursive: true))
            if (e is File && !e.path.contains('/session-cache/'))
              e.path: e.readAsBytesSync(),
        };

        await s.signOut(a);

        expect(folderOf(_subject).existsSync(), isTrue);
        expect(durableOf(_subject).existsSync(), isTrue);
        final after = <String, List<int>>{
          for (final e in folderOf(_subject).listSync(recursive: true))
            if (e is File) e.path: e.readAsBytesSync(),
        };
        expect(after, before);
      },
    );

    test('sign_out_revokes_only_at_the_servers_own_endpoint', () async {
      for (final endpoint in [null, 'https://evil.example.test/oauth/revoke']) {
        store.values.clear();
        revoked.clear();
        final server = _server(revocation: endpoint);
        final s = sessions();
        final session = (await adoptOk(s, server: server)).session;

        final outcome = await s.signOut(session);

        expect(outcome, isA<AccountSignedOut>(), reason: '$endpoint');
        expect((outcome as AccountSignedOut).revoked, isFalse);
        expect(revoked, isEmpty, reason: 'no trusted endpoint: $endpoint');
        expect(secretOf(_subject), '', reason: 'still signed out locally');
      }
    });

    test('sign_out_blocked_by_the_account_lock_changes_nothing', () async {
      final s = sessions(signOutLock: const Duration(milliseconds: 150));
      final a = (await adoptOk(s, server: revocable())).session;
      seed(_subject);
      final snapshotBefore = [
        for (final e in base.listSync(recursive: true))
          if (e is File) '${e.path}=${e.readAsStringSync()}',
      ]..sort();
      File('${base.path}/locks/${_lockName(keyOf(_subject))}.lock')
          .writeAsStringSync('another task');

      final outcome = await s.signOut(a);

      expect(
        outcome,
        isA<AccountSignOutBlocked>().having(
          (o) => o.reason,
          'reason',
          SignOutBlock.accountLocked,
        ),
      );
      expect(secretOf(_subject), _refresh);
      expect(revoked, isEmpty);
      expect(hooks.calls, isEmpty);
      expect(cacheOf(_subject).existsSync(), isTrue);
      final snapshotAfter = [
        for (final e in base.listSync(recursive: true))
          if (e is File &&
              !e.path.endsWith('${_lockName(keyOf(_subject))}.lock'))
            '${e.path}=${e.readAsStringSync()}',
      ]..sort();
      expect(snapshotAfter, snapshotBefore);
      File('${base.path}/locks/${_lockName(keyOf(_subject))}.lock')
          .deleteSync();
      expect((await sessions().restore([revocable()])).sessions, hasLength(1));
    });

    test(
      'sign_out_with_an_unprovable_lock_is_blocked_and_changes_nothing',
      () async {
        final s = sessions();
        final a = (await adoptOk(s)).session;
        seed(_subject);
        Directory('${base.path}/locks').deleteSync(recursive: true);
        File('${base.path}/locks').writeAsStringSync('not a directory');

        final outcome = await s.signOut(a);

        expect(
          outcome,
          isA<AccountSignOutBlocked>().having(
            (o) => o.reason,
            'reason',
            SignOutBlock.lockUnavailable,
          ),
        );
        expect(secretOf(_subject), _refresh);
        expect(cacheOf(_subject).existsSync(), isTrue);
        expect(durableOf(_subject).existsSync(), isTrue);
        expect(accountsFile().readAsStringSync(), contains(_subject));
        expect(hooks.calls, isEmpty);
      },
    );

    test(
      'sign_out_that_cannot_delete_the_secret_is_partial_and_keeps_all',
      () async {
        final s = sessions();
        final a = (await adoptOk(s)).session;
        seed(_subject);
        store.failDeletes = true;

        final outcome = await s.signOut(a);

        expect(
          outcome,
          isA<AccountSignOutPartial>().having(
            (o) => o.leftover,
            'leftover',
            SignOutLeftover.secret,
          ),
        );
        expect(accountsFile().readAsStringSync(), contains(_subject));
        expect(cacheOf(_subject).existsSync(), isTrue);
        expect(durableOf(_subject).existsSync(), isTrue);
        expect(hooks.calls, isEmpty);
      },
    );

    test('sign_out_that_cannot_remove_the_record_is_partial_and_restores_signed_out', () async {
      final s = sessions(storageLock: const Duration(milliseconds: 150));
      final a = (await adoptOk(s)).session;
      seed(_subject);
      final kept = keptOf(_subject);
      holdAccountsFileLock();

      final outcome = await s.signOut(a);

      expect(
        outcome,
        isA<AccountSignOutPartial>().having(
          (o) => o.leftover,
          'leftover',
          SignOutLeftover.record,
        ),
      );
      expect(secretOf(_subject), '', reason: 'the secret is gone');
      expect(cacheOf(_subject).existsSync(), isTrue, reason: 'no fallback');
      expect(keptOf(_subject), kept);
      File('${accountsFile().path}.lock').deleteSync();
      final restored = await sessions().restore([noRevocation()]);
      expect(restored.sessions, isEmpty);
      expect(restored.signedOut.map((r) => r.accountId), [_subject]);
    });

    test(
      'sign_out_that_cannot_delete_the_cache_is_partial_and_keeps_durable',
      () async {
        final tried = <String>[];
        final s = sessions(
          deleteTree: (directory) async {
            tried.add(directory.path);
            throw const FileSystemException('cannot delete');
          },
        );
        final a = (await adoptOk(s)).session;
        seed(_subject);
        final kept = keptOf(_subject);

        final outcome = await s.signOut(a);

        expect(
          outcome,
          isA<AccountSignOutPartial>().having(
            (o) => o.leftover,
            'leftover',
            SignOutLeftover.cache,
          ),
        );
        expect(tried, [cacheOf(_subject).path], reason: 'only the cache');
        expect(secretOf(_subject), '');
        expect(accountsFile().readAsStringSync(), isNot(contains(_subject)));
        expect(keptOf(_subject), kept);
        expect(hooks.calls, ['webview', 'backup'], reason: 'still signed out');
      },
    );

    test(
      'adopt_during_sign_out_waits_and_its_state_survives_the_tail',
      () async {
        final s = sessions();
        final a = (await adoptOk(s)).session;
        seed(_subject);
        final reached = Completer<void>();
        final gate = Completer<void>();
        store.beforeDelete = () async {
          reached.complete();
          await gate.future;
        };

        final signingOut = s.signOut(a);
        await reached.future;

        final tooSoon = await sessions(lock: const Duration(milliseconds: 150))
            .adopt(_server(), _signedIn(refresh: 'refresh-NEW'));
        expect(tooSoon, _failed(AdoptFailure.accountLocked));
        expect(
          secretOf(_subject),
          _refresh,
          reason: 'sign-out has not run yet',
        );

        store.beforeDelete = null;
        final waiting = sessions().adopt(
          _server(),
          _signedIn(refresh: 'refresh-NEW'),
        );
        gate.complete();
        expect(await signingOut, isA<AccountSignedOut>());
        final adopted = await waiting;

        expect(adopted, isA<SessionAdopted>());
        expect(secretOf(_subject), 'refresh-NEW');
        File('${cacheOf(_subject).path}/fresh')
          ..createSync(recursive: true)
          ..writeAsStringSync('new session');
        final restored = await sessions().restore([noRevocation()]);
        expect(restored.sessions.map((e) => e.record.accountId), [_subject]);
        expect(File('${cacheOf(_subject).path}/fresh').existsSync(), isTrue);
        expect(durableOf(_subject).existsSync(), isTrue);
      },
    );

    test('adopt_during_the_record_cleanup_is_refused_until_it_ends', () async {
      final s = sessions();
      final a = (await adoptOk(s)).session;
      seed(_subject);
      final busy = holdAccountsFileLock();

      final signingOut = s.signOut(a);
      await Future<void>.delayed(const Duration(milliseconds: 400));
      final tooSoon = await sessions(
        lock: const Duration(milliseconds: 150),
        storageLock: const Duration(milliseconds: 150),
      ).adopt(_server(), _signedIn(refresh: 'refresh-NEW'));
      busy.deleteSync();

      expect(tooSoon, _failed(AdoptFailure.accountLocked));
      expect(await signingOut, isA<AccountSignedOut>());
      expect(secretOf(_subject), '', reason: 'the refused sign-in stored none');
      expect(cacheOf(_subject).existsSync(), isFalse);
    });

    test('a_hook_that_throws_does_not_change_the_outcome', () async {
      for (final failure in <Object>[StateError('boom'), Exception('boom')]) {
        store.values.clear();
        hooks.calls.clear();
        hooks.failFirstWith = failure;
        final s = sessions();
        final a = (await adoptOk(s)).session;
        seed(_subject);

        final outcome = await s.signOut(a);

        expect(outcome, isA<AccountSignedOut>(), reason: '$failure');
        expect(secretOf(_subject), '');
        expect(cacheOf(_subject).existsSync(), isFalse);
        expect(accountsFile().readAsStringSync(), isNot(contains(_subject)));
        expect(durableOf(_subject).existsSync(), isTrue);
        expect(hooks.calls, ['webview', 'backup'], reason: 'the other ran');
      }
    });

    test('adopt_during_the_hooks_is_refused_and_its_work_survives', () async {
      final s = sessions();
      final a = (await adoptOk(s)).session;
      seed(_subject);
      final reached = Completer<void>();
      final gate = Completer<void>();
      hooks.beforeSecond = () async {
        reached.complete();
        await gate.future;
      };

      final signingOut = s.signOut(a);
      await reached.future;
      final tooSoon = await sessions(lock: const Duration(milliseconds: 150))
          .adopt(_server(), _signedIn(refresh: 'refresh-NEW'));
      expect(tooSoon, _failed(AdoptFailure.accountLocked));
      expect(secretOf(_subject), '', reason: 'no new secret was stored');

      hooks.beforeSecond = null;
      final waiting = sessions().adopt(
        _server(),
        _signedIn(refresh: 'refresh-NEW'),
      );
      gate.complete();
      expect(await signingOut, isA<AccountSignedOut>());
      final adoptedAt = hooks.calls.length;
      expect(await waiting, isA<SessionAdopted>());

      expect(hooks.calls, ['webview', 'backup'], reason: 'before the adopt');
      expect(adoptedAt, 2);
      expect(secretOf(_subject), 'refresh-NEW');
      expect(accountsFile().readAsStringSync(), contains(_subject));
    });

    test(
      'sign_out_runs_only_that_accounts_hooks_and_keeps_the_other',
      () async {
        final s = sessions();
        final a = (await adoptOk(s)).session;
        await adoptOk(
          s,
          subject: _other,
          refresh: 'refresh-SECRET-B',
          sid: 'session-b',
        );
        seed(_subject);
        seed(_other);
        final filesB = {
          for (final e in folderOf(_other).listSync(recursive: true))
            if (e is File) e.path: e.readAsBytesSync(),
        };

        expect(await s.signOut(a), isA<AccountSignedOut>());

        expect(hooks.accounts, [
          'webview:$_subject',
          'backup:$_subject',
        ], reason: 'each hook got A only, never B');
        expect(secretOf(_other), 'refresh-SECRET-B');
        final afterB = {
          for (final e in folderOf(_other).listSync(recursive: true))
            if (e is File) e.path: e.readAsBytesSync(),
        };
        expect(afterB, filesB, reason: 'B cache, durable and unknown files');
        final restored = await sessions().restore([noRevocation()]);
        expect(restored.sessions.map((e) => e.record.accountId), [_other]);
      },
    );

    test('sign_out_reads_the_secret_states_apart', () async {
      // The read fails: nothing was revoked, the secret is kept.
      final s = sessions();
      final a = (await adoptOk(s, server: revocable())).session;
      store.failReads = true;
      expect(
        await s.signOut(a),
        isA<AccountSignOutPartial>().having(
          (o) => o.leftover,
          'leftover',
          SignOutLeftover.secret,
        ),
      );
      store.failReads = false;
      expect(revoked, isEmpty);
      expect(secretOf(_subject), _refresh);
      expect(hooks.calls, isEmpty);

      // The revocation fails, then the delete fails: still possibly live.
      revokeStatus = 500;
      store.failDeletes = true;
      expect(
        await s.signOut(a),
        isA<AccountSignOutPartial>().having(
          (o) => o.leftover,
          'leftover',
          SignOutLeftover.secret,
        ),
      );
      expect(revoked, [_refresh], reason: 'tried, and the server refused');
      expect(secretOf(_subject), _refresh);

      // Revoked, then the delete fails: dead at the server, still stored.
      revokeStatus = 200;
      revoked.clear();
      expect(
        await s.signOut(a),
        isA<AccountSignOutPartial>().having(
          (o) => o.leftover,
          'leftover',
          SignOutLeftover.revokedSecret,
        ),
      );
      expect(revoked, [_refresh]);
      expect(secretOf(_subject), _refresh);
      expect(accountsFile().readAsStringSync(), contains(_subject));
      expect(hooks.calls, isEmpty);

      // The next refresh gets invalid_grant: signed out, as documented.
      store.failDeletes = false;
      tokenStatus = 400;
      expect(await a.tokens.refresh(), isNull);
      expect(secretOf(_subject), '');
      final restored = await sessions().restore([revocable()]);
      expect(restored.signedOut.map((r) => r.accountId), [_subject]);
    });

    test('an_on_revoked_callback_that_throws_changes_nothing', () async {
      final s = sessions(onRevoked: (_) => throw StateError('app bug'));
      final a = (await adoptOk(s)).session;
      tokenStatus = 400;

      expect(await a.tokens.refresh(), isNull, reason: 'the documented result');

      expect(secretOf(_subject), '', reason: 'deleted before the callback');
      expect(
        Directory('${base.path}/locks')
            .listSync()
            .where((e) => e.path.endsWith('.lock')),
        isEmpty,
        reason: 'the refresh lock was released',
      );
      expect(await s.signOut(a), isA<AccountSignedOut>());
      expect(
        await sessions().adopt(_server(), _signedIn(refresh: 'refresh-NEW')),
        isA<SessionAdopted>(),
        reason: 'the account lock is free',
      );
    });

    for (final path in ['refresh', 'switchHousehold']) {
      for (final throwing in [false, true]) {
        test(
          'revoked_${path}_with_a_failing_keystore_delete_'
          '${throwing ? 'and_a_throwing_callback_' : ''}forgets_memory',
          () async {
            final notified = <String>[];
            final s = sessions(
              onRevoked: (record) {
                notified.add(record.accountId);
                if (throwing) {
                  throw StateError('app bug $_refresh');
                }
              },
            );
            final a = (await adoptOk(s)).session;
            expect(a.tokens.accessToken, _access);
            store.failDeletes = true;
            tokenStatus = 400;
            final escaped = <Object>[];

            Object? result;
            try {
              result = path == 'refresh'
                  ? await a.tokens.refresh()
                  : await a.tokens.switchHousehold(
                      'stube:identity:household:h2',
                    );
            } on Object catch (error) {
              escaped.add(error);
            }

            expect(escaped, isEmpty, reason: 'nothing escapes');
            expect(
              result,
              path == 'refresh' ? isNull : HouseholdSwitch.failed,
              reason: 'the documented failure for a revoked session',
            );
            expect(a.tokens.accessToken, isNull, reason: 'memory is cleared');
            expect(a.tokens.accessTokenExpiresAt, isNull);
            expect(notified, [_subject], reason: 'told once');
            expect(secretOf(_subject), _refresh, reason: 'still stored');
            expect(
              [result.toString(), notified.toString()].join(),
              isNot(contains(_refresh)),
            );
            final lock = await LockFile.acquire(
              File('${base.path}/locks/${_lockName(keyOf(_subject))}.lock'),
              timeout: const Duration(milliseconds: 200),
            );
            await lock.release();

            // The old access token is not reused; asking again retries.
            expect(await a.tokens.accessTokenFor(), isNull);
            expect(notified, [_subject, _subject], reason: 'retried');
            store.failDeletes = false;
            expect(await a.tokens.refresh(), isNull);
            expect(secretOf(_subject), '', reason: 'the retry deleted it');
            final restored = await sessions().restore([noRevocation()]);
            expect(restored.signedOut.map((r) => r.accountId), [_subject]);
          },
        );
      }
    }

    test(
      'a_hook_that_takes_the_same_accounts_lock_cannot_hang_sign_out',
      () async {
        final s = sessions(signOutLock: const Duration(milliseconds: 150));
        final a = (await adoptOk(s)).session;
        final inHook = <Object>[];
        hooks.beforeSecond = () async {
          inHook
            ..add(
              await sessions(lock: const Duration(milliseconds: 150))
                  .adopt(_server(), _signedIn(refresh: 'refresh-NEW')),
            )
            ..add(await s.signOut(a));
        };
        final stopwatch = Stopwatch()..start();

        final outcome = await s.signOut(a);

        expect(outcome, isA<AccountSignedOut>());
        expect(stopwatch.elapsed, lessThan(const Duration(seconds: 5)));
        expect(inHook[0], _failed(AdoptFailure.accountLocked));
        expect(
          inHook[1],
          isA<AccountSignOutBlocked>().having(
            (o) => o.reason,
            'reason',
            SignOutBlock.accountLocked,
          ),
        );
        expect(secretOf(_subject), '', reason: 'the hook stored nothing');
      },
    );

    test(
      'a_revoked_secret_that_cannot_be_deleted_forgets_the_memory',
      () async {
        final s = sessions();
        final a = (await adoptOk(s, server: revocable())).session;
        expect(a.tokens.accessToken, _access);
        store.failDeletes = true;

        final outcome = await s.signOut(a);

        expect(
          outcome,
          isA<AccountSignOutPartial>().having(
            (o) => o.leftover,
            'leftover',
            SignOutLeftover.revokedSecret,
          ),
        );
        expect(revoked, [_refresh]);
        expect(a.tokens.accessToken, isNull, reason: 'dead at the server');
        expect(a.tokens.accessTokenExpiresAt, isNull);
        final lock = await LockFile.acquire(
          File('${base.path}/locks/${_lockName(keyOf(_subject))}.lock'),
          timeout: const Duration(milliseconds: 200),
        );
        await lock.release();
        tokenStatus = 400;
        expect(await a.tokens.accessTokenFor(), isNull, reason: 'not reused');
        expect(
          [outcome.toString(), refreshed.toString()].join().contains(_access),
          isFalse,
          reason: 'no request or message carries the access token',
        );
        expect(outcome.toString(), isNot(contains(_refresh)));
      },
    );

    test(
      'a_not_revoked_secret_that_cannot_be_deleted_keeps_the_memory',
      () async {
        for (final skipped in [false, true]) {
          store.values.clear();
          store.failDeletes = false;
          revoked.clear();
          revokeStatus = skipped ? 200 : 500;
          final s = sessions();
          final a = (await adoptOk(
            s,
            server: skipped ? noRevocation() : revocable(),
          )).session;
          store.failDeletes = true;

          final outcome = await s.signOut(a);

          expect(
            outcome,
            isA<AccountSignOutPartial>().having(
              (o) => o.leftover,
              'leftover',
              SignOutLeftover.secret,
            ),
            reason: skipped ? 'skipped' : 'refused',
          );
          expect(a.tokens.accessToken, _access, reason: 'kept to retry');
          expect(a.tokens.accessTokenExpiresAt, isNotNull);
          expect(secretOf(_subject), _refresh);
          expect(outcome.toString(), isNot(contains(_refresh)));
          expect(outcome.toString(), isNot(contains(_access)));
          store.failDeletes = false;
          expect(await s.signOut(a), isA<AccountSignedOut>(), reason: 'retry');
        }
      },
    );

    test(
      'a_revoked_session_signs_out_and_keeps_the_record_and_folder',
      () async {
        final signedOut = <AccountRecord>[];
        final s = sessions(onRevoked: signedOut.add);
        final a = (await adoptOk(s)).session;
        seed(_subject);
        final kept = keptOf(_subject);
        tokenStatus = 400;

        expect(await a.tokens.refresh(), isNull);

        expect(signedOut.map((r) => r.accountKey), [keyOf(_subject)]);
        expect(secretOf(_subject), '');
        expect(cacheOf(_subject).existsSync(), isTrue);
        expect(keptOf(_subject), kept);
        final restored = await sessions().restore([noRevocation()]);
        expect(restored.sessions, isEmpty);
        expect(restored.signedOut.map((r) => r.accountId), [_subject]);
      },
    );

    test('sign_out_writes_no_secret_to_any_file_or_message', () async {
      final s = sessions();
      final a = (await adoptOk(s, server: revocable())).session;
      final outcome = await s.signOut(a);

      final everything = [
        ...everythingOnDisk(),
        outcome.toString(),
        hooks.calls.toString(),
      ].join('\n');
      for (final secret in [_refresh, _access]) {
        expect(everything, isNot(contains(secret)));
      }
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

      final cache = directories.sessionCacheFor(
        Uri.parse('https://x.example.test'),
        'a',
      )..createSync(recursive: true);
      File('${cache.path}/t').writeAsStringSync('cached');
      File('${a.path}/keep').writeAsStringSync('kept');
      await directories.deleteSessionCache(
        Uri.parse('https://x.example.test'),
        'a',
      );
      expect(cache.existsSync(), isFalse);
      expect(File('${a.path}/keep').existsSync(), isTrue);
      expect(b.existsSync(), isTrue);
    });
  });
}

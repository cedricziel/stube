// The sign-out attempt ledger in the selection file (photos-share-import, sign-out attempt
// ledger): one entry per attempt, bound to the exact attempt and account, with its cause, its
// outcome and the acknowledgement of its import cleanup. Real selection file in a temp folder;
// nothing here sleeps. The gate the import asks is exercised against real queues in
// `import/import_session_resume_test.dart`.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://home.example.org';

void main() {
  late Directory dir;
  late File file;
  late AccountSelection store;
  late int writes;

  AccountSelection open({Future<String> Function(File)? readFile}) =>
      AccountSelection(
        file,
        log: (_) {},
        readFile: readFile,
        writeFile: (f, contents) async {
          writes++;
          await writeSelectionFile(f, contents);
        },
      );

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger');
    file = File('${dir.path}/selection.json');
    writes = 0;
    store = open();
  });

  tearDown(() => dir.deleteSync(recursive: true));

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  // An explicit sign-out that completed, with its import cleanup [cleaned] or not.
  Future<SignOutRecoveryAttempt> explicit(
    String key, {
    bool cleaned = false,
    SignOutRecoveryStatus status = SignOutRecoveryStatus.completed,
  }) async {
    final a = await store.beginSignOut(key, _origin);
    await store.updateSignOutStatus(
      a,
      status,
      importCleaned: cleaned,
      covered: cleaned ? await store.openEntries(key) : const {},
    );
    return a;
  }

  Future<SignOutRecoveryAttempt> authFailure(String key) async {
    final a = await store.beginSignOut(
      key,
      _origin,
      cause: SignOutCause.authFailure,
    );
    await store.updateSignOutStatus(a, SignOutRecoveryStatus.completed);
    return a;
  }

  Future<ImportGate> gate(String key, {bool data = true}) async =>
      (await store.read(key, hasData: data)).gate;

  group('what the ledger records', () {
    test('an attempt is bound to its own id, account and cause in the write that begins it', () async {
      final a = await store.beginSignOut('alex', _origin);

      expect(
        writes,
        1,
        reason: 'begin is one write, the marker and the entry together',
      );
      final entry = (stored()['signOutAttempts']! as List).single as Map;
      expect(entry, {
        'attemptId': a.attemptId,
        'accountKey': 'alex',
        'server': _origin,
        'cause': 'explicit',
        'outcome': 'begun',
      });
      expect(store.attemptOf(a.attemptId)?.cause, SignOutCause.explicit);
    });

    test('an outcome and its acknowledgement are one write each; reading writes nothing', () async {
      final a = await store.beginSignOut('alex', _origin);
      writes = 0;

      await store.updateSignOutStatus(
        a,
        SignOutRecoveryStatus.completed,
        importCleaned: true,
      );
      expect(writes, 1, reason: 'the outcome and the acknowledgement together');

      await open().load();
      await store.read('alex', hasData: true);
      await store.read('alex', hasData: false);
      expect(writes, 1);
    });

    test(
      'a file of an older build, a newer build and unknown keys all load',
      () async {
        file.writeAsStringSync(
          jsonEncode({
            'account': 'alex',
            'pendingServer': null,
            'signOutFences': {'alex': 'old-attempt'},
            'someFutureKey': {'x': 1},
            'signOutAttempts': [
              {
                'attemptId': 'a1',
                'accountKey': 'alex',
                'server': _origin,
                'cause': 'explicit',
                'outcome': 'completed',
                'futureField': 7,
              },
            ],
          }),
        );

        final s = await open().load();

        expect(s.account, 'alex');
        expect(
          s.signOutAttempts['a1']?.outcome,
          SignOutAttemptOutcome.completed,
        );
        final next = open();
        await next.select('alex');
        expect(
          (stored()['signOutAttempts']! as List).length,
          1,
          reason: 'a write keeps what it does not understand',
        );
      },
    );

    test('a historical fence with no entry behind it is unresolved history of unknown cause', () async {
      file.writeAsStringSync(
        jsonEncode({
          'account': 'alex',
          'signOutFences': {'alex': 'old-attempt'},
        }),
      );

      expect(await gate('alex', data: true), ImportGate.ambiguous);
      expect(await gate('alex', data: false), ImportGate.settle);
      expect(await gate('bea', data: true), ImportGate.clean);
      expect(writes, 0, reason: 'asking never writes');
    });

    test(
      'settling history acknowledges it once and it stays settled',
      () async {
        file.writeAsStringSync(
          jsonEncode({
            'account': 'alex',
            'signOutFences': {'alex': 'old-attempt'},
          }),
        );
        final read = await store.read('alex', hasData: false);

        await store.acknowledge('alex', read.attemptIds);

        expect(writes, 1);
        expect(await gate('alex', data: true), ImportGate.clean);
        expect((await store.read('alex', hasData: true)).attemptIds, isEmpty);
      },
    );
  });

  // `evaluateImportGate` is asked with the entries in every order: the file lists them by id, so
  // an id that happens to sort last must never decide the gate, whichever entry it belongs to.
  group('the gate does not depend on the order of the entries', () {
    SignOutAttempt entryOf(
      String id,
      SignOutCause? cause,
      SignOutAttemptOutcome outcome,
    ) => SignOutAttempt(
      attemptId: id,
      accountKey: 'alex',
      server: _origin,
      cause: cause,
      outcome: outcome,
    );

    Iterable<List<SignOutAttempt>> orders(List<SignOutAttempt> entries) sync* {
      if (entries.length <= 1) {
        yield entries;
        return;
      }
      for (var i = 0; i < entries.length; i++) {
        final rest = [...entries]..removeAt(i);
        for (final tail in orders(rest)) {
          yield [entries[i], ...tail];
        }
      }
    }

    final owed = entryOf(
      'owed',
      SignOutCause.explicit,
      SignOutAttemptOutcome.completed,
    );
    final later = <String, SignOutAttempt>{
      'an authentication failure': entryOf(
        'failure',
        SignOutCause.authFailure,
        SignOutAttemptOutcome.completed,
      ),
      'a rolled-back attempt': entryOf(
        'rolled-back',
        SignOutCause.explicit,
        SignOutAttemptOutcome.rolledBack,
      ),
      'a partial attempt': entryOf(
        'partial',
        SignOutCause.explicit,
        SignOutAttemptOutcome.partial,
      ),
      'an attempt that never ended': entryOf(
        'begun',
        SignOutCause.explicit,
        SignOutAttemptOutcome.begun,
      ),
      'history of unknown cause': entryOf(
        'unknown',
        null,
        SignOutAttemptOutcome.begun,
      ),
    };

    for (final MapEntry(key: name, value: other) in later.entries) {
      test('an owed explicit cleanup and $name', () {
        for (final order in orders([owed, other])) {
          expect(
            evaluateImportGate('alex', order, hasData: true),
            ImportGate.owedExplicit,
            reason: order.map((a) => a.attemptId).join(', '),
          );
        }
      });
    }

    test('all of them together, in every order', () {
      for (final order in orders([owed, ...later.values])) {
        expect(
          evaluateImportGate('alex', order, hasData: true),
          ImportGate.owedExplicit,
          reason: order.map((a) => a.attemptId).join(', '),
        );
      }
    });

    test('without the owed cleanup, unknown history outranks an authentication failure in every order', () {
      for (final order in orders([
        later['an authentication failure']!,
        later['history of unknown cause']!,
      ])) {
        expect(
          evaluateImportGate('alex', order, hasData: true),
          ImportGate.ambiguous,
          reason: order.map((a) => a.attemptId).join(', '),
        );
      }
    });
  });

  group('an explicit cleanup stays owed', () {
    test('completed and not acknowledged is owed; an acknowledgement settles exactly that attempt', () async {
      final a = await explicit('alex');
      final b = await explicit('alex');
      expect(await gate('alex'), ImportGate.owedExplicit);

      await store.acknowledge('alex', {a.attemptId});

      expect(
        await gate('alex'),
        ImportGate.owedExplicit,
        reason: 'the second attempt was not acknowledged',
      );
      await store.acknowledge('alex', {b.attemptId});
      expect(await gate('alex'), ImportGate.clean);
    });

    test(
      'a later authentication failure for the same account does not erase it',
      () async {
        await explicit('alex');

        final failure = await authFailure('alex');

        expect(await gate('alex'), ImportGate.owedExplicit);
        expect(
          store.attemptOf(failure.attemptId)?.cause,
          SignOutCause.authFailure,
        );
        expect(
          (stored()['signOutAttempts']! as List).length,
          2,
          reason: 'both attempts are in the ledger',
        );
      },
    );

    test('a later attempt that is rolled back does not erase it', () async {
      await explicit('alex');
      final later = await store.beginSignOut('alex', _origin);

      expect(await store.rollbackSignOut(later), isTrue);

      expect(await gate('alex'), ImportGate.owedExplicit);
      expect(
        store.attemptOf(later.attemptId)?.outcome,
        SignOutAttemptOutcome.rolledBack,
      );
    });

    test('a later attempt that fails part way does not erase it', () async {
      await explicit('alex');
      final later = await store.beginSignOut('alex', _origin);
      await store.updateSignOutStatus(later, SignOutRecoveryStatus.secret);

      expect(await gate('alex'), ImportGate.owedExplicit);
    });

    test(
      'a later attempt that begins and never ends does not erase it',
      () async {
        await explicit('alex');
        await store.beginSignOut('alex', _origin);

        expect(await gate('alex'), ImportGate.owedExplicit);
      },
    );

    test("a second account's marker replacing the single recovery marker does not erase it", () async {
      await explicit('alex');
      await store.beginSignOut('bea', _origin);
      expect(store.current.signOutRecovery?.accountKey, 'bea');

      expect(await gate('alex'), ImportGate.owedExplicit);
      expect(await gate('bea'), ImportGate.ambiguous);
      final reloaded = await open().load();
      expect(reloaded.signOutAttempts.length, greaterThanOrEqualTo(2));
    });

    test('a successful rollback restores eligibility: nothing is owed from the rolled-back attempt', () async {
      final a = await store.beginSignOut('alex', _origin);
      expect(await gate('alex'), ImportGate.ambiguous);

      expect(await store.rollbackSignOut(a), isTrue);

      expect(await gate('alex'), ImportGate.clean);
      expect(store.current.signOutRecovery, isNull);
    });

    test(
      'a rollback never turns a recorded outcome back into "nothing happened"',
      () async {
        final a = await store.beginSignOut('alex', _origin);
        await store.recordRevokedSignOut(a);

        await store.rollbackSignOut(a);

        expect(
          store.attemptOf(a.attemptId)?.outcome,
          SignOutAttemptOutcome.partial,
        );
        expect(await gate('alex'), ImportGate.ambiguous);
      },
    );

    test('a clean import cleanup acknowledges its own attempt and the earlier open ones of that account only', () async {
      final earlier = await store.beginSignOut(
        'alex',
        _origin,
      ); // crashed: begun
      final other = await explicit('bea');
      final waiting = await authFailure('alex');

      await explicit('alex', cleaned: true);

      expect(await gate('alex'), ImportGate.clean);
      expect(
        store.attemptOf(earlier.attemptId),
        isNull,
        reason: 'settled and no longer needed',
      );
      expect(store.attemptOf(waiting.attemptId), isNull);
      expect(await gate('bea'), ImportGate.owedExplicit);
      expect(store.attemptOf(other.attemptId)?.acknowledged, isFalse);
    });

    // A's import cleanup finished clean, then B began for the SAME account before A's status was
    // written. A's cleanup removed what existed when it ran: it never resolves B, whatever B is.
    // The attempt ids are made to sort OPPOSITE to their creation order (the file lists them by
    // id), and the file is read again from disk between every step: nothing may be inferred from
    // the order of the entries.
    group('a stale cleanup never resolves a newer attempt of the account', () {
      late int made;
      late String Function() descending;

      // A store that has just read the file: a restart between two steps.
      AccountSelection reloaded() =>
          AccountSelection(file, log: (_) {}, newAttemptId: descending);

      setUp(() {
        made = 0;
        descending = () => String.fromCharCode(0x7a - made++); // z, y, x, ...
      });

      Future<SignOutAttempt?> entry(String id) async =>
          (await reloaded().load()).signOutAttempts[id];

      Future<ImportGate> gateNow({String key = 'alex'}) async =>
          (await reloaded().read(key, hasData: true)).gate;

      Future<SignOutRecoveryAttempt> begin(
        String key, {
        SignOutCause cause = SignOutCause.explicit,
      }) => reloaded().beginSignOut(key, _origin, cause: cause);

      Future<void> end(
        SignOutRecoveryAttempt a, {
        SignOutRecoveryStatus status = SignOutRecoveryStatus.completed,
        bool cleaned = false,
        Set<String> covered = const {},
      }) => reloaded().updateSignOutStatus(
        a,
        status,
        importCleaned: cleaned,
        covered: covered,
      );

      Future<void> persistedAfter(
        String name,
        SignOutCause cause, {
        SignOutRecoveryStatus? newerEnds,
        required SignOutAttemptOutcome outcome,
        required ImportGate expected,
        bool endsBeforeA = true,
      }) async {
        final older = await begin('alex'); // legitimate debt, before A
        await end(older);
        final a = await begin('alex');
        // What A's cleanup covered: taken when it began, before B existed.
        final snapshot = await reloaded().openEntries('alex');
        expect(snapshot, {older.attemptId, a.attemptId});
        final b = await begin('alex', cause: cause);
        expect(
          [older.attemptId, a.attemptId, b.attemptId].reversed.toList(),
          [older.attemptId, a.attemptId, b.attemptId]..sort(),
          reason: 'the ids sort opposite to the order they were made in',
        );
        if (newerEnds != null && endsBeforeA) await end(b, status: newerEnds);

        await end(a, cleaned: true, covered: snapshot);
        if (newerEnds != null && !endsBeforeA) await end(b, status: newerEnds);

        expect((await entry(b.attemptId))?.acknowledged, isFalse, reason: name);
        expect((await entry(b.attemptId))?.outcome, outcome);
        expect(await gateNow(), expected);
        expect((await entry(a.attemptId))?.acknowledged ?? true, isTrue);
        expect(
          (await entry(older.attemptId))?.acknowledged ?? true,
          isTrue,
          reason: 'the older debt A covered is settled',
        );
      }

      test('older debt the cleanup did not list stays owed, and so does the newer attempt', () async {
        final older = await begin('alex');
        await end(older);
        final a = await begin('alex');
        final b = await begin('alex');

        await end(a, cleaned: true); // no snapshot: only A's own proven cleanup

        expect((await entry(older.attemptId))?.acknowledged, isFalse);
        expect((await entry(b.attemptId))?.acknowledged, isFalse);
        expect(await gateNow(), ImportGate.owedExplicit);
      });

      test('B begun and not ended', () async {
        await persistedAfter(
          'begun',
          SignOutCause.explicit,
          outcome: SignOutAttemptOutcome.begun,
          expected: ImportGate.ambiguous,
        );
      });

      test(
        'B explicit and completed with its cleanup failed, before A is written',
        () async {
          await persistedAfter(
            'failed cleanup',
            SignOutCause.explicit,
            newerEnds: SignOutRecoveryStatus.completed,
            outcome: SignOutAttemptOutcome.completed,
            expected: ImportGate.owedExplicit,
          );
        },
      );

      test(
        'B explicit and completed with its cleanup failed, after A is written',
        () async {
          await persistedAfter(
            'failed cleanup, late',
            SignOutCause.explicit,
            newerEnds: SignOutRecoveryStatus.completed,
            endsBeforeA: false,
            outcome: SignOutAttemptOutcome.completed,
            expected: ImportGate.owedExplicit,
          );
        },
      );

      test(
        'B explicit and completed with its cleanup not done (record only)',
        () async {
          await persistedAfter(
            'record',
            SignOutCause.explicit,
            newerEnds: SignOutRecoveryStatus.record,
            outcome: SignOutAttemptOutcome.completed,
            expected: ImportGate.owedExplicit,
          );
        },
      );

      test('B an authentication failure, begun', () async {
        await persistedAfter(
          'authFailure begun',
          SignOutCause.authFailure,
          outcome: SignOutAttemptOutcome.begun,
          expected: ImportGate.waitForSignIn,
        );
      });

      test('B an authentication failure, completed', () async {
        await persistedAfter(
          'authFailure completed',
          SignOutCause.authFailure,
          newerEnds: SignOutRecoveryStatus.completed,
          outcome: SignOutAttemptOutcome.completed,
          expected: ImportGate.waitForSignIn,
        );
      });

      test("A's late write with another account's marker in between does not reach B either", () async {
        final a = await begin('alex');
        final b = await begin('alex');
        final other = await begin('bea');
        await end(other);

        await end(a, cleaned: true);

        expect((await entry(b.attemptId))?.acknowledged, isFalse);
        expect(await gateNow(), ImportGate.ambiguous);
        expect(await gateNow(key: 'bea'), ImportGate.owedExplicit);
      });
    });

    test('only an explicit sign-out can acknowledge: an authentication failure that claims a cleanup acknowledges nothing', () async {
      final owed = await explicit('alex');
      final failure = await store.beginSignOut(
        'alex',
        _origin,
        cause: SignOutCause.authFailure,
      );

      await store.updateSignOutStatus(
        failure,
        SignOutRecoveryStatus.completed,
        importCleaned: true,
        covered: {owed.attemptId, failure.attemptId},
      );

      expect(store.attemptOf(failure.attemptId)?.acknowledged, isFalse);
      expect(store.attemptOf(owed.attemptId)?.acknowledged, isFalse);
      expect(await gate('alex'), ImportGate.owedExplicit);
    });

    test('a failed acknowledgement write leaves the cleanup owed', () async {
      final a = await explicit('alex');
      final failing = AccountSelection(
        file,
        log: (_) {},
        writeFile: (_, _) async => throw StateError('disk full'),
      );

      await expectLater(
        failing.acknowledge('alex', {a.attemptId}),
        throwsA(isA<SelectionWriteException>()),
      );

      expect(await gate('alex'), ImportGate.owedExplicit);
    });
  });

  group(
    'an authentication failure keeps the work until a genuine new sign-in',
    () {
      test('it waits, whatever its outcome, and is released only by a sign-in of the same account', () async {
        final a = await store.beginSignOut(
          'alex',
          _origin,
          cause: SignOutCause.authFailure,
        );
        expect(await gate('alex'), ImportGate.waitForSignIn, reason: 'begun');
        await store.updateSignOutStatus(a, SignOutRecoveryStatus.completed);
        expect(await gate('alex'), ImportGate.waitForSignIn);

        await store.selectAfterSignIn('bea');
        expect(
          await gate('alex'),
          ImportGate.waitForSignIn,
          reason: 'wrong account',
        );

        await store.select('alex');
        expect(
          await gate('alex'),
          ImportGate.waitForSignIn,
          reason: 'a plain selection (a restore, a chooser) is not a sign-in',
        );

        await store.selectAfterSignIn('alex');
        expect(await gate('alex'), ImportGate.clean);
      });

      test('a sign-in never releases an explicit cleanup', () async {
        await explicit('alex');

        await store.selectAfterSignIn('alex');

        expect(await gate('alex'), ImportGate.owedExplicit);
      });

      test('a failure that began after the sign-in was observed is not released by it', () async {
        final first = await authFailure('alex');
        await store.load();
        final signIn = store.selectAfterSignIn('alex');
        // Another attempt begins in the same turn as the sign-in's own write.
        final second = await open().beginSignOut(
          'alex',
          _origin,
          cause: SignOutCause.authFailure,
        );
        await signIn;

        final after = await open().load();
        // Released (and then dropped once nothing points at it), never left waiting.
        expect(
          after.signOutAttempts[first.attemptId]?.acknowledged ?? true,
          isTrue,
        );
        expect(after.signOutAttempts[second.attemptId]?.acknowledged, isFalse);
        expect(await gate('alex'), ImportGate.waitForSignIn);
      });

      test('an explicit cleanup outranks a waiting failure, and a waiting failure outranks nothing else', () async {
        await authFailure('alex');
        await explicit('alex');

        expect(await gate('alex'), ImportGate.owedExplicit);
      });
    },
  );

  group('what cannot be told stays ambiguous, and nothing is read as clean by accident', () {
    test('begun, partial and unknown-cause explicit attempts are ambiguous while data exists', () async {
      final begun = await store.beginSignOut('alex', _origin);
      expect(await gate('alex'), ImportGate.ambiguous);
      await store.updateSignOutStatus(
        begun,
        SignOutRecoveryStatus.revokedSecret,
      );
      expect(await gate('alex'), ImportGate.ambiguous, reason: 'partial');
      expect(await gate('alex', data: false), ImportGate.settle);
    });

    test('an old file with a "blocked" outcome (no longer written) and an entry that cannot be read both load and are ambiguous', () async {
      file.writeAsStringSync(
        jsonEncode({
          'signOutAttempts': [
            {
              'attemptId': 'b1',
              'accountKey': 'alex',
              'server': _origin,
              'cause': 'explicit',
              'outcome': 'blocked',
            },
            'garbage',
            {'attemptId': 'c3', 'accountKey': 'bea'},
          ],
        }),
      );

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
      expect(
        await gate('cleo'),
        ImportGate.ambiguous,
        reason: 'the garbage entry names no account',
      );
    });

    test('a file that cannot be parsed makes every account ambiguous and the damage is written down', () async {
      file.writeAsStringSync('{not json');
      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('alex', data: false), ImportGate.settle);

      await store.select('alex');

      final entry = (stored()['signOutAttempts']! as List).single as Map;
      expect(entry['accountKey'], '');
      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
      // Acknowledged for one account at a time.
      await store.acknowledge('alex', {'damaged-ledger'});
      expect(await gate('alex'), ImportGate.clean);
      expect(await gate('bea'), ImportGate.ambiguous);
    });

    test(
      'a file that cannot be read at all is not clean and writes nothing',
      () async {
        await explicit('alex');
        final unreadable = open(
          readFile: (_) async => throw const FileSystemException('denied'),
        );
        writes = 0;

        await expectLater(
          unreadable.read('alex', hasData: false),
          throwsA(isA<SelectionUnavailable>()),
        );
        expect(writes, 0);
      },
    );
  });

  group('the ledger decides, not the clock or the order', () {
    test('every combination is decided by the entries only', () {
      SignOutAttempt a(
        SignOutCause? cause,
        SignOutAttemptOutcome outcome, {
        bool ack = false,
      }) => SignOutAttempt(
        attemptId: 'x',
        accountKey: 'alex',
        server: _origin,
        cause: cause,
        outcome: outcome,
        acknowledged: ack,
      );
      ImportGate g(List<SignOutAttempt> list, {bool data = true}) =>
          evaluateImportGate('alex', list, hasData: data);

      expect(g([]), ImportGate.clean);
      expect(
        g([a(SignOutCause.explicit, SignOutAttemptOutcome.completed)]),
        ImportGate.owedExplicit,
      );
      expect(
        g([
          a(SignOutCause.explicit, SignOutAttemptOutcome.completed, ack: true),
        ]),
        ImportGate.clean,
      );
      expect(
        g([a(SignOutCause.explicit, SignOutAttemptOutcome.rolledBack)]),
        ImportGate.clean,
      );
      expect(
        g([a(SignOutCause.explicit, SignOutAttemptOutcome.begun)]),
        ImportGate.ambiguous,
      );
      expect(
        g([a(SignOutCause.explicit, SignOutAttemptOutcome.partial)]),
        ImportGate.ambiguous,
      );
      expect(
        g([a(null, SignOutAttemptOutcome.completed)]),
        ImportGate.ambiguous,
      );
      expect(
        g([a(SignOutCause.authFailure, SignOutAttemptOutcome.completed)]),
        ImportGate.waitForSignIn,
      );
      expect(
        g([a(SignOutCause.authFailure, SignOutAttemptOutcome.partial)]),
        ImportGate.waitForSignIn,
      );
      expect(
        g([
          a(
            SignOutCause.authFailure,
            SignOutAttemptOutcome.completed,
            ack: true,
          ),
        ]),
        ImportGate.clean,
      );
      expect(
        g([
          a(SignOutCause.explicit, SignOutAttemptOutcome.begun),
          a(SignOutCause.explicit, SignOutAttemptOutcome.completed),
        ]),
        ImportGate.owedExplicit,
        reason: 'the cleanup that is definitely owed outranks an older unknown',
      );
      expect(
        g([a(SignOutCause.explicit, SignOutAttemptOutcome.begun)], data: false),
        ImportGate.settle,
        reason: 'no import data: nothing to clean or keep',
      );
    });
  });
}

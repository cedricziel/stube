// The sign-out hook of the import (photos-share-import, sign-out attempt ledger): it destroys
// the account's import only for an explicit sign-out whose run it captured, bound to the EXACT
// record the SDK hands it (never the account key, never the optional session id), and it asks
// again after every wait. Real queue files, real staged bytes, a real selection file; the held
// calls are completers, nothing sleeps.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/staging_area.dart';
import 'package:photos/sign_out_import_hook.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;

import 'import/composition_support.dart' show compSession;
import 'import/staging_support.dart' as staging;

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late AccountSession session;
  late AccountSession
  newer; // another session of the same account: another record object
  late Directory scratch;
  late Directory durable;
  late AccountScope scope;
  late AccountSelection store;
  late SignOutRuns runs;
  late SignOutImportHook hook;

  String origin() => canonicalOrigin(session.record.server).toString();
  String key() => session.record.accountKey;

  setUp(() async {
    final a = await compSession((_) async => throw StateError('no refresh'));
    final b = await compSession((_) async => throw StateError('no refresh'));
    session = a.$1;
    newer = b.$1;
    scratch = a.$2;
    durable = Directory('${scratch.path}/durable');
    scope = backupScopeFor(session.record.server, session.record.accountId);
    store = AccountSelection(
      File('${scratch.path}/selection.json'),
      log: (_) {},
    );
    runs = SignOutRuns();
    hook = SignOutImportHook(runs: runs, selection: store);
  });

  tearDown(() async {
    await scratch.delete(recursive: true);
  });

  // What a run of the app left: a queue file with one batch and its staged bytes.
  Future<void> seed() async {
    final file = importQueueFileFor(durable)
      ..parent.createSync(recursive: true);
    final q = await ImportQueue.open(NativeDatabase(file), scope);
    final t = DateTime.utc(2026, 1, 1);
    await q.createBatch(
      id: 'seed',
      owner: scope,
      householdId: 'h1',
      createdAt: t,
      confirmedAt: t,
    );
    await q.addItem(
      id: 'seed-i',
      batchId: 'seed',
      part: 'single',
      stagedName: 'seed-file',
      displayName: 'seed.jpg',
      mediaType: 'image/jpeg',
      size: 10,
    );
    final epoch = q.epoch;
    await q.close();
    await staging.stage(
      StagingArea(
        root: Directory('${durable.path}/import/staging'),
        scope: scope,
        epoch: epoch,
        freeSpace: () async => 1 << 40,
      ),
      'seed',
      ['seed-file'],
    );
  }

  String queueBytes() =>
      importQueueFileFor(durable).readAsBytesSync().join(',');

  int staged() => Directory('${durable.path}/import/staging').existsSync()
      ? Directory('${durable.path}/import/staging')
            .listSync(recursive: true)
            .whereType<File>()
            .length
      : 0;

  Future<({SignOutRecoveryAttempt attempt, SignOutRun run})> begin(
    AccountSession s, {
    SignOutCause cause = SignOutCause.explicit,
  }) async {
    final attempt = await store.beginSignOut(key(), origin(), cause: cause);
    final run = SignOutRun(s, attempt);
    runs.register(run);
    return (attempt: attempt, run: run);
  }

  Future<void> clean(AccountSession s) =>
      hook.cleanup(account: s.record, durable: durable, scope: scope);

  Future<bool> acknowledgedIn(String id) async =>
      (await AccountSelection(
        File('${scratch.path}/selection.json'),
      ).load()).signOutAttempts[id]?.acknowledged ??
      false;

  group('what the hook destroys', () {
    test(
      'an explicit run cleans the whole import of the account and reports it',
      () async {
        await seed();
        final r = await begin(session);

        await clean(session);

        expect(r.run.importCleaned, isTrue);
        expect(staged(), 0);
        expect(importSignOutPending(durable), isFalse);
      },
    );

    test('an authentication failure destroys nothing: no fence, no delete, no marker', () async {
      await seed();
      final bytes = queueBytes();
      final files = staged();
      final r = await begin(session, cause: SignOutCause.authFailure);

      await clean(session);

      expect(r.run.importCleaned, isFalse);
      expect(queueBytes(), bytes);
      expect(staged(), files);
      expect(importSignOutPending(durable), isFalse);
    });

    test('a hook with no run (the cause is lost) destroys nothing', () async {
      await seed();
      final bytes = queueBytes();
      await store.beginSignOut(key(), origin());

      await clean(session);

      expect(queueBytes(), bytes);
      expect(staged(), greaterThan(0));
      expect(importSignOutPending(durable), isFalse);
    });

    test('a run for a record that is not the one handed to the hook destroys nothing', () async {
      await seed();
      final bytes = queueBytes();
      await begin(
        newer,
      ); // the same account, another session object, both session ids null
      expect(session.record.sessionId, isNull);
      expect(newer.record.sessionId, isNull);

      await clean(session);

      expect(queueBytes(), bytes);
      expect(staged(), greaterThan(0));
    });

    test(
      'the stop of the running import happens first and never destroys',
      () async {
        await seed();
        var stopped = false;
        await begin(session);

        await hook.cleanup(
          account: session.record,
          durable: durable,
          scope: scope,
          stopImport: () async => stopped = true,
        );

        expect(stopped, isTrue);
        expect(staged(), 0);
      },
    );
  });

  group('a stale hook', () {
    // The hook is held at its first wait (stopping the import) while the world changes, then released.
    Future<void> staleThen(
      AccountSession s,
      Future<void> Function() meanwhile,
    ) async {
      final held = Completer<void>();
      final reached = Completer<void>();
      final done = hook.cleanup(
        account: s.record,
        durable: durable,
        scope: scope,
        stopImport: () async {
          reached.complete();
          await held.future;
        },
      );
      await reached.future;
      await meanwhile();
      held.complete();
      await done;
    }

    test('a newer attempt that began and ended for the same account: nothing is deleted, fenced or acknowledged', () async {
      await seed();
      final bytes = queueBytes();
      final first = await begin(session);

      await staleThen(session, () async {
        // Another attempt for the same account begins and is rolled back, both session ids null.
        final second = await store.beginSignOut(key(), origin());
        await store.rollbackSignOut(second);
      });

      expect(first.run.importCleaned, isFalse);
      expect(queueBytes(), bytes);
      expect(staged(), greaterThan(0));
      expect(importSignOutPending(durable), isFalse);
      expect(await acknowledgedIn(first.attempt.attemptId), isFalse);
    });

    // A newer attempt of the account begins at [step] of the hook itself, in the one window the
    // waits above cannot reach: between its last look and what it does next.
    Future<({SignOutRecoveryAttempt attempt, SignOutRun run})> newerAt(
      String step,
    ) async {
      final first = await begin(session);
      final probed = SignOutImportHook(
        runs: runs,
        selection: store,
        probe: (reached) async {
          if (reached == step) await store.beginSignOut(key(), origin());
        },
      );
      await probed.cleanup(
        account: session.record,
        durable: durable,
        scope: scope,
      );
      return first;
    }

    test('a newer attempt that begins right after the first look: the cleanup asks again before it destroys', () async {
      await seed();
      final bytes = queueBytes();

      final first = await newerAt('looked');

      expect(first.run.importCleaned, isFalse);
      expect(queueBytes(), bytes);
      expect(staged(), greaterThan(0));
      expect(importSignOutPending(durable), isFalse);
    });

    test('the cleanup lists what it covered when it began, and not what began after', () async {
      await seed();
      final older = await store.beginSignOut(key(), origin());
      await store.updateSignOutStatus(older, SignOutRecoveryStatus.completed);
      final first = await begin(session);
      late SignOutRecoveryAttempt later;
      final probed = SignOutImportHook(
        runs: runs,
        selection: store,
        probe: (step) async {
          if (step == 'cleaned') {
            later = await store.beginSignOut(key(), origin());
          }
        },
      );

      await probed.cleanup(
        account: session.record,
        durable: durable,
        scope: scope,
      );

      expect(first.run.covered, {older.attemptId, first.attempt.attemptId});
      expect(first.run.covered, isNot(contains(later.attemptId)));
    });

    test('a newer attempt that begins right after the cleanup: it is not acknowledged for the stale run', () async {
      await seed();

      final first = await newerAt('cleaned');

      expect(first.run.importCleaned, isFalse);
      expect(await acknowledgedIn(first.attempt.attemptId), isFalse);
    });

    test('a newer run registered for the very same record replaces it: the stale hook abandons', () async {
      await seed();
      final bytes = queueBytes();
      final first = await begin(session);
      late SignOutRun second;

      await staleThen(session, () async {
        final attempt = await store.beginSignOut(key(), origin());
        second = SignOutRun(session, attempt);
        runs.register(second); // the same record object, a newer run
      });

      expect(first.run.importCleaned, isFalse);
      expect(
        second.importCleaned,
        isFalse,
        reason: 'it is not the stale hook that acts for it',
      );
      expect(queueBytes(), bytes);
      expect(staged(), greaterThan(0));
    });

    test(
      'a newer authentication failure for the same account keeps its work',
      () async {
        await seed();
        final bytes = queueBytes();
        await begin(session);

        await staleThen(session, () async {
          await begin(newer, cause: SignOutCause.authFailure);
        });

        expect(queueBytes(), bytes);
        expect(staged(), greaterThan(0));
        expect(importSignOutPending(durable), isFalse);
      },
    );

    test("the newer run's ledger entry and data are intact", () async {
      await seed();
      final first = await begin(session);
      late SignOutRecoveryAttempt later;

      await staleThen(session, () async {
        later = await store.beginSignOut(
          key(),
          origin(),
          cause: SignOutCause.authFailure,
        );
        await store.updateSignOutStatus(later, SignOutRecoveryStatus.completed);
      });

      final s = await AccountSelection(File('${scratch.path}/selection.json'))
          .load();
      expect(
        s.signOutAttempts[later.attemptId]?.outcome,
        SignOutAttemptOutcome.completed,
      );
      expect(s.signOutAttempts[later.attemptId]?.acknowledged, isFalse);
      expect(
        s.signOutAttempts[first.attempt.attemptId]?.acknowledged ?? false,
        isFalse,
      );
      expect(staged(), greaterThan(0));
    });

    test('the pass asks again right before its first destructive step and then touches nothing', () async {
      await seed();
      final bytes = queueBytes();
      var asked = 0;

      // Current when the call is made and when its marker is written; no longer when it is about
      // to fence and delete.
      final result = await ImportSignOut(
        durable: durable,
        scope: scope,
      ).run(stillMine: () async => ++asked < 3);

      expect(result.state, ImportSignOutState.superseded);
      expect(asked, 3);
      expect(queueBytes(), bytes, reason: 'not fenced, not advanced');
      expect(staged(), greaterThan(0));
      expect(
        importSignOutPending(durable),
        isFalse,
        reason: 'its own marker is taken back',
      );
    });
  });
}

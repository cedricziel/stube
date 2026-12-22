// One owner per account import folder (photos-share-import 2.9). Every writer of an account's
// import (the session's queue and staging, a sign-out pass, the gate's cleanup) first takes the
// account's owner, a SQLite database held in an exclusive transaction. SQLite arbitrates between
// connections of one process as well as between processes, so a second Flutter engine of the same
// app (a second isolate) is excluded as well. These tests use REAL isolates in this process.

import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_gate.dart';
import 'package:photos/import/import_owner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/staging_area.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;

import 'composition_support.dart' show CompositionWire, compSession;
import 'other_engine_support.dart';
import 'share_intake_support.dart' show FakeBridge;
import 'staging_support.dart' as staging;

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late AccountSelection ledger;
  late AccountScope scope;
  late FakeBridge bridge;
  late ImportSession import;
  var writerOpens = 0;
  final engines = <OtherEngine>[];

  Future<OtherEngine> engine() async {
    final made = await OtherEngine.start();
    engines.add(made);
    return made;
  }

  ImportSession makeImport({
    ImportGateLedger? gate,
    ImportSessionStamp? Function()? stampOf,
  }) => ImportSession(
    session: session,
    durable: durable,
    scope: scope,
    stamp:
        stampOf ??
        () => ImportSessionStamp(
          scope: scope,
          household: 'h1',
          tokenGeneration: 3,
          aclEpoch: 0,
        ),
    bridge: bridge,
    httpClient: CompositionWire(),
    conditions: () async =>
        const DeviceConditions(network: NetworkState(link: NetworkLink.wifi)),
    freeSpace: (_) async => 1 << 40,
    onAuthenticationFailure: (_) async {},
    ledger: gate ?? ledger,
    openWriter: (executor, scope, {conditions}) async {
      writerOpens++;
      return ImportQueue.open(executor, scope, conditions: conditions);
    },
    stopWait: const Duration(milliseconds: 100),
    conditionsEvery: const Duration(milliseconds: 20),
    watchEvery: const Duration(milliseconds: 10),
  );

  setUp(() async {
    final made = await compSession((_) async => throw StateError('no refresh'));
    session = made.$1;
    scratch = made.$2;
    durable = Directory('${scratch.path}/durable');
    ledger = AccountSelection(File('${scratch.path}/selection.json'));
    scope = backupScopeFor(session.record.server, session.record.accountId);
    bridge = FakeBridge();
    writerOpens = 0;
    import = makeImport();
  });

  tearDown(() async {
    await import.end();
    for (final other in engines) {
      await other.kill();
    }
    engines.clear();
    await bridge.dispose();
    await scratch.delete(recursive: true);
  });

  StagingArea areaOf(int epoch) => StagingArea(
    root: Directory('${durable.path}/import/staging'),
    scope: scope,
    epoch: epoch,
    freeSpace: () async => 1 << 40,
  );

  /// An account that has an import on disk: its queue and one confirmed batch's staged bytes,
  /// written by an earlier run.
  Future<void> seed() async {
    importQueueFileFor(durable).parent.createSync(recursive: true);
    final queue = await ImportQueue.open(
      NativeDatabase(importQueueFileFor(durable)),
      scope,
    );
    final at = DateTime.utc(2026, 1, 1);
    await queue.createBatch(
      id: 'b1',
      owner: scope,
      householdId: 'h1',
      createdAt: at,
      confirmedAt: at,
    );
    await queue.addItem(
      id: 'b1-i',
      batchId: 'b1',
      part: 'single',
      stagedName: 'b1-file',
      displayName: 'b1.jpg',
      mediaType: 'image/jpeg',
      size: 10,
    );
    final epoch = queue.epoch;
    await queue.close();
    await staging.stage(areaOf(epoch), 'b1', ['b1-file']);
  }

  List<String> everything() => [
    for (final e in durable.listSync(recursive: true, followLinks: false))
      if (!e.path.contains('import-owner')) e.path,
  ]..sort();

  List<int> queueBytes() => importQueueFileFor(durable).readAsBytesSync();

  Future<void> eventually(bool Function() done) async {
    final end = DateTime.now().add(const Duration(seconds: 3));
    while (!done() && DateTime.now().isBefore(end)) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
  }

  group('ownership between two engines of one process', () {
    test('the_second_engine_cannot_own_while_the_first_does', () async {
      durable.createSync(recursive: true);
      final other = await engine();
      expect(await other.call('acquire', durable), 'acquired');

      expect(ImportOwner.tryAcquire(durable), isNull);

      expect(await other.call('release', durable), 'released');
      final mine = ImportOwner.tryAcquire(durable);
      expect(mine, isNotNull);
      expect(await other.call('acquire', durable), 'busy');
      mine!.release();
    });

    test('ownership_is_released_on_normal_close', () async {
      durable.createSync(recursive: true);
      final other = await engine();

      final first = ImportOwner.tryAcquire(durable)!;
      expect(await other.call('acquire', durable), 'busy');
      first.release();
      expect(first.isReleased, isTrue);
      expect(await other.call('acquire', durable), 'acquired');
      expect(ImportOwner.tryAcquire(durable), isNull);
      expect(await other.call('release', durable), 'released');

      // The session's end is a normal close too.
      expect(await import.open(), isNotNull);
      expect(await other.call('acquire', durable), 'busy');
      await import.end();
      expect(await other.call('acquire', durable), 'acquired');
    });

    test('one_isolate_shares_its_own_ownership_between_its_users', () async {
      durable.createSync(recursive: true);
      final other = await engine();
      final outer = ImportOwner.tryAcquire(durable)!;
      final inner = ImportOwner.tryAcquire(durable);
      expect(inner, isNotNull, reason: 'the same isolate is one owner');

      inner!.release();
      expect(await other.call('acquire', durable), 'busy');
      outer.release();
      expect(await other.call('acquire', durable), 'acquired');
    });

    test(
      'an_owner_that_is_killed_without_closing_gives_the_account_up',
      () async {
        durable.createSync(recursive: true);
        final other = await engine();
        expect(await other.call('acquire', durable), 'acquired');
        expect(ImportOwner.tryAcquire(durable), isNull);

        await other.kill();

        ImportOwnership? mine;
        await eventually(
          () => (mine = ImportOwner.tryAcquire(durable)) != null,
        );
        expect(mine, isNotNull);
        mine!.release();
      },
    );

    test('a_session_of_the_other_engine_blocks_a_sign_out_here_and_nothing_is_deleted', () async {
      await seed();
      final other = await engine();
      expect(await other.call('acquire', durable), 'acquired');
      final before = everything();
      final queueBefore = queueBytes();

      final result = await ImportSignOut(durable: durable, scope: scope).run();

      expect(result.state, ImportSignOutState.heldElsewhere);
      expect(result.isOwed, isTrue);
      expect(everything(), before, reason: 'no fence, no marker, no deletion');
      expect(queueBytes(), queueBefore);
      expect(importSignOutPending(durable), isFalse);
      expect(
        (await ImportSignOut(
          durable: durable,
          scope: scope,
        ).finishOwed()).state,
        ImportSignOutState.heldElsewhere,
      );
      expect(everything(), before);

      // Retryable: once the other engine lets go, the same pass finishes.
      await other.call('release', durable);
      final retried = await ImportSignOut(durable: durable, scope: scope).run();
      expect(retried.state, ImportSignOutState.clean);
      expect(
        Directory('${durable.path}/import/staging').existsSync()
            ? Directory('${durable.path}/import/staging')
                  .listSync(recursive: true)
                  .whereType<File>()
            : const <File>[],
        isEmpty,
      );
    });

    test(
      'a_sign_out_in_the_other_engine_cannot_delete_what_this_session_stages',
      () async {
        await seed();
        final other = await engine();
        final opened = await import.open();
        expect(opened, isNotNull);
        final epoch = import.queue!.epoch;
        await staging.stage(areaOf(epoch + 1), 'newer', ['newer-file']);
        final before = everything();

        final state = await other.call('signOut', durable, [
          scope.server,
          scope.account,
        ]);

        expect(state, 'heldElsewhere');
        expect(everything(), before);
        expect(importSignOutPending(durable), isFalse);

        await import.end();
        expect(
          await other.call('signOut', durable, [scope.server, scope.account]),
          'clean',
        );
      },
    );

    test(
      'a_session_does_not_open_while_the_other_engine_owns_the_account',
      () async {
        await seed();
        final other = await engine();
        expect(await other.call('acquire', durable), 'acquired');
        final queueBefore = queueBytes();
        final before = everything();

        final watch = Stopwatch()..start();
        expect(await import.open(), isNull);

        expect(
          watch.elapsed,
          lessThan(const Duration(seconds: 2)),
          reason: 'no hang',
        );
        expect(writerOpens, 0);
        expect(queueBytes(), queueBefore);
        expect(everything(), before);
        expect(import.composition, isNull);

        // Fails closed and retryable: the same import opens once the owner is gone.
        await other.call('release', durable);
        expect(await import.open(), isNotNull);
        expect(writerOpens, 1);
      },
    );

    test(
      'an_ownership_refusal_is_told_apart_from_an_import_that_is_closed',
      () async {
        await seed();
        final other = await engine();
        expect(await other.call('acquire', durable), 'acquired');

        expect(await import.tryOpen(), isA<ImportHeldElsewhere>());
        expect(await import.tryOpen(), isA<ImportHeldElsewhere>());
        expect(import.composition, isNull);
        expect(writerOpens, 0);

        await other.call('release', durable);
        final opened = await import.tryOpen();
        expect(opened, isA<ImportOpened>());
        expect((opened as ImportOpened).composition, same(import.composition));
        expect(await import.tryOpen(), isA<ImportOpened>());

        await import.end();
        expect(await import.tryOpen(), isA<ImportClosed>());
      },
    );

    test('a_binding_that_moved_is_closed_and_not_waited_for', () async {
      await seed();
      import = makeImport(stampOf: () => null);

      expect(await import.tryOpen(), isA<ImportClosed>());
      expect(writerOpens, 0);
    });

    test(
      'an_owner_that_cannot_be_opened_is_closed_and_not_waited_for',
      () async {
        await seed();
        Directory('${durable.path}/$importOwnerFolderName/$importOwnerFileName')
            .createSync(recursive: true);

        expect(await import.tryOpen(), isA<ImportClosed>());
      },
    );

    test('a_gate_that_is_not_clean_is_closed_and_not_waited_for', () async {
      await seed();
      final key = session.record.accountKey;
      // An authentication failure waits for a genuine new sign-in: no owner letting go changes it.
      await ledger.beginSignOut(
        key,
        canonicalOrigin(session.record.server).toString(),
        cause: SignOutCause.authFailure,
      );
      final before = everything();

      expect(await import.tryOpen(), isA<ImportClosed>());
      expect(writerOpens, 0);
      expect(everything(), before);
    });

    test('the_gate_says_who_owns_it_and_touches_nothing', () async {
      await seed();
      final other = await engine();
      expect(await other.call('acquire', durable), 'acquired');
      final before = everything();

      final gate = await settleImportGate(
        durable: durable,
        scope: scope,
        accountKey: session.record.accountKey,
        ledger: ledger,
      );

      expect(gate, ImportGate.ownedElsewhere);
      expect(everything(), before);

      await other.call('release', durable);
      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: session.record.accountKey,
          ledger: ledger,
        ),
        ImportGate.clean,
      );
    });

    test(
      'an_account_with_no_import_and_no_owner_makes_nothing_on_disk',
      () async {
        durable.createSync(recursive: true);

        final result = await ImportSignOut(
          durable: durable,
          scope: scope,
        ).run();
        final gate = await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: session.record.accountKey,
          ledger: ledger,
        );

        expect(result.state, ImportSignOutState.absent);
        expect(gate, ImportGate.clean);
        expect(durable.listSync(), isEmpty);
      },
    );

    test(
      'another_os_process_is_refused_and_a_killed_one_gives_the_account_up',
      () async {
        durable.createSync(recursive: true);
        final dart = '${Platform.environment['FLUTTER_ROOT']}/bin/dart';

        Future<Process> holder() => Process.start(dart, [
          'run',
          'test/import/support/hold_owner.dart',
          durable.path,
        ]);
        Future<String> firstLine(Process p) => p.stdout
            .transform(utf8.decoder)
            .transform(const LineSplitter())
            .first;

        final mine = ImportOwner.tryAcquire(durable)!;
        final refused = await holder();
        expect(await firstLine(refused), 'busy');
        await refused.exitCode;
        mine.release();

        final other = await holder();
        expect(await firstLine(other), 'held');
        expect(ImportOwner.tryAcquire(durable), isNull);
        other.kill(ProcessSignal.sigkill);
        await other.exitCode;

        ImportOwnership? taken;
        await eventually(
          () => (taken = ImportOwner.tryAcquire(durable)) != null,
        );
        expect(taken, isNotNull);
        taken!.release();
      },
    );

    test('the_owner_watches_the_import_folder_the_queue_uses', () {
      durable.createSync(recursive: true);
      Directory('${durable.path}/$importQueueFolderName').createSync();
      final none = ImportOwner.tryAcquire(durable, onlyIfImportExists: true)!;
      none.release();
      expect(
        Directory('${durable.path}/$importOwnerFolderName').existsSync(),
        isTrue,
        reason: 'an existing import folder is owned, not skipped',
      );
    });

    test(
      'an_owner_that_has_no_import_yet_still_keeps_every_other_pass_out',
      () async {
        durable.createSync(recursive: true);
        final other = await engine();
        expect(await other.call('acquire', durable), 'acquired');
        expect(
          Directory('${durable.path}/import').existsSync(),
          isFalse,
          reason: 'the owner takes the account before it makes anything',
        );
        final sign = ImportSignOut(durable: durable, scope: scope);

        expect((await sign.run()).state, ImportSignOutState.heldElsewhere);
        expect(
          (await sign.finishOwed()).state,
          ImportSignOutState.heldElsewhere,
        );
        expect(
          await settleImportGate(
            durable: durable,
            scope: scope,
            accountKey: session.record.accountKey,
            ledger: ledger,
          ),
          ImportGate.ownedElsewhere,
        );

        expect(Directory('${durable.path}/import').existsSync(), isFalse);
        expect(importSignOutPending(durable), isFalse);
        await other.call('release', durable);
        expect((await sign.run()).state, ImportSignOutState.absent);
      },
    );

    test(
      'a_pass_without_an_owner_never_runs_even_if_an_import_appears',
      () async {
        durable.createSync(recursive: true);
        final other = await engine();
        var asked = false;

        final result = await ImportSignOut(durable: durable, scope: scope).run(
          stillMine: () async {
            asked = true;
            await other.call('plant', durable);
            return true;
          },
        );

        expect(result.state, ImportSignOutState.absent);
        expect(
          asked,
          isFalse,
          reason: 'nothing of the pass can write or delete',
        );
        await other.call('plant', durable);
        expect(importSignOutPending(durable), isFalse);
      },
    );

    test(
      'the_gate_without_an_owner_acknowledges_nothing_once_an_import_appears',
      () async {
        durable.createSync(recursive: true);
        final other = await engine();
        final owed = await ledger.beginSignOut(
          session.record.accountKey,
          canonicalOrigin(session.record.server).toString(),
          cause: SignOutCause.explicit,
        );
        final probe = _ProbedLedger(ledger, () async {
          await other.call('plant', durable);
          await other.call('release', durable);
        });

        final gate = await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: session.record.accountKey,
          ledger: probe,
        );

        expect(gate, ImportGate.ownedElsewhere);
        expect(
          (await ledger.load()).signOutAttempts[owed.attemptId]?.acknowledged,
          isFalse,
        );
        expect(
          File('${durable.path}/import/staging/b1/file').readAsStringSync(),
          'staged',
        );
      },
    );

    test('the_gate_is_read_again_under_the_writers_ownership', () async {
      durable.createSync(recursive: true);
      final other = await engine();
      final key = session.record.accountKey;
      final probe = _ProbedLedger(ledger, () async {
        // The other engine's import is made, and its sign-out begins and ends, after this
        // engine looked and before it owns the account.
        await other.call('plant', durable);
        await other.call('release', durable);
        await ledger.beginSignOut(
          key,
          canonicalOrigin(session.record.server).toString(),
          cause: SignOutCause.explicit,
        );
      }, once: true);
      import = makeImport(gate: probe);

      expect(await import.open(), isNull);

      expect(writerOpens, 0, reason: 'a stale clean gate made nothing');
      expect(
        File('${durable.path}/import/queue.sqlite').readAsStringSync(),
        'queue',
      );
    });

    test('a_failure_after_the_writer_owns_the_account_gives_it_up', () async {
      durable.createSync(recursive: true);
      final other = await engine();
      var reads = 0;
      var failing = false;
      // The first look has no owner; the second is made under the writer's ownership, and the
      // binding then cannot be read.
      final probe = _ProbedLedger(ledger, () async {
        if (++reads == 2) failing = true;
      });
      import = makeImport(
        gate: probe,
        stampOf: () {
          if (failing) throw StateError('binding unreadable');
          return ImportSessionStamp(
            scope: scope,
            household: 'h1',
            tokenGeneration: 3,
            aclEpoch: 0,
          );
        },
      );

      expect(await import.open(), isNull);

      expect(reads, 2, reason: 'the gate was read again under the writer');
      expect(
        await other.call('acquire', durable),
        'acquired',
        reason: 'no path out of open() keeps the account',
      );
    });

    test('a_refused_sign_out_leaves_no_evidence_so_only_a_new_run_finishes_it', () async {
      await seed();
      final other = await engine();
      await other.call('acquire', durable);
      final sign = ImportSignOut(durable: durable, scope: scope);
      expect((await sign.run()).state, ImportSignOutState.heldElsewhere);
      await other.call('release', durable);
      final before = everything();

      // finishOwed acts only on an intent or fence that stands: there is none.
      expect((await sign.finishOwed()).state, ImportSignOutState.clean);
      expect(everything(), before, reason: 'finishOwed deleted nothing');

      expect((await sign.run()).state, ImportSignOutState.clean);
      expect(
        everything(),
        isNot(before),
        reason: 'run removed the staged copies',
      );
    });

    test('an_unusable_owner_refuses_everyone_and_touches_nothing', () async {
      await seed();
      // A folder where the owner database should be: it cannot be opened.
      Directory('${durable.path}/$importOwnerFolderName/$importOwnerFileName')
          .createSync(recursive: true);
      final before = everything();
      final queueBefore = queueBytes();

      expect(await import.open(), isNull);
      expect(
        (await ImportSignOut(durable: durable, scope: scope).run()).state,
        ImportSignOutState.heldElsewhere,
      );
      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: session.record.accountKey,
          ledger: ledger,
        ),
        ImportGate.ownedElsewhere,
      );

      expect(writerOpens, 0);
      expect(everything(), before);
      expect(queueBytes(), queueBefore);
    });
  });
}

/// A ledger that reads through [_inner] and, after a read, runs [_after] (once, or every time):
/// where a test lets the other engine act between this engine's look and its next step.
final class _ProbedLedger implements ImportGateLedger {
  _ProbedLedger(this._inner, this._after, {this.once = false});

  final AccountSelection _inner;
  final Future<void> Function() _after;
  final bool once;
  var _reads = 0;

  @override
  Future<ImportGateRead> read(
    String accountKey, {
    required bool hasData,
  }) async {
    final read = await _inner.read(accountKey, hasData: hasData);
    if (!once || _reads++ == 0) await _after();
    return read;
  }

  @override
  Future<void> acknowledge(String accountKey, Set<String> attemptIds) =>
      _inner.acknowledge(accountKey, attemptIds);

  @override
  Future<ImportSettled> settleExactly(
    String accountKey,
    Set<String> shown, {
    required Future<void> Function() detach,
  }) => _inner.settleExactly(accountKey, shown, detach: detach);
}

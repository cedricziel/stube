// The way out of an ambiguous account (photos-share-import 2.8, S3): the person asks for the
// unfinished import copies of ONE account to be removed. It runs only when the gate is ambiguous
// and the ledger can be read, only under the account's ownership, and touches nothing else.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/import/import_gate.dart';
import 'package:photos/import/import_owner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/staging_area.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;

import 'composition_support.dart' show compSession;
import 'other_engine_support.dart';
import 'staging_support.dart' as staging;

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late Directory other;
  late File selection;
  late AccountSelection ledger;
  late AccountScope scope;
  final engines = <OtherEngine>[];

  String key() => session.record.accountKey;
  String origin() => canonicalOrigin(session.record.server).toString();

  setUp(() async {
    final made = await compSession((_) async => throw StateError('no refresh'));
    session = made.$1;
    scratch = made.$2;
    durable = Directory('${scratch.path}/durable');
    other = Directory('${scratch.path}/other');
    selection = File('${scratch.path}/selection.json');
    ledger = AccountSelection(selection, log: (_) {});
    scope = backupScopeFor(session.record.server, session.record.accountId);
  });

  tearDown(() async {
    for (final engine in engines) {
      await engine.kill();
    }
    engines.clear();
    await Process.run('chmod', ['-R', '755', scratch.path]);
    await scratch.delete(recursive: true);
  });

  /// An account with an import on disk: its queue, one batch and its staged bytes.
  Future<void> seed(Directory d, AccountScope s) async {
    importQueueFileFor(d).parent.createSync(recursive: true);
    final queue = await ImportQueue.open(
      NativeDatabase(importQueueFileFor(d)),
      s,
    );
    final at = DateTime.utc(2026, 1, 1);
    await queue.createBatch(
      id: 'b1',
      owner: s,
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
    await staging.stage(
      StagingArea(
        root: Directory('${d.path}/import/staging'),
        scope: s,
        epoch: epoch,
        freeSpace: () async => 1 << 40,
      ),
      'b1',
      ['b1-file'],
    );
  }

  // What an account has on disk, without its lock-only owner database.
  List<String> tree(Directory d) => [
    if (d.existsSync())
      for (final e in d.listSync(recursive: true, followLinks: false))
        if (!e.path.contains('/import-owner')) e.path,
  ]..sort();

  // What the person is shown: the entries the offer was made for, as of now.
  Future<Set<String>> offered({ImportGateLedger? using}) async =>
      (await importRecoveryOffer(
        durable: durable,
        accountKey: key(),
        ledger: using ?? ledger,
      ))?.attemptIds ??
      const {};

  Future<ImportRecoveryOutcome> recover({
    ImportGateLedger? using,
    bool Function()? current,
    Set<String>? shown,
  }) async => removeUnfinishedImport(
    durable: durable,
    scope: scope,
    accountKey: key(),
    ledger: using ?? ledger,
    shown: shown ?? await offered(using: using),
    stillCurrent: current ?? () => true,
  );

  Future<ImportGate> gate({ImportGateLedger? using}) => settleImportGate(
    durable: durable,
    scope: scope,
    accountKey: key(),
    ledger: using ?? ledger,
  );

  /// The ledger states that leave an account ambiguous while it has an import.
  final ambiguousStates = <String, Future<void> Function()>{
    'begun': () async =>
        ledger.beginSignOut(key(), origin(), cause: SignOutCause.explicit),
    'partial': () async {
      final a = await ledger.beginSignOut(
        key(),
        origin(),
        cause: SignOutCause.explicit,
      );
      await ledger.updateSignOutStatus(a, SignOutRecoveryStatus.secret);
    },
    'blocked': () async => selection.writeAsStringSync(
      '{"signOutAttempts":[{"attemptId":"b","accountKey":"KEY","server":"ORIGIN","cause":"explicit","outcome":"blocked"}]}'
          .replaceAll('KEY', key())
          .replaceAll('ORIGIN', origin()),
    ),
    'unknown cause': () async => selection.writeAsStringSync(
      '{"signOutAttempts":[{"attemptId":"u","accountKey":"KEY","server":"ORIGIN","outcome":"completed"}]}'
          .replaceAll('KEY', key())
          .replaceAll('ORIGIN', origin()),
    ),
    'damaged entry': () async =>
        selection.writeAsStringSync('{"signOutAttempts":["garbage"]}'),
  };

  group('the offer', () {
    for (final state in ambiguousStates.entries) {
      test('is_made_for_an_ambiguous_account_(${state.key})', () async {
        await seed(durable, scope);
        await state.value();

        final offer = await importRecoveryOffer(
          durable: durable,
          accountKey: key(),
          ledger: ledger,
        );

        expect(offer, isNotNull);
        expect(offer!.attemptIds, isNotEmpty);
      });
    }

    test('is_made_for_a_marker_no_entry_explains_with_no_entries', () async {
      await seed(durable, scope);
      await recordSignOutIntent(durable);

      final offer = await importRecoveryOffer(
        durable: durable,
        accountKey: key(),
        ledger: ledger,
      );

      expect(offer, isNotNull);
      expect(offer!.attemptIds, isEmpty);
    });

    test('is_not_made_when_there_is_nothing_to_recover_from', () async {
      Future<ImportRecoveryOffer?> offer() => importRecoveryOffer(
        durable: durable,
        accountKey: key(),
        ledger: ledger,
      );
      expect(await offer(), isNull, reason: 'no import on disk');
      await seed(durable, scope);
      expect(await offer(), isNull, reason: 'clean');
      await ledger.beginSignOut(
        key(),
        origin(),
        cause: SignOutCause.authFailure,
      );
      expect(await offer(), isNull, reason: 'a sign-in is awaited, work kept');
      final unreadable = AccountSelection(
        selection,
        log: (_) {},
        readFile: (_) async => throw const FileSystemException('transient'),
      );
      expect(
        await importRecoveryOffer(
          durable: durable,
          accountKey: key(),
          ledger: unreadable,
        ),
        isNull,
        reason: 'unknown is not offered',
      );
    });
  });

  group('removing the unfinished import of an ambiguous account', () {
    test('a_newer_attempt_since_the_offer_is_never_cleared', () async {
      await seed(durable, scope);
      await ambiguousStates['begun']!();
      final shown = await offered();
      // A newer sign-out attempt of the same account begins after the person was shown the offer.
      final newer = await ledger.beginSignOut(
        key(),
        origin(),
        cause: SignOutCause.explicit,
      );
      final before = tree(durable);

      expect(await recover(shown: shown), ImportRecoveryOutcome.changed);

      expect(tree(durable), before, reason: 'nothing was removed');
      final open = await ledger.openEntries(key());
      expect(open, contains(newer.marker.attemptId));
      expect(open.length, 2, reason: 'neither entry was acknowledged');
    });

    test(
      'an_entry_settled_since_the_offer_is_not_a_reason_to_remove',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        final shown = await offered();
        await ledger.acknowledge(key(), shown);
        final before = tree(durable);

        expect(await recover(shown: shown), ImportRecoveryOutcome.notNeeded);
        expect(tree(durable), before);
      },
    );

    for (final state in ambiguousStates.entries) {
      test('clears_the_account_and_only_that_account_(${state.key})', () async {
        await seed(durable, scope);
        await seed(
          other,
          const AccountScope(server: 'https://photos.example', account: 'bea'),
        );
        await state.value();
        final kept = tree(other);
        expect(await gate(), ImportGate.ambiguous);

        expect(await recover(), ImportRecoveryOutcome.cleared);

        expect(
          Directory('${durable.path}/import').existsSync(),
          isFalse,
          reason: 'the queue and every staged copy are gone',
        );
        expect(tree(other), kept, reason: 'another account is untouched');
        expect(await gate(), ImportGate.clean);
      });
    }

    test('clears_a_marker_no_ledger_entry_explains', () async {
      await seed(durable, scope);
      await recordSignOutIntent(durable);
      expect(await gate(), ImportGate.ambiguous);

      expect(await recover(), ImportRecoveryOutcome.cleared);

      expect(importSignOutPending(durable), isFalse);
      expect(await gate(), ImportGate.clean);
    });

    test('removes_nothing_when_the_ledger_cannot_be_read', () async {
      await seed(durable, scope);
      final before = tree(durable);
      final unreadable = AccountSelection(
        selection,
        log: (_) {},
        readFile: (_) async => throw const FileSystemException('transient'),
      );

      expect(
        await recover(using: unreadable),
        ImportRecoveryOutcome.cannotCheck,
      );
      expect(tree(durable), before);
    });

    test('removes_nothing_when_the_gate_is_not_ambiguous', () async {
      await seed(durable, scope);
      final before = tree(durable);
      // Nothing owed: clean.
      expect(await recover(), ImportRecoveryOutcome.notNeeded);
      expect(tree(durable), before);

      // A server refusal keeps the work for a genuine sign-in: never removed here.
      await ledger.beginSignOut(
        key(),
        origin(),
        cause: SignOutCause.authFailure,
      );
      expect(await gate(), ImportGate.waitForSignIn);
      expect(await recover(), ImportRecoveryOutcome.notNeeded);
      expect(tree(durable), before);
    });

    test(
      'removes_nothing_while_this_isolate_or_another_engine_owns_the_account',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        final before = tree(durable);

        final mine = ImportOwner.tryAcquire(durable)!;
        expect(await recover(), ImportRecoveryOutcome.inUse);
        mine.release();
        expect(
          tree(durable.parent.listSync().isEmpty ? durable : durable),
          before,
        );

        final engine = await OtherEngine.start();
        engines.add(engine);
        expect(await engine.call('acquire', durable), 'acquired');
        expect(await recover(), ImportRecoveryOutcome.inUse);
        expect(tree(durable), before);

        await engine.call('release', durable);
        expect(await recover(), ImportRecoveryOutcome.cleared);
      },
    );

    test('removes_nothing_when_the_session_changed', () async {
      await seed(durable, scope);
      await ambiguousStates['begun']!();
      final before = tree(durable);

      expect(
        await recover(current: () => false),
        ImportRecoveryOutcome.changed,
      );
      expect(tree(durable), before);

      // It moves on while the ledger is read.
      var asked = 0;
      expect(
        await recover(current: () => ++asked < 2),
        ImportRecoveryOutcome.changed,
      );
      expect(tree(durable), before);
    });

    test(
      'a_delete_that_fails_is_reported_and_swept_on_the_next_look',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        // A staged folder that cannot be emptied.
        Iterable<FileSystemEntity> detachedStaging() => durable
            .listSync(followLinks: false)
            .where((e) => e.path.contains('/import-removed-'));
        await Process.run('chmod', [
          '-R',
          '555',
          '${durable.path}/import/staging',
        ]);

        expect(await recover(), ImportRecoveryOutcome.failed);

        expect(Directory('${durable.path}/import').existsSync(), isFalse);
        expect(detachedStaging(), hasLength(1), reason: 'it holds the copies');
        expect(discardedImportsExist(durable), isTrue);
        // Nothing reads the leftover as import data; the account is not blocked by it.
        expect(importFolderHasData(durable), isFalse);
        expect(await gate(), ImportGate.clean);
        expect(discardedImportsExist(durable), isTrue, reason: 'still locked');

        await Process.run('chmod', ['-R', '755', detachedStaging().first.path]);
        expect(await gate(), ImportGate.clean);
        expect(discardedImportsExist(durable), isFalse, reason: 'swept');
      },
    );

    test('a_link_inside_the_import_is_removed_and_never_followed', () async {
      await seed(durable, scope);
      await ambiguousStates['begun']!();
      final outside = Directory('${scratch.path}/outside')..createSync();
      File('${outside.path}/precious').writeAsStringSync('original');
      Link('${durable.path}/import/staging/link').createSync(outside.path);

      expect(await recover(), ImportRecoveryOutcome.cleared);

      expect(File('${outside.path}/precious').readAsStringSync(), 'original');
      expect(Directory('${durable.path}/import').existsSync(), isFalse);
    });
  });

  group('removal is one locked step', () {
    Future<String> otherSignsOut(OtherEngine engine) =>
        engine.call('beginSignOut', durable, [selection.path, key(), origin()]);

    test(
      'a_sign_out_begun_by_another_engine_before_the_step_removes_nothing',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        final shown = await offered();
        final engine = await OtherEngine.start();
        engines.add(engine);
        final before = tree(durable);
        final racing = _RaceLedger(
          ledger,
          beforeSettle: () async =>
              expect(await otherSignsOut(engine), 'begun'),
        );

        expect(
          await recover(using: racing, shown: shown),
          ImportRecoveryOutcome.changed,
        );

        expect(tree(durable), before, reason: 'nothing was removed');
        expect((await ledger.openEntries(key())).length, 2);
        expect(
          (await ledger.openEntries(key())).containsAll(shown),
          isTrue,
          reason: 'neither entry was acknowledged',
        );
      },
    );

    test(
      'a_sign_out_begun_while_the_step_holds_the_lock_waits_and_stays_open',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        final shown = await offered();
        final engine = await OtherEngine.start();
        engines.add(engine);
        late Future<String> theirs;
        final racing = _RaceLedger(
          ledger,
          insideDetach: () async {
            theirs = otherSignsOut(engine);
            // It is blocked on the ledger's lock for as long as the step runs.
            await Future<void>.delayed(const Duration(milliseconds: 300));
            expect(
              await Future.any([theirs, Future<String>.value('waiting')]),
              'waiting',
            );
          },
        );

        expect(
          await recover(using: racing, shown: shown),
          ImportRecoveryOutcome.cleared,
        );

        expect(await theirs, 'begun');
        expect(Directory('${durable.path}/import').existsSync(), isFalse);
        final open = await ledger.openEntries(key());
        expect(open.length, 1, reason: 'only their newer entry is open');
        expect(open.intersection(shown), isEmpty);
      },
    );

    test(
      'a_crash_between_the_rename_and_the_delete_is_swept_under_the_owner',
      () async {
        await seed(durable, scope);
        // What a removal that was killed after detaching leaves: the renamed folder, no import.
        final left = Directory('${durable.path}/import')
            .renameSync('${durable.path}/import-removed-0123456789abcdef');
        final outside = Directory('${scratch.path}/outside')..createSync();
        File('${outside.path}/precious').writeAsStringSync('original');
        Link('${left.path}/staging/link').createSync(outside.path);
        expect(discardedImportsExist(durable), isTrue);
        expect(
          importFolderHasData(durable),
          isFalse,
          reason: 'not import data',
        );

        // Another engine owns the account: the sweep waits.
        final engine = await OtherEngine.start();
        engines.add(engine);
        await engine.call('acquire', durable);
        expect(await gate(), ImportGate.ownedElsewhere);
        expect(left.existsSync(), isTrue);
        await engine.call('release', durable);

        expect(await gate(), ImportGate.clean);

        expect(left.existsSync(), isFalse);
        expect(File('${outside.path}/precious').readAsStringSync(), 'original');
      },
    );

    test('a_lookalike_name_is_not_swept', () async {
      await seed(durable, scope);
      Directory('${durable.path}/import-removed-notmine').createSync();
      Directory('${durable.path}/import-removed-0123456789abcdeg').createSync();
      expect(discardedImportsExist(durable), isFalse);
      await gate();
      expect(
        Directory('${durable.path}/import-removed-notmine').existsSync(),
        isTrue,
      );
    });

    test(
      'an_acknowledgement_that_fails_after_the_detach_ends_clean_next_time',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        var failing = true;
        final flaky = AccountSelection(
          selection,
          log: (_) {},
          writeFile: (file, contents) async {
            if (failing) throw const FileSystemException('disk full');
            await file.writeAsString(contents);
          },
        );

        expect(
          await recover(using: flaky, shown: await offered()),
          ImportRecoveryOutcome.failed,
        );

        expect(Directory('${durable.path}/import').existsSync(), isFalse);
        expect(
          discardedImportsExist(durable),
          isFalse,
          reason: 'deleted anyway',
        );
        expect(
          await ledger.openEntries(key()),
          isNotEmpty,
          reason: 'still open',
        );
        failing = false;
        expect(await gate(), ImportGate.clean, reason: 'no data: settled');
        expect(await ledger.openEntries(key()), isEmpty);
      },
    );

    test('a_newer_explicit_sign_out_that_completes_after_the_offer_is_left_to_the_gate', () async {
      await seed(durable, scope);
      await ambiguousStates['begun']!();
      final shown = await offered();
      final newer = await ledger.beginSignOut(
        key(),
        origin(),
        cause: SignOutCause.explicit,
      );
      await ledger.updateSignOutStatus(newer, SignOutRecoveryStatus.cache);
      final before = tree(durable);
      final open = await ledger.openEntries(key());

      expect(await recover(shown: shown), ImportRecoveryOutcome.notNeeded);

      expect(tree(durable), before, reason: 'the owed cleanup was not run');
      expect(
        await ledger.openEntries(key()),
        open,
        reason: 'nothing acknowledged',
      );
    });
  });

  group('the sign-out marker', () {
    tearDown(() {
      signOutIntentFault = null;
      forgetUnrecordedSignOutIntents();
    });

    test('one_kept_only_in_memory_is_cleared_with_the_removal', () async {
      await seed(durable, scope);
      await ambiguousStates['begun']!();
      signOutIntentFault = (op) async {
        if (op == 'write') throw const FileSystemException('storage');
      };
      await recordSignOutIntent(durable);
      signOutIntentFault = null;
      expect(importSignOutPending(durable), isTrue);
      expect(
        File('${durable.path}/import/sign-out.intent').existsSync(),
        isFalse,
      );

      expect(await recover(), ImportRecoveryOutcome.cleared);

      expect(importSignOutPending(durable), isFalse);
      expect(await gate(), ImportGate.clean);
      expect(await offered(), isEmpty);
      expect(
        await importRecoveryOffer(
          durable: durable,
          accountKey: key(),
          ledger: ledger,
        ),
        isNull,
      );
    });

    test('one_kept_only_in_memory_with_no_entry_is_cleared_too', () async {
      await seed(durable, scope);
      signOutIntentFault = (op) async {
        if (op == 'write') throw const FileSystemException('storage');
      };
      await recordSignOutIntent(durable);
      signOutIntentFault = null;
      expect(await gate(), ImportGate.ambiguous);

      expect(await recover(), ImportRecoveryOutcome.cleared);

      expect(importSignOutPending(durable), isFalse);
      expect(await gate(), ImportGate.clean);
    });

    test(
      'one_on_disk_goes_with_the_folder_and_leaves_the_gate_clean',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        await recordSignOutIntent(durable);
        expect(
          File('${durable.path}/import/sign-out.intent').existsSync(),
          isTrue,
        );

        expect(await recover(), ImportRecoveryOutcome.cleared);

        expect(importSignOutPending(durable), isFalse);
        expect(await gate(), ImportGate.clean);
        expect(
          await importRecoveryOffer(
            durable: durable,
            accountKey: key(),
            ledger: ledger,
          ),
          isNull,
        );
      },
    );
  });
}

/// A ledger that reads and acknowledges through [_inner] and lets a test act around the one
/// locked step of a removal: [beforeSettle] runs right before it starts, [insideDetach] while the
/// step holds the ledger's lock (before the folder is detached).
final class _RaceLedger implements ImportGateLedger {
  _RaceLedger(this._inner, {this.beforeSettle, this.insideDetach});

  final AccountSelection _inner;
  final Future<void> Function()? beforeSettle;
  final Future<void> Function()? insideDetach;

  @override
  Future<ImportGateRead> read(String accountKey, {required bool hasData}) =>
      _inner.read(accountKey, hasData: hasData);

  @override
  Future<void> acknowledge(String accountKey, Set<String> attemptIds) =>
      _inner.acknowledge(accountKey, attemptIds);

  @override
  Future<ImportSettled> settleExactly(
    String accountKey,
    Set<String> shown, {
    required Future<void> Function() detach,
  }) async {
    await beforeSettle?.call();
    return _inner.settleExactly(
      accountKey,
      shown,
      detach: () async {
        await insideDetach?.call();
        await detach();
      },
    );
  }
}

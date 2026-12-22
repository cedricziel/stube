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
  Future<Set<String>> offered({AccountSelection? using}) async =>
      (await importRecoveryOffer(
        durable: durable,
        accountKey: key(),
        ledger: using ?? ledger,
      ))?.attemptIds ??
      const {};

  Future<ImportRecoveryOutcome> recover({
    AccountSelection? using,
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

  Future<ImportGate> gate({AccountSelection? using}) => settleImportGate(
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
      'a_failed_removal_keeps_the_gate_closed_and_can_be_tried_again',
      () async {
        await seed(durable, scope);
        await ambiguousStates['begun']!();
        // A staged folder that cannot be emptied.
        final locked = Directory('${durable.path}/import/staging');
        await Process.run('chmod', ['-R', '555', locked.path]);

        expect(await recover(), ImportRecoveryOutcome.failed);
        expect(await gate(), ImportGate.ambiguous);

        await Process.run('chmod', ['-R', '755', locked.path]);
        expect(await recover(), ImportRecoveryOutcome.cleared);
        expect(await gate(), ImportGate.clean);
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
}

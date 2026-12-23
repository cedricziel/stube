import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_owner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';

// Design D14, task 3.3: whether a share can be taken at all is decided before
// any byte is copied, again at confirmation and again at adoption. A failure
// before confirmation deletes what was staged; a confirmed batch is deleted
// only for an explicit sign-out and is parked, never deleted, for another
// household.
const _h1 = EligibleAccount(scope: ada, household: 'h1');
const _h2 = EligibleAccount(scope: ada, household: 'h2');

EligibilityView _view({
  List<EligibleAccount> accounts = const [_h1],
  Set<AccountScope> unbound = const {},
  Set<AccountScope> signedOut = const {},
  bool moduleOn = true,
  int generation = 1,
}) => EligibilityView(
  accounts: accounts,
  unbound: unbound,
  signedOut: signedOut,
  photosModuleOn: moduleOn,
  generation: generation,
);

/// What the app knows, as a test sets it; a call can be held.
final class _Reader {
  EligibilityRead? answer = _view();
  int calls = 0;
  bool throws = false;
  final List<Completer<EligibilityRead>> _holds = [];

  Completer<EligibilityRead> hold() {
    final c = Completer<EligibilityRead>();
    _holds.add(c);
    return c;
  }

  Future<EligibilityRead> call() {
    calls++;
    if (throws) return Future.error(StateError('unreadable'));
    return _holds.isEmpty ? Future.value(answer) : _holds.removeAt(0).future;
  }
}

void main() {
  late Rig rig;
  late _Reader reader;
  late ShareGate gate;
  var opened = 0;

  IncomingItem item(String id) => IncomingItem(
    id: id,
    displayName: 'IMG_$id.jpg',
    mediaType: 'image/jpeg',
    part: 'single',
    size: 10,
    open: () {
      opened++;
      return Stream.value(List<int>.filled(10, 7));
    },
  );

  setUp(() async {
    opened = 0;
    rig = await Rig.open();
    reader = _Reader();
    gate = ShareGate(read: reader.call, area: rig.area, queue: rig.queue);
  });
  tearDown(() async {
    await rig.dispose();
    rig.stagingWorld.dispose();
  });

  Future<StageOutcome> stage([String id = 'b1', ShareGate? g]) =>
      (g ?? gate).stage(id, _h1, 1, [item('1'), item('2')]);

  void expectNothingStagedOrSent() {
    expect(opened, 0, reason: 'no shared file opened');
    expect(rig.area.accountDirectory.existsSync(), isFalse);
    expect(rig.uploads.calls, isEmpty);
    expect(rig.files.claims, isEmpty);
  }

  Future<void> expectRefused(Eligibility e, Ineligible reason) async {
    expect(e, isA<NotEligible>());
    expect((e as NotEligible).reason, reason);
    final out = await stage();
    expect(out, isA<StageRefused>());
    expect((out as StageRefused).reason, reason);
    expectNothingStagedOrSent();
    expect(await rig.queue.batch('b1'), isNull);
  }

  group('before any copy', () {
    test('no_account_stages_nothing_and_sends_nothing', () async {
      reader.answer = _view(accounts: const []);
      await expectRefused(await gate.check(), Ineligible.noAccount);
    });

    test('no_household_bound_session_is_not_eligible', () async {
      reader.answer = _view(accounts: const [], unbound: {ada});
      await expectRefused(await gate.check(), Ineligible.noHousehold);
    });

    test('photos_module_off_stages_nothing', () async {
      reader.answer = _view(moduleOn: false);
      await expectRefused(await gate.check(), Ineligible.moduleOff);
      reader.answer = ShareSnapshot(
        schema: 1,
        writtenAt: DateTime.utc(2026, 3, 1),
        generation: 1,
        accounts: const [SnapshotAccount(scope: ada, household: 'h1')],
        photosModuleOn: false,
      ).read(DateTime.utc(2026, 3, 1));
      await expectRefused(await gate.check(), Ineligible.moduleOff);
    });

    test(
      'a_session_with_a_household_is_eligible_and_copies_after_the_check',
      () async {
        final e = await gate.check();
        expect(e, isA<Eligible>());
        expect((e as Eligible).accounts, [_h1]);
        expect(e.generation, 1);
        final out = await stage();
        expect(out, isA<Staged>());
        expect(opened, 2);
        expect(reader.calls, 2, reason: 'asked before the copy, not cached');
      },
    );

    test('a_generation_that_moved_since_the_check_copies_nothing', () async {
      reader.answer = _view(generation: 2);
      final out = await gate.stage('b1', _h1, 1, [item('1')]);
      expect((out as StageRefused).reason, Ineligible.generationChanged);
      expectNothingStagedOrSent();
    });

    test('an_account_that_was_not_offered_is_not_copied_for', () async {
      reader.answer = _view(accounts: const [_h2]);
      final out = await gate.stage('b1', _h1, 1, [item('1')]);
      expect((out as StageRefused).reason, Ineligible.householdChanged);
      expectNothingStagedOrSent();
    });

    test('a_reader_that_cannot_answer_copies_nothing', () async {
      reader.throws = true;
      await expectRefused(await gate.check(), Ineligible.unavailable);
    });
  });

  group('the iOS snapshot', () {
    final now = DateTime.utc(2026, 3, 8, 12);
    ShareSnapshot snap({
      int schema = 1,
      Duration age = const Duration(hours: 1),
      List<SnapshotAccount> accounts = const [
        SnapshotAccount(scope: ada, household: 'h1'),
      ],
    }) => ShareSnapshot(
      schema: schema,
      writtenAt: now.subtract(age),
      generation: 4,
      accounts: accounts,
    );

    Future<void> refused(
      Future<EligibilityRead> read,
      Ineligible reason,
    ) async {
      reader.answer = await read;
      await expectRefused(await gate.check(), reason);
    }

    test('missing_snapshot_is_not_eligible', () async {
      await refused(
        readSnapshot(() async => null, now),
        Ineligible.snapshotMissing,
      );
    });

    test('an_unreadable_snapshot_is_not_eligible', () async {
      await refused(
        readSnapshot(() async => throw const FormatException(), now),
        Ineligible.snapshotUnreadable,
      );
    });

    test('stale_snapshot_is_not_eligible', () async {
      await refused(
        readSnapshot(
          () async => snap(age: const Duration(days: 30, seconds: 1)),
          now,
        ),
        Ineligible.snapshotStale,
      );
      reader.answer = await readSnapshot(
        () async => snap(age: const Duration(days: 30)),
        now,
      );
      expect(await gate.check(), isA<Eligible>(), reason: '30 days is allowed');
      reader.answer = await readSnapshot(
        () async => snap(age: const Duration(days: 8)),
        now,
      );
      expect(
        await gate.check(),
        isA<Eligible>(),
        reason: 'a week and a day is no reason to turn a share away',
      );
    });

    test('newer_schema_snapshot_is_not_eligible', () async {
      await refused(
        readSnapshot(() async => snap(schema: 2), now),
        Ineligible.snapshotNewerSchema,
      );
    });

    test('empty_snapshot_is_not_eligible', () async {
      await refused(
        readSnapshot(() async => snap(accounts: const []), now),
        Ineligible.snapshotEmpty,
      );
      await refused(
        readSnapshot(
          () async => snap(
            accounts: const [SnapshotAccount(scope: ada, household: null)],
          ),
          now,
        ),
        Ineligible.snapshotEmpty,
      );
    });

    test('an_invalid_schema_is_not_eligible', () async {
      for (final schema in [0, -1]) {
        await refused(
          readSnapshot(() async => snap(schema: schema), now),
          Ineligible.snapshotUnreadable,
        );
      }
    });

    test('empty_household_ids_are_not_eligible', () async {
      for (final blank in ['', '   ', '\t']) {
        await refused(
          readSnapshot(
            () async => snap(
              accounts: [SnapshotAccount(scope: ada, household: blank)],
            ),
            now,
          ),
          Ineligible.snapshotEmpty,
        );
      }
    });

    test('a_fresh_snapshot_carries_its_generation_and_households', () async {
      reader.answer = await readSnapshot(() async => snap(), now);
      final e = await gate.check() as Eligible;
      expect(e.accounts, [_h1]);
      expect(e.generation, 4);
    });
  });

  test('a_blank_household_id_in_the_session_is_not_a_household', () async {
    for (final blank in ['', '  ']) {
      reader.answer = _view(
        accounts: [EligibleAccount(scope: ada, household: blank)],
      );
      await expectRefused(await gate.check(), Ineligible.noHousehold);
    }
  });

  group('the pick is bound to the staged batch', () {
    test(
      'confirm_marks_the_bytes_with_the_household_they_were_staged_for',
      () async {
        reader.answer = _view(accounts: const [_h1, _h2]);
        final share = (await stage() as Staged).share;

        expect(await gate.confirm(share), isA<Confirmed>());

        final manifest = (await rig.area.batch('b1'))!.manifest;
        expect(
          manifest.householdId,
          'h1',
          reason: 'not an equally eligible h2',
        );
      },
    );

    test(
      'another_accounts_gate_refuses_the_share_and_touches_both_batches',
      () async {
        final other = await Rig.open(scope: grace);
        addTearDown(other.dispose);
        addTearDown(other.stagingWorld.dispose);
        const graceHome = EligibleAccount(scope: grace, household: 'h1');
        final both = _view(accounts: const [_h1, graceHome]);
        reader.answer = both;
        final share = (await stage() as Staged).share;
        final theirs = ShareGate(
          read: () async => both,
          area: other.area,
          queue: other.queue,
        );
        await theirs.stage('b1', graceHome, 1, [item('7')]);

        final out = await theirs.confirm(share);

        expect((out as ConfirmRefused).reason, Ineligible.stagedMismatch);
        expect(out.deleted, isFalse);
        for (final r in [rig, other]) {
          final staged = (await r.area.batch('b1'))!;
          expect(staged.manifest.phase, StagingPhase.unconfirmed);
          expect(staged.manifest.householdId, isNull);
        }
      },
    );

    test(
      'the_same_account_id_on_another_server_is_another_destination',
      () async {
        const otherServer = AccountScope(
          server: 'https://other.example',
          account: 'ada',
        );
        const there = EligibleAccount(scope: otherServer, household: 'h1');
        final other = await Rig.open(scope: otherServer);
        addTearDown(other.dispose);
        addTearDown(other.stagingWorld.dispose);
        // Only the account on the first server is signed in.
        final out = await ShareGate(
          read: reader.call,
          area: other.area,
          queue: other.queue,
        ).stage('b1', there, 1, [item('1')]);

        expect((out as StageRefused).reason, Ineligible.noAccount);
        expect(opened, 0);
        expect(other.area.accountDirectory.existsSync(), isFalse);

        final share = (await stage() as Staged).share;
        final confirmedThere = await ShareGate(
          read: () async => _view(accounts: const [_h1, there]),
          area: other.area,
          queue: other.queue,
        ).confirm(share);
        expect(
          (confirmedThere as ConfirmRefused).reason,
          Ineligible.stagedMismatch,
        );
        expect(
          (await rig.area.batch('b1'))!.manifest.phase,
          StagingPhase.unconfirmed,
        );
      },
    );

    test('a_newer_instance_of_the_batch_id_is_not_the_staged_one', () async {
      final share = (await stage() as Staged).share;
      await rig.area.deleteBatch('b1');
      rig.stagingWorld.advance(const Duration(minutes: 1));
      await rig.area.stageShare('b1', [item('9')]);

      final out = await gate.confirm(share);

      expect((out as ConfirmRefused).reason, Ineligible.stagedMismatch);
      expect(out.deleted, isFalse);
      final theirs = (await rig.area.batch('b1'))!;
      expect(theirs.manifest.phase, StagingPhase.unconfirmed);
      expect(await rig.area.stagedBytes(), 10);
    });
  });

  group('one decision at a time', () {
    test('competing_confirms_have_one_winner', () async {
      final share = (await stage() as Staged).share;

      final results = await Future.wait([
        gate.confirm(share),
        gate.confirm(share),
      ]);

      expect(results.whereType<Confirmed>(), hasLength(1));
      final loser = results.whereType<ConfirmRefused>().single;
      expect(loser.reason, Ineligible.alreadyDecided);
      expect(loser.deleted, isFalse);
      final staged = (await rig.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.confirmed);
      expect(await rig.area.stagedBytes(), 20);
    });

    test(
      'a_late_refusal_cannot_delete_bytes_confirmed_in_the_meantime',
      () async {
        final share = (await stage() as Staged).share;
        final late = reader.hold();
        final refusal = gate.confirm(share);
        await Future<void>.delayed(Duration.zero);
        expect(await gate.confirm(share), isA<Confirmed>());

        late.complete(_view(accounts: const []));

        final out = await refusal;
        expect((out as ConfirmRefused).reason, Ineligible.alreadyDecided);
        expect(out.deleted, isFalse);
        expect(await rig.area.stagedBytes(), 20);
      },
    );

    test('confirm_and_refuse_on_one_batch_never_both_win', () async {
      final share = (await stage() as Staged).share;
      final refusing = ShareGate(
        read: () async => _view(accounts: const [_h2]),
        area: rig.area,
        queue: rig.queue,
      );

      final results = await Future.wait([
        refusing.confirm(share),
        gate.confirm(share),
      ]);

      final staged = await rig.area.batch('b1');
      final refusal = results[0] as ConfirmRefused;
      if (results[1] is Confirmed) {
        expect(refusal.deleted, isFalse);
        expect(staged!.manifest.phase, StagingPhase.confirmed);
        expect(await rig.area.stagedBytes(), 20);
      } else {
        expect(refusal.deleted, isTrue);
        expect(staged, isNull);
        expect((results[1] as ConfirmRefused).deleted, isFalse);
      }
    });
  });

  group('every file is created behind the fence', () {
    test(
      'a_fence_that_says_no_before_the_first_file_creates_nothing',
      () async {
        await expectLater(
          rig.area.stageShare('b1', [item('1')], mayCreate: () async => false),
          throwsA(isA<StagingFenced>()),
        );
        expect(opened, 0);
        expect(rig.area.accountDirectory.existsSync(), isFalse);
      },
    );

    test(
      'a_fence_that_appears_between_files_removes_what_was_created',
      () async {
        var asked = 0;
        await expectLater(
          rig.area.stageShare(
            'b1',
            [item('1'), item('2'), item('3')],
            // before the batch, before file 1, after file 1's space read,
            // before file 2: no.
            mayCreate: () async => ++asked < 4,
          ),
          throwsA(isA<StagingFenced>()),
        );
        expect(opened, 1, reason: 'file 2 and 3 never opened');
        expect(await rig.area.batch('b1'), isNull);
        expect(await rig.area.stagedBytes(), 0);
      },
    );

    test('the_fence_is_asked_again_before_the_batch_is_marked', () async {
      var asked = 0;
      await expectLater(
        rig.area.stageShare('b1', [
          item('1'),
        ], mayCreate: () async => ++asked < 3),
        throwsA(isA<StagingFenced>()),
      );
      expect(await rig.area.batch('b1'), isNull);
    });
  });

  group('adoption refuses a queue that is not the batch\'s', () {
    Future<void> confirmedBatch() async {
      await staging.stage(rig.area, 'b1', ['1', '2']);
      await (await rig.area.batch('b1'))!.confirm(householdId: 'h1');
    }

    test(
      'a_queue_of_another_account_is_refused_before_a_signed_out_deletion',
      () async {
        final other = await Rig.open(scope: grace);
        addTearDown(other.dispose);
        addTearDown(other.stagingWorld.dispose);
        await confirmedBatch();
        reader.answer = _view(accounts: const [], signedOut: {ada});

        expect(await gate.adopt('b1', other.queue), Adoption.stale);

        expect(await rig.area.batch('b1'), isNotNull);
        expect(await other.queue.batch('b1'), isNull);
      },
    );

    test('a_batch_without_a_usable_household_adopts_nothing', () async {
      await staging.stage(rig.area, 'b1', ['1', '2']);
      await (await rig.area.batch('b1'))!.confirm(householdId: '  ');

      expect(await gate.adopt('b1', rig.queue), Adoption.waiting);

      expect(await rig.queue.batch('b1'), isNull);
      expect(await rig.area.stagedBytes(), 20);
    });

    test('a_blank_household_in_the_session_parks_the_batch', () async {
      await confirmedBatch();
      reader.answer = _view(
        accounts: const [EligibleAccount(scope: ada, household: ' ')],
      );

      expect(await gate.adopt('b1', rig.queue), Adoption.parked);
    });
  });

  group('at confirmation', () {
    late StagedShare share;

    Future<void> picked() async {
      final out = await stage();
      share = (out as Staged).share;
      expect(await rig.area.stagedBytes(), 20);
    }

    Future<ConfirmRefused> confirmRefused(Ineligible reason) async {
      final out = await gate.confirm(share);
      expect(out, isA<ConfirmRefused>());
      final refused = out as ConfirmRefused;
      expect(refused.reason, reason);
      expect(refused.deleted, isTrue);
      expect(await rig.area.stagedBytes(), 0, reason: 'bytes deleted at once');
      expect(await rig.area.batch('b1'), isNull);
      expect(await rig.queue.batch('b1'), isNull, reason: 'nothing adopted');
      return refused;
    }

    test('an_unchanged_session_confirms_for_its_household', () async {
      await picked();
      expect(await gate.confirm(share), isA<Confirmed>());
      final staged = (await rig.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.confirmed);
      expect(staged.manifest.householdId, 'h1');
    });

    test('signed_out_after_the_pick_before_confirmation_adopts_nothing_and_deletes_the_staged_bytes', () async {
      await picked();
      reader.answer = _view(accounts: const [], signedOut: {ada});
      await confirmRefused(Ineligible.signedOut);
    });

    test('household_changed_after_the_pick_before_confirmation_adopts_nothing_and_deletes_the_unconfirmed_bytes', () async {
      await picked();
      reader.answer = _view(accounts: const [_h2]);
      await confirmRefused(Ineligible.householdChanged);
    });

    test(
      'snapshot_generation_change_after_the_pick_blocks_confirmation',
      () async {
        await picked();
        reader.answer = _view(generation: 2);
        await confirmRefused(Ineligible.generationChanged);
      },
    );

    test(
      'the_module_going_off_or_an_unreadable_check_also_fails_closed',
      () async {
        await picked();
        reader.answer = _view(moduleOn: false);
        await confirmRefused(Ineligible.moduleOff);
      },
    );

    test(
      'an_unreadable_check_fails_closed_and_deletes_the_unconfirmed_bytes',
      () async {
        await picked();
        reader.throws = true;
        await confirmRefused(Ineligible.unavailable);
      },
    );

    test(
      'a_late_failed_check_never_deletes_a_batch_that_is_already_confirmed',
      () async {
        await picked();
        final late = reader.hold();
        final second = gate.confirm(share);
        await Future<void>.delayed(Duration.zero);
        expect(await gate.confirm(share), isA<Confirmed>());

        late.complete(_view(accounts: const [_h2]));

        final out = await second;
        expect(out, isA<ConfirmRefused>());
        expect((out as ConfirmRefused).deleted, isFalse);
        final staged = (await rig.area.batch('b1'))!;
        expect(staged.manifest.phase, StagingPhase.confirmed);
        expect(await rig.area.stagedBytes(), 20);
      },
    );

    test(
      'only_the_unconfirmed_phase_is_ever_deleted_for_a_failed_check',
      () async {
        await picked();
        await (await rig.area.batch('b1'))!.confirm(householdId: 'h1');
        reader.answer = _view(accounts: const []);
        final out = await gate.confirm(share);
        expect((out as ConfirmRefused).deleted, isFalse);
        expect(await rig.area.stagedBytes(), 20);
      },
    );
  });

  group('at adoption', () {
    Future<void> confirmed(
      Rig r, [
      String id = 'b1',
      List<String> ids = const ['1', '2'],
      String hh = 'h1',
    ]) async {
      await staging.stage(r.area, id, ids);
      await (await r.area.batch(id))!.confirm(householdId: hh);
    }

    test('confirmed_batch_for_an_explicitly_signed_out_account_is_deleted_not_adopted', () async {
      await confirmed(rig);
      reader.answer = _view(accounts: const [], signedOut: {ada});

      expect(await gate.adopt('b1', rig.queue), Adoption.deleted);

      expect(await rig.queue.batch('b1'), isNull);
      expect(await rig.area.batch('b1'), isNull);
      expect(await rig.area.stagedBytes(), 0);
    });

    test(
      'confirmed_batch_for_another_household_is_parked_not_deleted',
      () async {
        await confirmed(rig);
        reader.answer = _view(accounts: const [_h2]);

        expect(await gate.adopt('b1', rig.queue), Adoption.parked);

        final row = (await rig.queue.batch('b1'))!;
        expect(row.householdId, 'h1', reason: 'bound to the confirmed one');
        expect(await rig.queue.items('b1'), hasLength(2));
        expect(await rig.area.stagedBytes(), 20);
        expect(
          (await rig.area.batch('b1'))!.manifest.phase,
          StagingPhase.adopted,
        );
        expect(rig.uploads.calls, isEmpty);
      },
    );

    test(
      'parked_batch_is_never_deleted_by_the_sweeper_or_the_eligibility_check',
      () async {
        await confirmed(rig);
        await confirmed(rig, 'b2', const ['3', '4']);
        reader.answer = _view(accounts: const [_h2]);
        expect(await gate.adopt('b1', rig.queue), Adoption.parked);

        rig.stagingWorld.advance(const Duration(days: 30));
        final report = await rig.area.sweep(batchIdsWithRows: {'b1'});
        expect(report.deleted, isEmpty);
        expect(report.pendingAdoption, ['b2'], reason: 'kept, not an orphan');
        expect(await gate.adopt('b1', rig.queue), Adoption.parked);
        expect(await gate.adopt('b2', rig.queue), Adoption.parked);
        expect(await gate.check(), isA<Eligible>());

        expect(await rig.area.stagedBytes(), 40);
        expect(await rig.queue.batch('b1'), isNotNull);
        expect(await rig.queue.batch('b2'), isNotNull);
      },
    );

    test('a_matching_household_is_adopted', () async {
      await confirmed(rig);
      expect(await gate.adopt('b1', rig.queue), Adoption.adopted);
      expect(await rig.queue.batch('b1'), isNotNull);
      expect(
        await gate.adopt('b1', rig.queue),
        Adoption.adopted,
        reason: 'idempotent',
      );
    });

    test('a_session_without_a_household_parks_it', () async {
      await confirmed(rig);
      reader.answer = _view(accounts: const [], unbound: {ada});
      expect(await gate.adopt('b1', rig.queue), Adoption.parked);
      expect(await rig.area.stagedBytes(), 20);
    });

    test(
      'an_account_the_app_cannot_place_waits_and_nothing_is_deleted',
      () async {
        await confirmed(rig);
        reader.answer = _view(accounts: const []);
        expect(await gate.adopt('b1', rig.queue), Adoption.waiting);
        reader.throws = true;
        expect(await gate.adopt('b1', rig.queue), Adoption.waiting);
        reader.throws = false;
        reader.answer = _view(moduleOn: false);
        expect(await gate.adopt('b1', rig.queue), Adoption.waiting);
        expect(await rig.queue.batch('b1'), isNull);
        expect(await rig.area.stagedBytes(), 20);
      },
    );
  });

  group('late answers and generations (file database)', () {
    late Directory dir;
    late File file;
    late Rig old;
    late Rig fresh;
    late _Reader freshReader;
    late ShareGate freshGate;

    setUp(() async {
      dir = Directory.systemTemp.createTempSync('stube-eligibility-');
      file = File('${dir.path}/queue.db');
      old = await Rig.open(executor: NativeDatabase(file));
      reader = _Reader();
      gate = ShareGate(read: reader.call, area: old.area, queue: old.queue);
    });
    tearDown(() async {
      await old.dispose();
      dir.deleteSync(recursive: true);
    });

    // The account signs out; a fresh session reuses the batch id.
    Future<void> signOutAndStartAgain() async {
      expect((await old.cancellation.signOut()).clean, isTrue);
      fresh = await Rig.open(executor: NativeDatabase(file), restartOf: old);
      addTearDown(fresh.dispose);
      freshReader = _Reader();
      freshGate = ShareGate(
        read: freshReader.call,
        area: fresh.area,
        queue: fresh.queue,
      );
    }

    test('a_held_check_answering_after_sign_out_deletes_nothing_of_the_new_session', () async {
      final share =
          (await gate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      final held = reader.hold();
      final pending = gate.confirm(share);
      await Future<void>.delayed(Duration.zero);
      await signOutAndStartAgain();
      await freshGate.stage('b1', _h1, 1, [item('9')]);
      final freshBytes = await fresh.area.stagedBytes();
      expect(freshBytes, 10);

      held.complete(_view(accounts: const [_h2]));

      expect(await pending, isA<ConfirmRefused>());
      expect(await fresh.area.stagedBytes(), freshBytes);
      final staged = (await fresh.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.unconfirmed);
    });

    test(
      'a_held_check_answering_eligible_after_sign_out_confirms_nothing_new',
      () async {
        final share =
            (await gate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
        final held = reader.hold();
        final pending = gate.confirm(share);
        await Future<void>.delayed(Duration.zero);
        await signOutAndStartAgain();
        await freshGate.stage('b1', _h1, 1, [item('9')]);

        held.complete(_view());

        expect(await pending, isA<ConfirmRefused>());
        final staged = (await fresh.area.batch('b1'))!;
        expect(staged.manifest.phase, StagingPhase.unconfirmed);
      },
    );

    test('a_handle_that_took_the_sign_out_confirms_nothing', () async {
      final share =
          (await gate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      old.queue.closeForSignOut();

      final out = await gate.confirm(share);

      expect(out, isA<ConfirmRefused>());
      expect((out as ConfirmRefused).deleted, isFalse);
      final staged = (await old.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.unconfirmed);
    });

    test('a_held_check_answering_after_sign_out_copies_nothing', () async {
      final held = reader.hold();
      final pending = gate.stage('b1', _h1, 1, [item('1')]);
      await Future<void>.delayed(Duration.zero);
      await signOutAndStartAgain();

      held.complete(_view());

      expect(await pending, isA<StageRefused>());
      expect(opened, 0);
      expect(old.area.accountDirectory.existsSync(), isFalse);
    });

    test(
      'a_held_adoption_check_adopts_nothing_into_the_new_generation',
      () async {
        await signOutAndStartAgain();
        // A straggler copy of the old session lands after the sign-out.
        await staging.stage(old.area, 'b1', ['1', '2']);
        await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
        await staging.stage(fresh.area, 'b1', ['1', '2']);
        await (await fresh.area.batch('b1'))!.confirm(householdId: 'h1');
        final held = reader.hold();
        final pending = gate.adopt('b1', old.queue);
        await Future<void>.delayed(Duration.zero);

        held.complete(_view());

        expect(await pending, Adoption.stale);
        expect(await fresh.queue.batch('b1'), isNull);
        expect(await old.queue.batch('b1'), isNull);
        final theirs = (await fresh.area.batch('b1'))!;
        expect(theirs.manifest.phase, StagingPhase.confirmed);
      },
    );

    test(
      'a_held_sign_out_answer_through_a_fenced_handle_deletes_nothing',
      () async {
        await signOutAndStartAgain();
        await staging.stage(old.area, 'b1', ['1', '2']);
        await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
        await staging.stage(fresh.area, 'b1', ['1', '2']);
        await (await fresh.area.batch('b1'))!.confirm(householdId: 'h1');
        final held = reader.hold();
        final pending = gate.adopt('b1', old.queue);
        await Future<void>.delayed(Duration.zero);

        held.complete(_view(accounts: const [], signedOut: {ada}));

        expect(await pending, Adoption.stale);
        expect(await old.area.batch('b1'), isNotNull, reason: 'next teardown');
        final theirs = (await fresh.area.batch('b1'))!;
        expect(theirs.manifest.phase, StagingPhase.confirmed);
        expect(await fresh.area.stagedBytes(), 20);
      },
    );

    test('a_fence_set_by_another_handle_stops_a_signed_out_deletion', () async {
      await staging.stage(old.area, 'b1', ['1', '2']);
      await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
      final held = reader.hold();
      final pending = gate.adopt('b1', old.queue);
      await Future<void>.delayed(Duration.zero);
      // Another handle on the file starts the sign-out; this handle knows
      // nothing of it but the database fence.
      final other = await Rig.open(
        executor: NativeDatabase(file),
        restartOf: old,
      );
      addTearDown(other.dispose);
      final start = await other.queue.beginTeardown(
        now: other.clock,
        lease: const Duration(minutes: 5),
      );
      expect(start.teardown, isNotNull);
      expect(old.queue.isClosing, isFalse);

      held.complete(_view(accounts: const [], signedOut: {ada}));

      expect(await pending, Adoption.stale);
      expect(await old.area.batch('b1'), isNotNull);
    });

    test(
      'a_queue_of_another_epoch_is_refused_before_a_signed_out_deletion',
      () async {
        await signOutAndStartAgain();
        await staging.stage(old.area, 'b1', ['1', '2']);
        await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
        reader.answer = _view(accounts: const [], signedOut: {ada});

        // The area is the old generation's, the queue the new one's.
        expect(await gate.adopt('b1', fresh.queue), Adoption.stale);

        expect(await old.area.batch('b1'), isNotNull);
        expect(await fresh.queue.batch('b1'), isNull);
      },
    );

    test(
      'a_share_staged_in_one_generation_is_not_confirmed_in_another',
      () async {
        final share =
            (await gate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
        await signOutAndStartAgain();
        await freshGate.stage('b1', _h1, 1, [item('9')]);

        final out = await freshGate.confirm(share);

        expect((out as ConfirmRefused).reason, Ineligible.stagedMismatch);
        expect(out.deleted, isFalse);
        final theirs = (await fresh.area.batch('b1'))!;
        expect(theirs.manifest.phase, StagingPhase.unconfirmed);
        expect(await fresh.area.stagedBytes(), 10);
      },
    );

    test(
      'a_held_stage_read_after_another_handles_sign_out_recreates_nothing',
      () async {
        final held = reader.hold();
        final pending = gate.stage('b1', _h1, 1, [item('1')]);
        await Future<void>.delayed(Duration.zero);
        // Another handle on the same file signs the account out.
        final other = await Rig.open(
          executor: NativeDatabase(file),
          restartOf: old,
        );
        addTearDown(other.dispose);
        expect((await other.cancellation.signOut()).clean, isTrue);
        expect(old.queue.isClosing, isFalse, reason: 'only the database knows');

        held.complete(_view());

        expect(await pending, isA<StageRefused>());
        expect(opened, 0);
        expect(old.area.accountDirectory.existsSync(), isFalse);
      },
    );

    test(
      'a_fence_that_appears_while_copying_stops_before_the_next_file',
      () async {
        var second = 0;
        final first = IncomingItem(
          id: '1',
          displayName: 'IMG_1.jpg',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 10,
          open: () async* {
            old.queue.closeForSignOut();
            yield List<int>.filled(10, 7);
          },
        );
        final next = IncomingItem(
          id: '2',
          displayName: 'IMG_2.jpg',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 10,
          open: () {
            second++;
            return Stream.value(List<int>.filled(10, 7));
          },
        );

        final out = await gate.stage('b1', _h1, 1, [first, next]);

        expect(out, isA<StageRefused>());
        expect(second, 0);
        expect(
          old.area.accountDirectory.existsSync() &&
              old.area.accountDirectory.listSync().isNotEmpty,
          isFalse,
        );
      },
    );
  });

  group('the gate acts only for the generation of its area', () {
    test('a_queue_of_another_account_stages_nothing', () async {
      final other = await Rig.open(scope: grace);
      addTearDown(other.dispose);
      addTearDown(other.stagingWorld.dispose);
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: other.queue,
      );

      final out = await stage('b1', g);

      expect(out, isA<StageRefused>());
      expectNothingStagedOrSent();
    });

    test('a_queue_of_another_account_confirms_nothing', () async {
      final share = (await gate.stage('b1', _h1, 1, [
        item('1'),
        item('2'),
      ]) as Staged).share;
      final other = await Rig.open(scope: grace);
      addTearDown(other.dispose);
      addTearDown(other.stagingWorld.dispose);
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: other.queue,
      );

      final out = await g.confirm(share);

      expect(out, isA<ConfirmRefused>());
      expect((out as ConfirmRefused).deleted, isFalse);
      final staged = (await rig.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.unconfirmed);
      expect(await rig.area.stagedBytes(), 20);
    });

    test('a_queue_of_another_account_deletes_nothing_on_a_refusal', () async {
      final share = (await gate.stage('b1', _h1, 1, [
        item('1'),
        item('2'),
      ]) as Staged).share;
      reader.answer = _view(accounts: const [_h2]);
      final other = await Rig.open(scope: grace);
      addTearDown(other.dispose);
      addTearDown(other.stagingWorld.dispose);
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: other.queue,
      );

      final out = await g.confirm(share);

      expect((out as ConfirmRefused).deleted, isFalse);
      expect(await rig.area.stagedBytes(), 20);
    });

    test('a_gate_without_a_queue_still_stages_and_confirms', () async {
      final g = ShareGate(read: reader.call, area: rig.area);

      final out = await g.stage('b1', _h1, 1, [item('1')]);
      expect(out, isA<Staged>());
      final done = await g.confirm((out as Staged).share);

      expect(done, isA<Confirmed>());
      final staged = (await rig.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.confirmed);
    });

    test('a_batch_gone_after_staging_is_a_refusal_not_a_throw', () async {
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        afterStaging: () => rig.area.deleteBatch('b1'),
      );

      final out = await g.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
      expect(await rig.area.batch('b1'), isNull);
    });

    test(
      'a_newer_instance_after_staging_is_neither_bound_nor_deleted',
      () async {
        late Future<void> Function() swap;
        final g = ShareGate(
          read: reader.call,
          area: rig.area,
          queue: rig.queue,
          afterStaging: () => swap(),
        );
        swap = () async {
          await rig.area.deleteBatch('b1');
          rig.stagingWorld.advance(const Duration(minutes: 1));
          await staging.stage(rig.area, 'b1', ['1']);
        };

        final out = await g.stage('b1', _h1, 1, [item('1')]);

        expect(out, isA<StageRefused>());
        final theirs = (await rig.area.batch('b1'))!;
        expect(theirs.manifest.phase, StagingPhase.unconfirmed);
        expect(await rig.area.stagedBytes(), 10);
      },
    );

    test('a_manifest_that_cannot_be_read_after_staging_is_a_refusal', () async {
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        afterStaging: () async {
          File('${rig.area.accountDirectory.path}/b1/manifest.json')
              .writeAsStringSync('not json');
        },
      );

      final out = await g.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
    });

    test(
      'a_queue_of_another_account_adopts_nothing_and_asks_nothing',
      () async {
        await staging.stage(rig.area, 'b1', ['1']);
        await (await rig.area.batch('b1'))!.confirm(householdId: 'h1');
        final other = await Rig.open(scope: grace);
        addTearDown(other.dispose);
        addTearDown(other.stagingWorld.dispose);

        expect(await gate.adopt('b1', other.queue), Adoption.stale);

        expect(reader.calls, 0);
        expect(await other.queue.batch('b1'), isNull);
      },
    );

    test('a_queue_closed_after_the_fence_read_creates_nothing', () async {
      var armed = true;
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        afterFenceRead: () async {
          if (!armed) return;
          armed = false;
          rig.queue.closeForSignOut();
        },
      );

      final out = await g.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
      expect(opened, 0);
      expect(rig.area.accountDirectory.existsSync(), isFalse);
    });

    test('a_batch_that_is_not_unconfirmed_after_staging_is_refused', () async {
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        afterStaging: () async =>
            (await rig.area.batch('b1'))!.confirm(householdId: 'h1'),
      );

      final out = await g.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
      final theirs = (await rig.area.batch('b1'))!;
      expect(theirs.manifest.phase, StagingPhase.confirmed);
    });
  });

  group('a recovered handle is another generation (file database)', () {
    late Directory dir;
    late File file;
    late Rig old;
    late ShareGate oldGate;

    setUp(() async {
      dir = Directory.systemTemp.createTempSync('stube-eligibility-epoch-');
      file = File('${dir.path}/queue.db');
      old = await Rig.open(executor: NativeDatabase(file));
      oldGate = ShareGate(read: reader.call, area: old.area, queue: old.queue);
    });
    tearDown(() async {
      await old.dispose();
      dir.deleteSync(recursive: true);
    });

    // Another handle ends the sign-out without deleting the staging, then this
    // handle recovers: the queue is on epoch 1 and unfenced, the area on 0.
    Future<void> recover([ImportQueue? handle]) async {
      final other = await Rig.open(
        executor: NativeDatabase(file),
        restartOf: old,
      );
      addTearDown(other.dispose);
      final start = await other.queue.beginTeardown(
        now: other.clock,
        lease: const Duration(minutes: 5),
      );
      await other.queue.endSignOut(start.teardown!.token);
      await (handle ?? old.queue).recoverAfterSignIn();
    }

    StagingArea fresh() => old.stagingWorld.area(ada, epoch: 1);

    test('the_recovered_handle_is_unfenced_but_not_this_areas', () async {
      await recover();

      expect(await old.queue.isFenced(), isFalse);
      expect(old.queue.epoch, 1);
      expect(old.area.epoch, 0);
    });

    test('stage_creates_nothing_for_a_recovered_handle', () async {
      await recover();

      final out = await oldGate.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
      expect(opened, 0);
      expect(old.area.accountDirectory.existsSync(), isFalse);
    });

    test('confirm_leaves_an_older_epochs_batch_unconfirmed', () async {
      final share =
          (await oldGate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      await recover();

      final out = await oldGate.confirm(share);

      expect(out, isA<ConfirmRefused>());
      expect((out as ConfirmRefused).deleted, isFalse);
      final staged = (await old.area.batch('b1'))!;
      expect(staged.manifest.phase, StagingPhase.unconfirmed);
    });

    test('a_refusal_deletes_nothing_for_a_recovered_handle', () async {
      final share =
          (await oldGate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      await recover();
      reader.answer = _view(accounts: const [_h2]);

      final out = await oldGate.confirm(share);

      expect((out as ConfirmRefused).deleted, isFalse);
      expect(await old.area.stagedBytes(), 10);
    });

    test('a_recovery_during_a_held_stage_read_creates_nothing', () async {
      final held = reader.hold();
      final pending = oldGate.stage('b1', _h1, 1, [item('1')]);
      await Future<void>.delayed(Duration.zero);
      await recover();
      await staging.stage(fresh(), 'b1', ['9']);

      held.complete(_view());

      expect(await pending, isA<StageRefused>());
      expect(opened, 0);
      expect(old.area.accountDirectory.existsSync(), isFalse);
      expect(await fresh().stagedBytes(), 10);
    });

    test('a_recovery_during_a_held_confirm_read_confirms_nothing', () async {
      final share =
          (await oldGate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      final held = reader.hold();
      final pending = oldGate.confirm(share);
      await Future<void>.delayed(Duration.zero);
      await recover();
      await staging.stage(fresh(), 'b1', ['9']);

      held.complete(_view());

      expect((await pending), isA<ConfirmRefused>());
      expect(
        (await old.area.batch('b1'))!.manifest.phase,
        StagingPhase.unconfirmed,
      );
      expect(
        (await fresh().batch('b1'))!.manifest.phase,
        StagingPhase.unconfirmed,
      );
      expect(await fresh().stagedBytes(), 10);
    });

    test('a_recovery_during_a_held_refusal_deletes_nothing', () async {
      final share =
          (await oldGate.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      final held = reader.hold();
      final pending = oldGate.confirm(share);
      await Future<void>.delayed(Duration.zero);
      await recover();
      await staging.stage(fresh(), 'b1', ['9']);

      held.complete(_view(accounts: const [_h2]));

      expect(((await pending) as ConfirmRefused).deleted, isFalse);
      expect(await old.area.stagedBytes(), 10);
      expect(await fresh().stagedBytes(), 10);
    });

    test('a_recovery_during_a_held_adoption_read_deletes_nothing', () async {
      await staging.stage(old.area, 'b1', ['1', '2']);
      await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
      final held = reader.hold();
      final pending = oldGate.adopt('b1', old.queue);
      await Future<void>.delayed(Duration.zero);
      await recover();
      await staging.stage(fresh(), 'b1', ['9']);
      await (await fresh().batch('b1'))!.confirm(householdId: 'h1');

      held.complete(_view(accounts: const [], signedOut: {ada}));

      expect(await pending, Adoption.stale);
      expect(await old.area.batch('b1'), isNotNull);
      expect(await old.queue.batch('b1'), isNull);
      expect(await fresh().stagedBytes(), 10);
    });

    test(
      'a_recovery_during_a_held_adoption_read_is_stale_not_waiting',
      () async {
        await staging.stage(old.area, 'b1', ['1']);
        final held = reader.hold();
        final pending = oldGate.adopt('b1', old.queue);
        await Future<void>.delayed(Duration.zero);
        await recover();

        held.complete(_view());

        expect(await pending, Adoption.stale);
      },
    );

    test('a_recovery_during_a_held_adoption_read_adopts_nothing', () async {
      await staging.stage(old.area, 'b1', ['1', '2']);
      await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
      final held = reader.hold();
      final pending = oldGate.adopt('b1', old.queue);
      await Future<void>.delayed(Duration.zero);
      await recover();

      held.complete(_view());

      expect(await pending, Adoption.stale);
      expect(await old.queue.batch('b1'), isNull);
    });

    test('an_epoch_moved_after_the_fence_read_creates_nothing', () async {
      var armed = true;
      final g = ShareGate(
        read: reader.call,
        area: old.area,
        queue: old.queue,
        afterFenceRead: () async {
          if (!armed) return;
          armed = false;
          await recover();
        },
      );

      final out = await g.stage('b1', _h1, 1, [item('1')]);

      expect(out, isA<StageRefused>());
      expect(opened, 0);
      expect(old.area.accountDirectory.existsSync(), isFalse);
    });

    test('an_epoch_moved_after_the_fence_read_confirms_nothing', () async {
      var armed = false;
      final g = ShareGate(
        read: reader.call,
        area: old.area,
        queue: old.queue,
        afterFenceRead: () async {
          if (!armed) return;
          armed = false;
          await recover();
        },
      );
      final share = (await g.stage('b1', _h1, 1, [item('1')]) as Staged).share;
      armed = true;

      final out = await g.confirm(share);

      expect(out, isA<ConfirmRefused>());
      expect(
        (await old.area.batch('b1'))!.manifest.phase,
        StagingPhase.unconfirmed,
      );
    });

    test(
      'an_epoch_moved_after_the_fence_read_deletes_nothing_signed_out',
      () async {
        await staging.stage(old.area, 'b1', ['1', '2']);
        await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
        reader.answer = _view(accounts: const [], signedOut: {ada});
        var armed = true;
        final g = ShareGate(
          read: reader.call,
          area: old.area,
          queue: old.queue,
          afterFenceRead: () async {
            if (!armed) return;
            armed = false;
            await recover();
          },
        );

        expect(await g.adopt('b1', old.queue), Adoption.stale);

        expect(await old.area.batch('b1'), isNotNull);
      },
    );
  });

  group('a confirm holds the account for the engine that sweeps', () {
    late Directory durable;
    setUp(() {
      durable = Directory.systemTemp.createTempSync('stube-owner-');
    });
    tearDown(() => durable.deleteSync(recursive: true));

    test(
      'the_account_is_owned_while_a_confirm_decides_and_given_up_after',
      () async {
        var heldDuring = false;
        final g = ShareGate(
          read: reader.call,
          area: rig.area,
          queue: rig.queue,
          durable: durable,
          afterFenceRead: () async {
            heldDuring = ImportOwner.heldHere(durable);
          },
        );
        final staged = (await stage('b1', g) as Staged).share;
        expect(ImportOwner.heldHere(durable), isFalse);

        expect(await g.confirm(staged), isA<Confirmed>());

        expect(heldDuring, isTrue, reason: 'the session may have let go');
        expect(ImportOwner.heldHere(durable), isFalse);
      },
    );

    test('another_engine_that_owns_the_account_decides_nothing_and_the_share_stays', () async {
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        durable: durable,
      );
      final staged = (await stage('b1', g) as Staged).share;
      final dart = '${Platform.environment['FLUTTER_ROOT']}/bin/dart';
      final other = await Process.start(dart, [
        'run',
        'test/import/support/hold_owner.dart',
        durable.path,
      ]);
      addTearDown(() async {
        other.kill(ProcessSignal.sigkill);
        await other.exitCode;
      });
      expect(
        await other.stdout
            .transform(utf8.decoder)
            .transform(const LineSplitter())
            .first,
        'held',
      );

      final refused = await g.confirm(staged);

      expect(refused, isA<ConfirmRefused>());
      expect((refused as ConfirmRefused).deleted, isFalse);
      expect(
        (await rig.area.batch('b1'))!.manifest.phase,
        StagingPhase.unconfirmed,
        reason: 'Add may be tried again',
      );

      other.kill(ProcessSignal.sigkill);
      await other.exitCode;
      // The killed process gives the account up once the system closes its file.
      ConfirmOutcome again = refused;
      for (var i = 0; i < 100 && again is! Confirmed; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 50));
        again = await g.confirm(staged);
      }
      expect(again, isA<Confirmed>());
    });

    test('a_share_that_is_no_longer_eligible_is_told_why_when_another_engine_owns_the_account', () async {
      final g = ShareGate(
        read: reader.call,
        area: rig.area,
        queue: rig.queue,
        durable: durable,
      );
      final staged = (await stage('b1', g) as Staged).share;
      final dart = '${Platform.environment['FLUTTER_ROOT']}/bin/dart';
      final other = await Process.start(dart, [
        'run',
        'test/import/support/hold_owner.dart',
        durable.path,
      ]);
      addTearDown(() async {
        other.kill(ProcessSignal.sigkill);
        await other.exitCode;
      });
      expect(
        await other.stdout
            .transform(utf8.decoder)
            .transform(const LineSplitter())
            .first,
        'held',
      );
      // This engine's session ended, which is how the other engine got the account.
      reader.answer = _view(accounts: const [], signedOut: {ada});

      final refused = await g.confirm(staged);

      expect(refused, isA<ConfirmRefused>());
      expect((refused as ConfirmRefused).reason, Ineligible.signedOut);
      expect(refused.deleted, isFalse);
      expect(
        (await rig.area.batch('b1'))!.manifest.phase,
        StagingPhase.unconfirmed,
        reason: 'the owner of the account decides what becomes of it',
      );
    });
  });
}

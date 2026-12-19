import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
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
          () async => snap(age: const Duration(days: 7, seconds: 1)),
          now,
        ),
        Ineligible.snapshotStale,
      );
      reader.answer = await readSnapshot(
        () async => snap(age: const Duration(days: 7)),
        now,
      );
      expect(await gate.check(), isA<Eligible>(), reason: '7 days is allowed');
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

    test('a_fresh_snapshot_carries_its_generation_and_households', () async {
      reader.answer = await readSnapshot(() async => snap(), now);
      final e = await gate.check() as Eligible;
      expect(e.accounts, [_h1]);
      expect(e.generation, 4);
    });
  });

  group('at confirmation', () {
    late int generation;

    Future<void> picked() async {
      final out = await stage();
      generation = (out as Staged).generation;
      expect(await rig.area.stagedBytes(), 20);
    }

    Future<ConfirmRefused> confirmRefused(Ineligible reason) async {
      final out = await gate.confirm('b1', _h1, generation);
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
      expect(await gate.confirm('b1', _h1, generation), isA<Confirmed>());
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
        final second = gate.confirm('b1', _h1, generation);
        await Future<void>.delayed(Duration.zero);
        expect(await gate.confirm('b1', _h1, generation), isA<Confirmed>());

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
        final out = await gate.confirm('b1', _h1, generation);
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
      final out = await gate.stage('b1', _h1, 1, [item('1')]);
      expect(out, isA<Staged>());
      final held = reader.hold();
      final pending = gate.confirm('b1', _h1, 1);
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
        await gate.stage('b1', _h1, 1, [item('1')]);
        final held = reader.hold();
        final pending = gate.confirm('b1', _h1, 1);
        await Future<void>.delayed(Duration.zero);
        await signOutAndStartAgain();
        await freshGate.stage('b1', _h1, 1, [item('9')]);

        held.complete(_view());

        expect(await pending, isA<ConfirmRefused>());
        final staged = (await fresh.area.batch('b1'))!;
        expect(staged.manifest.phase, StagingPhase.unconfirmed);
      },
    );

    test('a_straggler_of_the_old_generation_is_never_confirmed', () async {
      await signOutAndStartAgain();
      // A late copy of the old session lands after the sign-out.
      await staging.stage(old.area, 'b1', ['1', '2']);

      final out = await gate.confirm('b1', _h1, 1);

      expect(out, isA<ConfirmRefused>());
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

    test('a_held_sign_out_answer_deletes_only_its_own_generation', () async {
      await signOutAndStartAgain();
      await staging.stage(old.area, 'b1', ['1', '2']);
      await (await old.area.batch('b1'))!.confirm(householdId: 'h1');
      await staging.stage(fresh.area, 'b1', ['1', '2']);
      await (await fresh.area.batch('b1'))!.confirm(householdId: 'h1');
      final held = reader.hold();
      final pending = gate.adopt('b1', old.queue);
      await Future<void>.delayed(Duration.zero);

      held.complete(_view(accounts: const [], signedOut: {ada}));

      expect(await pending, Adoption.deleted);
      expect(await old.area.batch('b1'), isNull);
      final theirs = (await fresh.area.batch('b1'))!;
      expect(theirs.manifest.phase, StagingPhase.confirmed);
      expect(await fresh.area.stagedBytes(), 20);
    });
  });
}

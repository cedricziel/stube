import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staged_files.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'share_intake_support.dart';
import 'support.dart';

void main() {
  stopsAndFailures();
  late Harness h;

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  });
  tearDown(() => h.dispose());

  Future<List<ImportItemRow>> items(String batch) => h.rig.queue.items(batch);

  Future<Submission> shareAndSubmit() async => h.engine.submit(await h.stage());

  group('the share goes through', () {
    test('share_to_upload_end_to_end_against_the_fake_server', () async {
      final hash = blake3Of(shared(40));

      expect(await shareAndSubmit(), Submission.queued);
      await h.engine.whenIdle();

      expect(h.server.present, {hash}, reason: 'the server stores the bytes');
      expect(h.server.uploadCount, 1);
      expect(h.rig.files.sent, hasLength(1));
      expect(h.rig.files.sent.single.body['blob'], hash);
      expect(h.rig.files.holding(hash), hasLength(1));
      final row = (await items('b1')).single;
      expect(row.state, 'done');
      expect(row.fileId, isNotNull);
      expect(h.events.last.phase, ImportPhase.done);
      expect(h.events.last.settled, h.events.last.total);
      expect(
        await h.rig.area.stagedBytes(),
        0,
        reason: 'the staged copy is gone once the file is linked',
      );
    });

    test('bytes_the_library_already_holds_are_not_uploaded', () async {
      h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';

      await shareAndSubmit();
      await h.engine.whenIdle();

      expect(h.server.seen, isEmpty);
      expect(h.rig.files.sent, isEmpty);
      expect((await items('b1')).single.state, 'done');
      expect(h.events.last.phase, ImportPhase.done);
    });

    test('a_file_the_library_holds_is_left_out_not_added', () async {
      h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';

      await shareAndSubmit();
      await h.engine.whenIdle();

      final row = (await items('b1')).single;
      expect([row.state, row.fileId, row.assetId], ['done', null, 'asset-1']);
      expect(h.events.last.phase, ImportPhase.done);
      expect(h.events.last.settled, 1);
      expect(h.events.last.leftOut, 1, reason: 'nothing of it was added');
    });

    test(
      'one_new_link_and_one_library_hit_are_one_added_one_left_out',
      () async {
        h.bridge.items = 2;
        h.bridge.declared
          ..[0] = 40
          ..[1] = 41;
        h.rig.plannerServer.library[blake3Of(shared(41))] = 'asset-41';

        await shareAndSubmit();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.done);
        expect(h.events.last.settled, 2);
        expect(h.events.last.leftOut, 1);
        expect(h.server.uploadCount, 1);
      },
    );

    test(
      'bytes_the_server_already_stores_are_linked_and_counted_added',
      () async {
        h.rig.plannerServer.blobs.add(blake3Of(shared(40)));
        h.rig.files.claims.add(blake3Of(shared(40)));

        await shareAndSubmit();
        await h.engine.whenIdle();

        final row = (await items('b1')).single;
        expect(row.fileId, isNotNull, reason: 'a new link, no upload');
        expect(h.server.uploadCount, 0);
        expect(h.events.last.settled, 1);
        expect(h.events.last.leftOut, 0);
      },
    );

    test('a_twin_in_the_share_is_left_out_and_not_counted_as_added', () async {
      h.bridge.items = 2;
      h.bridge.declared
        ..[0] = 40
        ..[1] = 40;

      await shareAndSubmit();
      await h.engine.whenIdle();

      expect(h.events.last.phase, ImportPhase.done);
      expect(h.events.last.total, 2);
      expect(h.events.last.settled, 2);
      expect(h.events.last.leftOut, 1, reason: 'one copy was uploaded, linked');
      expect(h.server.uploadCount, 1);
    });

    test('progress_counts_only_and_never_goes_back', () async {
      h.bridge.items = 3;
      h.bridge.declared
        ..[0] = 40
        ..[1] = 41
        ..[2] = 42;

      await shareAndSubmit();
      await h.engine.whenIdle();

      final settled = [for (final e in h.events) e.settled];
      expect(settled, [...settled]..sort());
      expect(h.events.map((e) => e.total).toSet(), {3});
      expect(h.events.last.settled, 3);
      for (final e in h.events) {
        expect('${e.batchId} ${e.phase} ${e.pausedFor}', isNot(contains('/')));
      }
    });

    test(
      'a_retryable_failure_pauses_the_run_with_the_engines_own_reason',
      () async {
        h.server.loseResponse = (r) => r.method == 'PATCH';

        await shareAndSubmit();
        await h.engine.whenIdle();

        final row = (await items('b1')).single;
        expect(row.state, isNot('failed'));
        expect(row.reason, isNotNull);
        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, row.reason);
        expect(h.rig.files.sent, isEmpty);
        expect(
          await h.rig.area.stagedBytes(),
          greaterThan(0),
          reason: 'the staged copy stays for the retry',
        );
      },
    );
  });

  group('a paused run', () {
    test('continues_with_resume_once_the_wait_is_due', () async {
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await shareAndSubmit();
      await h.engine.whenIdle();
      expect(h.events.last.phase, ImportPhase.paused);

      h.server.loseResponse = null;
      h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
      await h.engine.resume('b1');
      await h.engine.whenIdle();

      expect((await items('b1')).single.state, 'done');
      expect(h.events.last.phase, ImportPhase.done);
      expect(h.rig.files.holding(blake3Of(shared(40))), hasLength(1));
    });
  });

  group('the plan and the landing folder', () {
    test(
      'a_shared_landing_folder_holds_the_batch_before_anything_is_asked',
      () async {
        h.rig.landingFiles.shares['stube:files:folder:0'] = 1;

        await shareAndSubmit();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'folder_shared');
        expect(h.rig.plannerServer.lookups, isEmpty);
        expect(h.server.seen, isEmpty);
      },
    );

    test(
      'a_refused_library_lookup_pauses_the_run_and_uploads_nothing',
      () async {
        h.rig.plannerServer.lookupForbidden = true;

        await shareAndSubmit();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'access');
        expect(h.server.seen, isEmpty);
        expect(h.rig.files.sent, isEmpty);
      },
    );

    test(
      'a_switch_between_plan_and_upload_pauses_with_the_blocks_name',
      () async {
        final gate = h.rig.plannerServer.checkGate = Completer<void>();
        await shareAndSubmit();
        await until(() => h.rig.plannerServer.checks.isNotEmpty);

        h.rig.now = SendConditions(
          network: const NetworkState(link: NetworkLink.wifi),
          session: ada,
          household: 'h2',
        );
        gate.complete();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'household_mismatch');
        expect(h.server.seen, isEmpty);
        expect(h.rig.files.sent, isEmpty);
      },
    );
  });

  group('cancellation', () {
    Future<void> startAndHold() async {
      final release = h.server.hold((s) => s.method == 'PATCH');
      addTearDown(() {
        try {
          release();
        } on StateError {
          // already released
        }
      });
      await shareAndSubmit();
      await h.server.held!.future;
      h.release = release;
    }

    test('cancel_from_the_progress_row_cleans_up', () async {
      await startAndHold();
      final requests = h.server.seen.length;

      final report = await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();

      expect(report.clean, isTrue);
      expect(h.server.seen.length, requests, reason: 'nothing after the stop');
      expect(h.rig.files.sent, isEmpty);
      expect((await items('b1')).single.state, 'cancelled');
      expect(
        h.rig.aborts.paths,
        hasLength(1),
        reason: 'the open upload is aborted',
      );
      expect(
        Directory('${h.rig.area.accountDirectory.path}/b1').existsSync(),
        isFalse,
      );
      expect(await h.rig.area.stagedBytes(), 0);
      expect(h.events.last.phase, ImportPhase.cancelled);
    });

    test(
      'cancel_while_the_plan_waits_for_the_server_sends_nothing_more',
      () async {
        final gate = h.rig.plannerServer.lookupGate = Completer<void>();
        await shareAndSubmit();
        await until(() => h.rig.plannerServer.lookups.isNotEmpty);

        await h.engine.cancel('b1');
        gate.complete();
        await h.engine.whenIdle();

        expect(h.rig.plannerServer.checks, isEmpty);
        expect(h.server.seen, isEmpty);
        expect(h.events.last.phase, ImportPhase.cancelled);
        expect(await h.rig.area.stagedBytes(), 0);
      },
    );

    test('the_budget_is_given_back_only_after_the_cleanup_worked', () async {
      await startAndHold();
      h.rig.stagingDeleteFails = true;

      final report = await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();

      expect(report.clean, isFalse);
      expect(await h.rig.area.stagedBytes(), greaterThan(0));

      await h.engine.retryCleanup();
      expect(
        await h.rig.area.stagedBytes(),
        greaterThan(0),
        reason: 'still owed while the delete keeps failing',
      );

      h.rig.stagingDeleteFails = false;
      await h.engine.retryCleanup();

      expect(await h.rig.area.stagedBytes(), 0);
    });

    test('cleanup_owed_says_which_batch_still_has_copies_to_remove', () async {
      await startAndHold();
      expect(h.engine.cleanupOwed('b1'), isFalse);
      expect(h.engine.cleanupOwed('unknown'), isFalse);
      h.rig.stagingDeleteFails = true;

      await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();
      expect(h.engine.cleanupOwed('b1'), isTrue);

      await h.engine.retryCleanup();
      expect(h.engine.cleanupOwed('b1'), isTrue, reason: 'the delete failed');

      h.rig.stagingDeleteFails = false;
      await h.engine.retryCleanup();
      expect(h.engine.cleanupOwed('b1'), isFalse);
    });

    test('a_cleanup_that_worked_is_told_in_the_progress_stream', () async {
      await startAndHold();
      h.rig.stagingDeleteFails = true;
      await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();
      await Future<void>.delayed(Duration.zero);
      final before = h.events.length;

      h.rig.stagingDeleteFails = false;
      await h.engine.retryCleanup();
      await Future<void>.delayed(Duration.zero);

      expect(
        h.events.length,
        greaterThan(before),
        reason: 'whoever draws the debt (the tray) is told it is gone',
      );
      expect(h.events.last.batchId, 'b1');
      expect(h.events.last.phase, ImportPhase.cancelled);
    });

    test('retry_cleanup_for_one_batch_leaves_the_other_owed', () async {
      await startAndHold();
      h.rig.stagingDeleteFails = true;
      h.bridge.declared[0] = 50;
      h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
      await h.engine.submit(await h.stage());
      await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();
      expect(h.engine.cleanupOwed('b1'), isTrue);
      expect(h.engine.cleanupOwed('b2'), isTrue);

      h.rig.stagingDeleteFails = false;
      await h.engine.retryCleanup(batchId: 'b1');
      expect(h.engine.cleanupOwed('b1'), isFalse);
      expect(h.engine.cleanupOwed('b2'), isTrue, reason: 'not its row');

      await h.engine.retryCleanup(batchId: 'unknown');
      expect(h.engine.cleanupOwed('b2'), isTrue);
      await h.engine.retryCleanup();
      expect(h.engine.cleanupOwed('b2'), isFalse, reason: 'the sweep stays');
    });

    test('a_cancelled_share_does_not_stop_the_next_one', () async {
      await startAndHold();
      h.bridge.declared[0] = 50;
      h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
      final second = await h.engine.submit(await h.stage());
      expect(second, Submission.queued);

      await h.engine.cancel('b1');
      h.release();
      await h.engine.whenIdle();

      expect((await items('b1')).single.state, 'cancelled');
      expect((await items('b2')).single.state, 'done');
      expect(h.rig.files.sent.single.body['blob'], blake3Of(shared(50)));
    });

    test('cancelling_a_queued_share_removes_it_before_it_starts', () async {
      await startAndHold();
      h.bridge.declared[0] = 50;
      h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
      await h.engine.submit(await h.stage());

      await h.engine.cancel('b2');
      h.release();
      await h.engine.whenIdle();

      expect((await items('b1')).single.state, 'done');
      expect(
        h.events.where((e) => e.batchId == 'b2').map((e) => e.phase),
        isNot(contains(ImportPhase.sending)),
      );
      expect(h.rig.files.holding(blake3Of(shared(50))), isEmpty);
    });
  });

  group('a second share', () {
    test('second_share_while_running_joins_the_queue', () async {
      final release = h.server.hold((s) => s.method == 'PATCH');
      await shareAndSubmit();
      await h.server.held!.future;
      h.bridge.declared[0] = 50;
      h.bridge.active = NativeShare(shareId: 2, itemCount: 1);

      final second = await h.engine.submit(await h.stage());

      expect(second, Submission.queued);
      expect(h.engine.current('b2')!.phase, ImportPhase.queued);
      expect(h.engine.current('b1')!.phase, ImportPhase.sending);
      expect(h.rig.files.sent, isEmpty, reason: 'the first is not replaced');

      release();
      await h.engine.whenIdle();

      expect((await items('b1')).single.state, 'done');
      expect((await items('b2')).single.state, 'done');
      // Both files are called IMG_0.jpg, so the linker renames the second
      // create and it may take two requests; it never goes before the first.
      expect({for (final s in h.rig.files.sent) s.body['blob']}.toList(), [
        blake3Of(shared(40)),
        blake3Of(shared(50)),
      ], reason: 'in the order the shares came');
    });
  });

  test('shares_run_in_the_order_they_came', () async {
    final release = h.server.hold((s) => s.method == 'PATCH');
    await shareAndSubmit();
    await h.server.held!.future;
    for (final (id, size) in [(2, 50), (3, 60)]) {
      h.bridge.declared[0] = size;
      h.bridge.active = NativeShare(shareId: id, itemCount: 1);
      await h.engine.submit(await h.stage());
    }
    expect(h.engine.current('b3')!.phase, ImportPhase.queued);

    release();
    await h.engine.whenIdle();

    expect({for (final s in h.rig.files.sent) s.body['blob']}.toList(), [
      for (final size in [40, 50, 60]) blake3Of(shared(size)),
    ]);
  });

  group('the session guards every step', () {
    test(
      'sign_out_mid_run_sends_nothing_after_the_fence_and_removes_staging',
      () async {
        final release = h.server.hold((s) => s.method == 'PATCH');
        await shareAndSubmit();
        await h.server.held!.future;
        final requests = h.server.seen.length;

        final report = await h.engine.signOut();
        release();
        await h.engine.whenIdle();

        expect(report.clean, isTrue);
        expect(h.server.seen.length, requests);
        expect(h.rig.files.sent, isEmpty);
        expect(await h.rig.queue.batches(), isEmpty);
        expect(await h.rig.area.stagedBytes(), 0);
      },
    );

    test(
      'sign_out_while_the_plan_waits_for_the_server_sends_nothing_more',
      () async {
        final gate = h.rig.plannerServer.lookupGate = Completer<void>();
        await shareAndSubmit();
        await until(() => h.rig.plannerServer.lookups.isNotEmpty);

        await h.engine.signOut();
        gate.complete();
        await h.engine.whenIdle();

        expect(h.rig.plannerServer.checks, isEmpty);
        expect(h.server.seen, isEmpty);
        expect(await h.rig.queue.batches(), isEmpty);
      },
    );

    test('after_sign_out_no_share_is_taken', () async {
      final staged = await h.stage();
      await h.engine.signOut();

      expect(await h.engine.submit(staged), Submission.refused);
      expect(await h.engine.resumePending(), isEmpty);
      expect(h.server.seen, isEmpty);
      expect(h.rig.files.sent, isEmpty);
    });

    test(
      'a_share_staged_for_another_account_is_not_taken_by_this_one',
      () async {
        const other = EligibleAccount(scope: grace, household: 'h1');
        h.reader.answer = view(accounts: const [h1, other]);

        final outcome = await h.intake.stage(h.bridge.active!, other, 1);
        final taken = outcome is Staged
            ? await h.engine.submit(outcome.share)
            : Submission.refused;
        await h.engine.whenIdle();

        expect(taken, isNot(Submission.queued));
        expect(h.server.seen, isEmpty);
        expect(h.rig.files.sent, isEmpty);
        expect(await h.rig.queue.batches(), isEmpty);
      },
    );

    test('an_epoch_change_mid_run_stops_the_old_run', () async {
      final release = h.server.hold((s) => s.method == 'PATCH');
      await shareAndSubmit();
      await h.server.held!.future;
      final requests = h.server.seen.length;

      final start = await h.rig.queue.beginTeardown(
        now: h.rig.clock,
        lease: const Duration(minutes: 5),
      );
      await h.rig.queue.endSignOut(start.teardown!.token);
      await h.rig.queue.recoverAfterSignIn();
      await Future<void>.delayed(const Duration(milliseconds: 60));
      release();
      await h.engine.whenIdle();

      expect(h.server.seen.length, requests);
      expect(h.rig.files.sent, isEmpty);
    });

    test('a_share_confirmed_for_another_household_is_parked_and_sends_nothing', () async {
      final staged = await h.stage();
      // The person tapped Add, the app stopped before it adopted the share, and
      // the session is bound to another household when it starts again.
      await h.intake.gate.confirm(staged);
      h.reader.answer = view(accounts: const [h2]);

      final out = await h.engine.resumePending();
      await h.engine.whenIdle();

      expect(out, {'b1': Submission.parked});
      expect(h.engine.current('b1'), isNull);
      expect(h.server.seen, isEmpty);
      expect(h.rig.files.sent, isEmpty);
      expect(h.rig.plannerServer.lookups, isEmpty);
      expect(h.rig.landingFiles.calls, 0);
      expect(
        await h.rig.area.stagedBytes(),
        greaterThan(0),
        reason: 'parked, never deleted',
      );
    });

    test('a_household_switch_mid_run_sends_nothing_more_and_pauses', () async {
      final release = h.server.hold((s) => s.method == 'PATCH');
      await shareAndSubmit();
      await h.server.held!.future;
      final requests = h.server.seen.length;

      h.rig.now = SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: ada,
        household: 'h2',
      );
      await Future<void>.delayed(const Duration(milliseconds: 60));
      release();
      await h.engine.whenIdle();

      expect(h.server.seen.length, requests);
      expect(h.rig.files.sent, isEmpty);
      expect(h.events.last.phase, ImportPhase.paused);
      expect(h.events.last.pausedFor, 'household_mismatch');
      expect(await h.rig.area.stagedBytes(), greaterThan(0));
    });

    test(
      'a_confirmed_share_found_after_a_restart_is_adopted_and_imported',
      () async {
        await h.intake.gate.confirm(await h.stage());

        final out = await h.engine.resumePending();
        await h.engine.whenIdle();

        expect(out, {'b1': Submission.queued});
        expect((await items('b1')).single.state, 'done');
      },
    );
  });
}

// Every way a run can stop ends in an explicit phase, and one share that fails
// to read does not take the queued ones with it.
void stopsAndFailures() {
  late Harness h;

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  });
  tearDown(() => h.dispose());

  SendConditions household(String id) => SendConditions(
    network: const NetworkState(link: NetworkLink.wifi),
    session: ada,
    household: id,
  );

  group('every stop has an outcome', () {
    test(
      'a_block_that_cleared_before_the_call_returned_leaves_a_resumable_pause',
      () async {
        final release = h.server.hold((s) => s.method == 'PATCH');
        await h.engine.submit(await h.stage());
        await h.server.held!.future;
        h.rig.now = household('h2');
        await Future<void>.delayed(const Duration(milliseconds: 80));
        h.rig.now = household('h1');
        release();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, isNotNull);

        await h.engine.resume('b1');
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.done);
        expect((await h.rig.queue.items('b1')).single.state, 'done');
      },
    );

    test('a_new_reason_after_resume_replaces_the_old_one', () async {
      final gate = h.rig.plannerServer.checkGate = Completer<void>();
      await h.engine.submit(await h.stage());
      await until(() => h.rig.plannerServer.checks.isNotEmpty);
      h.rig.now = household('h2');
      gate.complete();
      await h.engine.whenIdle();
      expect(h.events.last.pausedFor, 'household_mismatch');

      h.rig.now = household('h1');
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.resume('b1');
      await h.engine.whenIdle();

      final row = (await h.rig.queue.items('b1')).single;
      expect(h.events.last.phase, ImportPhase.paused);
      expect(h.events.last.pausedFor, isNot('household_mismatch'));
      expect(h.events.last.pausedFor, row.reason);
    });

    test(
      'a_sign_out_by_someone_else_during_a_held_step_ends_the_run_cancelled',
      () async {
        final release = h.server.hold((s) => s.method == 'PATCH');
        await h.engine.submit(await h.stage());
        await h.server.held!.future;
        final requests = h.server.seen.length;

        // The account's teardown runs through the cancellation service, not the
        // engine: the staging and the batches are its to remove.
        await h.rig.cancellation.signOut();
        release();
        await h.engine.whenIdle();

        expect(h.events.last.phase, ImportPhase.cancelled);
        expect(h.server.seen.length, requests);
        expect(h.rig.files.sent, isEmpty);
        expect(await h.rig.area.stagedBytes(), 0);
        expect(await h.rig.queue.batches(), isEmpty);
      },
    );
  });

  group('one failing share does not stop the others', () {
    test('a_held_read_that_fails_leaves_the_queued_share_to_finish', () async {
      await h.dispose();
      final gate = Completer<void>();
      h = await Harness.open(
        readWith: (files) => FailingFirstSource(files, gate.future),
      );
      h.bridge.items = 1;
      h.bridge.declared[0] = 40;
      final errors = <Object>[];

      await runZonedGuarded(() async {
        await h.engine.submit(await h.stage());
        h.bridge.declared[0] = 50;
        h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        await h.engine.submit(await h.stage());
        expect(h.engine.current('b2')!.phase, ImportPhase.queued);

        gate.complete();
        await h.engine.whenIdle();
      }, (e, s) => errors.add(e));

      expect(errors, isEmpty);
      expect(h.engine.current('b1')!.phase, ImportPhase.paused);
      expect(h.engine.current('b1')!.pausedFor, 'unreadable');
      expect((await h.rig.queue.items('b2')).single.state, 'done');
      expect(h.engine.current('b2')!.phase, ImportPhase.done);
      for (final e in h.events) {
        expect('${e.batchId} ${e.pausedFor}', isNot(contains('secret')));
      }
    });

    test(
      'a_defect_in_one_share_pauses_it_is_reported_and_the_next_still_runs',
      () async {
        await h.dispose();
        final gate = Completer<void>();
        h = await Harness.open(
          readWith: (files) =>
              FailingFirstSource(files, gate.future, error: StateError('bug')),
        );
        h.bridge.items = 1;
        h.bridge.declared[0] = 40;
        final errors = <Object>[];

        await runZonedGuarded(() async {
          await h.engine.submit(await h.stage());
          h.bridge.declared[0] = 50;
          h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
          await h.engine.submit(await h.stage());
          gate.complete();
          await h.engine.whenIdle();
        }, (e, s) => errors.add(e));

        expect(errors.single, isA<StateError>());
        expect(h.engine.current('b1')!.phase, ImportPhase.paused);
        expect(h.engine.current('b1')!.pausedFor, 'internal');
        expect(h.engine.current('b2')!.phase, ImportPhase.done);
      },
    );

    test(
      'a_check_that_fails_stops_the_upload_in_flight_and_pauses_the_run',
      () async {
        await h.dispose();
        h = await Harness.open(beforeCheck: () async => throw StateError('db'));
        h.bridge.items = 1;
        h.bridge.declared[0] = 40;
        final release = h.server.hold((s) => s.method == 'PATCH');
        await h.engine.submit(await h.stage());
        await h.server.held!.future;
        await Future<void>.delayed(const Duration(milliseconds: 60));
        release();
        await h.engine.whenIdle();

        expect(
          h.server.seen.where((r) => r.method == 'PATCH'),
          hasLength(1),
          reason: 'no chunk is started after a check saw the stop',
        );
        expect(h.events.last.phase, ImportPhase.paused);
        expect(h.events.last.pausedFor, 'interrupted');
      },
    );

    test('checks_of_an_upload_in_flight_never_overlap', () async {
      await h.dispose();
      h = await Harness.open(
        watchEvery: const Duration(milliseconds: 2),
        beforeCheck: () =>
            Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      h.bridge.items = 1;
      h.bridge.declared[0] = 40;
      final release = h.server.hold((s) => s.method == 'PATCH');
      await h.engine.submit(await h.stage());
      await h.server.held!.future;
      await Future<void>.delayed(const Duration(milliseconds: 150));
      release();
      await h.engine.whenIdle();

      expect(h.engine.checksInFlightPeak, 1);
    });
  });
}

/// Reads like [StagedFiles], except that the first share's read waits for
/// [gate] and then fails with an error that names a path.
final class FailingFirstSource implements StagedSource {
  FailingFirstSource(
    this.files,
    this.gate, {
    this.error = const FileSystemException(
      'read failed',
      '/secret/outside/path',
    ),
  });

  final StagedFiles files;
  final Future<void> gate;
  final Object error;

  @override
  Future<PieceReader> open(ImportItemRow item) async {
    final inner = await files.open(item);
    return item.batchId == 'b1' ? _Failing(inner, gate, error) : inner;
  }
}

final class _Failing implements PieceReader {
  _Failing(this.inner, this.gate, this.error);

  final PieceReader inner;
  final Future<void> gate;
  final Object error;

  @override
  Future<List<int>?> read() async {
    await gate;
    throw error;
  }

  @override
  Future<void> close() => inner.close();
}

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/staging_adoption.dart';

import 'cancel_support.dart';
import 'link_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';
import 'upload_support.dart';

// The order of a sign-out: every batch is stopped first, in one transaction;
// the remote work after it is bounded; nothing can be adopted meanwhile.
void main() {
  late Rig r;

  Future<Rig> open({
    Duration timeout = const Duration(seconds: 10),
    Duration budget = const Duration(seconds: 30),
    ElapsedClock Function()? clock,
  }) async {
    r = await Rig.open(
      abortTimeout: timeout,
      abortBudget: budget,
      abortClock: clock,
    );
    return r;
  }

  tearDown(() async {
    await r.dispose();
    r.stagingWorld.dispose();
  });

  // Two batches, each with a server upload open.
  Future<void> twoBatches() async {
    await r.shareBatch('b1');
    await r.shareBatch('b2');
    await r.openUpload('i1', 'b1');
    await r.openUpload('i2', 'b2', n: 2);
  }

  // Lets the event queue run until [done] holds.
  Future<void> until(bool Function() done) async {
    for (var i = 0; i < 200 && !done(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(done(), isTrue, reason: 'the condition was never reached');
  }

  group('the stop comes before any remote work', () {
    test('every_batch_is_stopped_while_the_first_abort_is_held', () async {
      await open();
      await twoBatches();
      final release = Completer<void>();
      r.aborts.after = (_) => release.future;

      final pending = r.cancellation.signOut();
      await until(() => r.aborts.paths.isNotEmpty);

      // The first abort has not answered; nothing of either batch can go.
      expect(
        [for (final b in await r.queue.batches()) b.state],
        ['cancelled', 'cancelled'],
      );
      expect(r.aborts.paths, hasLength(1));
      for (final id in ['i1', 'i2']) {
        final row = await r.row(id);
        expect(
          (row.state, row.uploadKey, row.uploadPath),
          ('cancelled', null, null),
        );
        final claim = await r.queue.claimStep(
          id,
          identity: await r.queue.identity(id),
          from: 'uploading',
          now: r.clock,
        );
        expect(claim.kind, SendClaimKind.stale, reason: '$id cannot claim');
        expect((await r.uploader.upload(id)).step, UploadStep.notDue);
      }
      expect(r.uploads.calls.length, 2, reason: 'only the two that opened');
      expect(r.files.sent, isEmpty);
      expect(await r.queue.items('b1'), isNotEmpty, reason: 'not cleaned yet');

      release.complete();
      final report = await pending;

      expect(report.batchesCleared, 2);
      expect(r.aborts.paths, hasLength(2));
      expect(await r.queue.batches(), isEmpty);
      expect(await r.area.batch('b1'), isNull);
      expect(await r.area.batch('b2'), isNull);
    });

    test('a_second_batch_cannot_link_while_the_first_abort_is_held', () async {
      await open();
      await r.shareBatch('b1');
      await r.shareBatch('b2');
      await r.openUpload('i1', 'b1');
      await r.addItem('i2', 'b2', 'linking', n: 2);
      final release = Completer<void>();
      r.aborts.after = (_) => release.future;

      final pending = r.cancellation.signOut();
      await until(() => r.aborts.paths.isNotEmpty);
      final link = await r.linker.link('i2');
      release.complete();
      await pending;

      expect(link.result, isNot(LinkResult.linked));
      expect(r.files.sent, isEmpty);
    });

    test('another_account_keeps_working_while_this_one_signs_out', () async {
      await open();
      await twoBatches();
      final other = await Rig.open(scope: grace, restartOf: r);
      addTearDown(other.dispose);
      await other.shareBatch('g1');
      await other.addItem('gi', 'g1', 'uploading');
      final release = Completer<void>();
      r.aborts.after = (_) => release.future;

      final pending = r.cancellation.signOut();
      await until(() => r.aborts.paths.isNotEmpty);

      expect((await other.queue.batch('g1'))!.state, isNot('cancelled'));
      expect((await other.row('gi')).state, 'uploading');
      expect((await other.uploader.upload('gi')).step, UploadStep.uploaded);
      release.complete();
      await pending;
      expect(await other.area.batch('g1'), isNotNull);
      expect(await other.queue.batch('g1'), isNotNull);
    });
  });

  group('the remote work is bounded', () {
    test('an_abort_that_never_answers_does_not_strand_the_cleanup', () async {
      await open(
        timeout: const Duration(milliseconds: 30),
        budget: const Duration(seconds: 5),
      );
      await twoBatches();
      r.aborts.after = (_) => Completer<void>().future;

      final report = await r.cancellation.signOut().timeout(
        const Duration(seconds: 3),
      );

      expect(report.uploadsNotAborted, 2);
      expect(report.uploadsAborted, 0);
      expect(report.batchesCleared, 2);
      expect(await r.queue.batches(), isEmpty);
      expect(await r.area.batch('b1'), isNull);
      expect(await r.area.batch('b2'), isNull);
    });

    test('all_the_aborts_together_stay_within_the_budget', () async {
      // The budget is read from a clock the test moves, never from real time, so a loaded machine
      // cannot change which aborts are tried: each hung abort uses what the test says it used.
      var elapsed = Duration.zero;
      await open(
        timeout: const Duration(milliseconds: 20),
        budget: const Duration(milliseconds: 30),
        clock: () =>
            () => elapsed,
      );
      await r.shareBatch('b1');
      await r.openUpload('i1', 'b1');
      await r.addItem('i2', 'b1', 'uploading', n: 2);
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i2');
      await r.addItem('i3', 'b1', 'uploading', n: 3);
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i3');
      var n = 0;
      r.aborts.after = (_) {
        // The first takes its whole 20 ms, the second the 10 ms that are left.
        elapsed = Duration(milliseconds: ++n == 1 ? 20 : 30);
        return Completer<void>().future;
      };

      final report = await r.cancellation.signOut().timeout(
        const Duration(seconds: 3),
      );

      // The third is not even tried: nothing is left of the budget.
      expect(r.aborts.paths, hasLength(2));
      expect(report.uploadsNotAborted, 3);
      expect(report.batchesCleared, 1);
    });

    test('a_single_cancel_is_bounded_the_same_way', () async {
      await open(
        timeout: const Duration(milliseconds: 30),
        budget: const Duration(seconds: 5),
      );
      await r.shareBatch('b1');
      await r.openUpload('i1', 'b1');
      r.aborts.after = (_) => Completer<void>().future;

      final report = await r.cancellation
          .cancelBatch('b1')
          .timeout(const Duration(seconds: 3));

      expect(report.uploadsNotAborted, 1);
      expect(report.batchesKept, 0);
      expect(await r.area.batch('b1'), isNull);
    });
  });

  // The budget's clock is the test's: what is left is whatever the test says, however the real
  // timers round. A request's own cut-off (a real timer, a few milliseconds) is what ends it.
  group('the budget as the clock reads it', () {
    const timeout = Duration(milliseconds: 20);
    const budget = Duration(milliseconds: 30);
    late Duration elapsed;

    Future<void> openWith({Duration startAt = Duration.zero}) async {
      elapsed = startAt;
      await open(
        timeout: timeout,
        budget: budget,
        clock: () =>
            () => elapsed,
      );
    }

    // Every abort hangs until it is cut off; [onAbort] says what the clock reads then.
    void hang(void Function(int n) onAbort) {
      var n = 0;
      r.aborts.after = (_) {
        onAbort(++n);
        return Completer<void>().future;
      };
    }

    test(
      'a_cut_off_that_ends_the_budget_ends_it_whatever_the_clock_shows',
      () async {
        await openWith();
        await r.shareBatch('b1');
        await r.openUpload('i1', 'b1');
        await r.addItem('i2', 'b1', 'uploading', n: 2);
        r.uploads.script.add(const Killed());
        await r.uploader.upload('i2');
        await r.addItem('i3', 'b1', 'uploading', n: 3);
        r.uploads.script.add(const Killed());
        await r.uploader.upload('i3');
        hang((n) {
          // The first runs to its own limit with 20 ms left; the second gets what is
          // left, and when its timer fires (early, as a rounded timer can) the clock still shows 2 ms.
          if (n == 1) elapsed = const Duration(milliseconds: 10);
          if (n == 2) elapsed = const Duration(milliseconds: 28);
        });

        final report = await r.cancellation.signOut().timeout(
          const Duration(seconds: 3),
        );

        expect(
          r.aborts.paths,
          hasLength(2),
          reason: 'the third is never tried',
        );
        expect(report.uploadsAborted, 0);
        expect(report.uploadsNotAborted, 3);
        expect(report.batchesCleared, 1);
        expect(await r.queue.batches(), isEmpty);
      },
    );

    test('the_end_of_the_budget_holds_across_batches', () async {
      await openWith(startAt: const Duration(milliseconds: 15));
      await twoBatches();
      hang((n) => elapsed = const Duration(milliseconds: 28));

      final report = await r.cancellation.signOut().timeout(
        const Duration(seconds: 3),
      );

      expect(r.aborts.paths, hasLength(1), reason: 'the other batch gets none');
      expect(report.uploadsNotAborted, 2);
      expect(report.batchesCleared, 2, reason: 'the local cleanup goes on');
      expect(await r.queue.batches(), isEmpty);
      expect(await r.area.batch('b1'), isNull);
      expect(await r.area.batch('b2'), isNull);
    });

    test('a_remainder_below_one_timer_tick_is_not_sent', () async {
      await openWith();
      await twoBatches();
      r.aborts.fails = true;
      r.aborts.after = (_) async {
        elapsed = const Duration(microseconds: 29500);
      };

      final report = await r.cancellation.signOut();

      expect(r.aborts.paths, hasLength(1));
      expect(report.uploadsAborted, 0);
      expect(report.uploadsNotAborted, 2);
      expect(report.batchesCleared, 2);
    });

    test('time_that_passes_while_the_session_is_checked_is_not_given_to_a_'
        'request', () async {
      // Read before the check the clock says 0, after it the budget is used up.
      final readings = [Duration.zero, const Duration(microseconds: 29600)];
      await open(
        timeout: timeout,
        budget: budget,
        clock: () =>
            () => readings.length > 1 ? readings.removeAt(0) : readings.first,
      );
      await r.shareBatch('b1');
      await r.openUpload('i1', 'b1');

      final report = await r.cancellation.signOut();

      expect(r.aborts.paths, isEmpty);
      expect(report.uploadsNotAborted, 1);
      expect(report.batchesCleared, 1);
    });

    test('a_single_cancel_ends_the_budget_the_same_way', () async {
      await openWith(startAt: const Duration(milliseconds: 15));
      await r.shareBatch('b1');
      await r.openUpload('i1', 'b1');
      await r.addItem('i2', 'b1', 'uploading', n: 2);
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i2');
      hang((n) => elapsed = const Duration(milliseconds: 28));

      final report = await r.cancellation
          .cancelBatch('b1')
          .timeout(const Duration(seconds: 3));

      expect(r.aborts.paths, hasLength(1));
      expect(report.uploadsNotAborted, 2);
      expect(report.batchesKept, 0);
      expect(await r.area.batch('b1'), isNull);
    });

    test('an_abort_that_times_out_by_itself_does_not_end_the_budget', () async {
      // 15 ms are left, less than one request may take: the limit is the budget's.
      await openWith(startAt: const Duration(milliseconds: 15));
      await twoBatches();
      r.aborts.after = (_) async => throw TimeoutException('its own client');

      final report = await r.cancellation.signOut();

      expect(r.aborts.paths, hasLength(2), reason: 'the budget is not used up');
      expect(report.uploadsNotAborted, 2);
      expect(report.batchesCleared, 2);
    });

    test(
      'a_request_that_answers_in_time_is_counted_and_spends_nothing_more',
      () async {
        await openWith();
        await twoBatches();

        final report = await r.cancellation.signOut();

        expect(r.aborts.paths, hasLength(2));
        expect(report.uploadsAborted, 2);
        expect(report.uploadsNotAborted, 0);
      },
    );
  });

  group('a folder created while the account signs out', () {
    test('a_create_answering_after_the_sign_out_leaves_no_record', () async {
      await open();
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      // The recorded folder is gone from Files, so the run creates a new one.
      r.landingFiles.trash(FakeFilesLinks.landing);
      final reached = Completer<void>();
      final release = Completer<void>();
      r.landingFiles.afterCall = (c) async {
        if (c != 'createFolder') return;
        r.landingFiles.afterCall = null;
        reached.complete();
        await release.future;
      };
      final pending = r.landing.prepare('b1');
      await reached.future;
      final atAnswer = r.landingFiles.calls;

      final report = await r.cancellation.signOut();
      release.complete();
      final out = await pending;

      expect(report.clean, isTrue);
      expect(out.isReady, isFalse);
      expect(out.reason, isNotNull);
      expect(r.landingFiles.calls, atAnswer, reason: 'no request after it');
      expect(await r.queue.landingFolder('h1'), isNull, reason: 'no record');
      expect(await r.queue.batches(), isEmpty);
      expect(await r.queue.items('b1'), isEmpty);
      expect(await r.area.batch('b1'), isNull);
    });

    test(
      'a_closed_handle_records_no_created_folder_even_for_a_live_batch',
      () async {
        await open();
        await r.shareBatch('b1');
        await r.queue.database.customStatement('DELETE FROM landing_folder');
        r.queue.closeForSignOut();

        final refused = await r.queue.recordCreatedLandingFolder(
          'b1',
          expectedPrior: null,
          folderId: 'stube:files:folder:late',
          name: 'late',
          now: t0,
        );

        expect(refused, 'signing_out');
        expect(await r.queue.landingFolder('h1'), isNull);
      },
    );

    test('a_cancelled_batch_records_no_created_folder', () async {
      await open();
      await r.shareBatch('b1');
      await r.queue.database.customStatement('DELETE FROM landing_folder');
      await r.queue.cancelBatch('b1');

      final refused = await r.queue.recordCreatedLandingFolder(
        'b1',
        expectedPrior: null,
        folderId: 'stube:files:folder:late',
        name: 'late',
        now: t0,
      );

      expect(refused, 'cancelled');
      expect(await r.queue.landingFolder('h1'), isNull);
    });
  });

  group('nothing is adopted while the account signs out', () {
    test('the_handle_takes_no_new_batch_item_or_landing_folder', () async {
      await open();
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      final release = Completer<void>();
      r.aborts.after = (_) => release.future;
      await r.queue.saveUploadState(
        (await r.row('i1')).createKey,
        blake3: Rig.hashOf(1),
        size: (await r.row('i1')).size,
        key: 'open-key',
        path: '/api/v1/uploads/open',
      );
      // The path is stored: the stop has an abort to make.
      final pending = r.cancellation.signOut();
      await until(() => r.aborts.paths.isNotEmpty);

      expect(r.queue.isClosing, isTrue);
      await expectLater(
        r.queue.createBatch(
          id: 'late',
          owner: r.queue.scope,
          householdId: 'h1',
          createdAt: t0,
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        r.queue.recordLandingFolder(
          owner: r.queue.scope,
          householdId: 'h1',
          folderId: 'stube:files:folder:late',
          name: 'late',
          now: t0,
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      release.complete();
      await pending;
      expect(await r.queue.batch('late'), isNull);
      expect(await r.queue.landingFolder('h1'), isNull);
    });

    test('a_confirmed_share_is_not_adopted_during_the_teardown', () async {
      await open();
      await r.shareBatch('b1');
      await r.openUpload('i1', 'b1');
      await staging.stage(r.area, 'c1', ['c1-file']);
      await (await r.area.batch('c1'))!.confirm(householdId: 'h1');
      final release = Completer<void>();
      r.aborts.after = (_) => release.future;

      final pending = r.cancellation.signOut();
      await until(() => r.aborts.paths.isNotEmpty);
      await expectLater(
        r.area.adopt('c1', r.queue),
        throwsA(isA<ImportAccountClosing>()),
      );
      release.complete();
      await pending;

      expect(await r.queue.batch('c1'), isNull);
      expect(await r.queue.batches(), isEmpty);
    });

    test('a_closed_handle_takes_no_item_even_for_a_live_batch', () async {
      await open();
      await r.shareBatch('b1');
      r.queue.closeForSignOut();

      await expectLater(
        r.addItem('i9', 'b1', 'uploading', n: 9),
        throwsA(isA<ImportAccountClosing>()),
      );
      expect(await r.queue.item('i9'), isNull);
    });

    test(
      'an_item_cannot_be_added_to_a_batch_that_is_being_torn_down',
      () async {
        await open();
        await r.shareBatch('b1');
        await r.openUpload('i1', 'b1');
        final release = Completer<void>();
        r.aborts.after = (_) => release.future;

        final pending = r.cancellation.signOut();
        await until(() => r.aborts.paths.isNotEmpty);
        await expectLater(
          r.addItem('i9', 'b1', 'uploading', n: 9),
          throwsA(isA<ImportQueueException>()),
        );
        release.complete();
        await pending;
      },
    );
  });
}

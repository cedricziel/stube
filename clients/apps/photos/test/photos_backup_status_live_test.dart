// The live run in the Backup screen (mobile-apps 18.1c): a controller's run observer, first fed
// hand-made reports against a real in-memory ledger, then a real [ForegroundRun] over the real
// ledger, staged copies and upload pipeline (SDK fake upload server, scripted Files side,
// synthetic library) shown by the real screen.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:drift/drift.dart'
    show
        ApplyInterceptor,
        QueryExecutor,
        QueryExecutorUser,
        Variable,
        QueryInterceptor,
        TransactionExecutor,
        driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/run_card.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/upload.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_core/test/support/abort_aware_client.dart';
import '../../../packages/stube_core/test/support/fake_upload_server.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _otherScope = AccountScope(server: 'https://home.example', account: 'bo');
final _t0 = DateTime.utc(2026, 3, 1);

RunProgress _p({
  int run = 1,
  RunPhase phase = RunPhase.transferring,
  int found = 0,
  int? total,
  int done = 0,
  int skipped = 0,
  int failed = 0,
  int waiting = 0,
  int active = 0,
  int bytes = 0,
  int? bytesTotal,
  String? stop,
  String? holding,
  int? left,
  int over = 0,
  int? already,
}) => RunProgress(
  runId: run,
  phase: phase,
  itemsFound: found,
  itemsTotal: total,
  itemsDone: done,
  itemsSkipped: skipped,
  itemsFailed: failed,
  itemsWaiting: waiting,
  itemsActive: active,
  alreadyBackedUp: already,
  itemsLeft: left,
  itemsOver: over,
  bytesDone: bytes,
  bytesTotal: bytesTotal,
  stopReason: stop,
  holding: holding,
);

RunProgress _end(int run, {String? stop, int done = 0, int total = 0}) => _p(
  run: run,
  phase: RunPhase.ended,
  found: total,
  total: total,
  done: done,
  stop: stop,
);

/// Counts the reads of the ledger's status and can hold one, after it has read and before it
/// ends, until a test lets it go. The ledger runs one transaction at a time, so writes asked
/// meanwhile wait for the held read.
final class _Reads extends QueryInterceptor {
  int reads = 0;
  int selects = 0;

  /// The reads of the status fail.
  var fail = false;
  final _held = <int, Completer<void>>{};
  var _reading = false;
  var _index = 0;

  /// Holds the read with this index (counted from 0) when it has read everything.
  Completer<void> holdRead(int index) => _held[index] = Completer<void>();

  Completer<void>? _opening;

  /// Holds the next transaction before it takes the connection, so a later one can go first.
  Completer<void> holdNextOpen() => _opening = Completer<void>();

  @override
  Future<bool> ensureOpen(
    QueryExecutor executor,
    QueryExecutorUser user,
  ) async {
    final hold = _opening;
    if (hold != null && executor is TransactionExecutor) {
      _opening = null;
      await hold.future;
    }
    return super.ensureOpen(executor, user);
  }

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    selects++;
    // Each read of the status counts its items once, in a grouped query.
    if (statement.contains('GROUP BY worst')) {
      _reading = true;
      _index = reads++;
      if (fail) {
        _reading = false;
        throw StateError('no read');
      }
    }
    return super.runSelect(executor, statement, args);
  }

  @override
  Future<void> commitTransaction(TransactionExecutor inner) async {
    if (_reading) {
      _reading = false;
      await _held[_index]?.future;
    }
    return super.commitTransaction(inner);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  group('the observer of a controller', () {
    late BackupLedger ledger;
    late _Reads reads;
    late PhotosBackupStatusController controller;

    Future<BackupLedger> open(AccountScope scope, [_Reads? gate]) async {
      final memory = NativeDatabase.memory();
      final l = await BackupLedger.open(
        gate == null ? memory : memory.interceptWith(gate),
        scope,
      );
      await l.registerDevice(
        id: 'dev-1',
        owner: scope,
        household: 'h1',
        name: 'iPhone',
        createdAt: _t0,
      );
      return l;
    }

    const readEvery = Duration(milliseconds: 20);

    PhotosBackupStatusController controllerOn(BackupLedger l) =>
        PhotosBackupStatusController(
          ledger: l,
          deviceId: 'dev-1',
          readEvery: readEvery,
        );

    /// Waits until the ledger was read [count] times in all.
    Future<void> untilRead(int count) async {
      for (var i = 0; reads.reads < count && i < 500; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
      await pumpEventQueue();
    }

    Future<void> done(String id) => ledger.database.customUpdate(
      "UPDATE asset SET status = 'done' WHERE local_id = ?",
      variables: [Variable.withString(id)],
      updates: {ledger.database.assets},
    );

    PhotosBackupStatus now() => controller.status.value!;

    Future<void> scanned(List<String> ids) => ledger
        .recordScan('dev-1', [
          for (final id in ids)
            ScannedResource(
              localId: id,
              resource: 'photo',
              modifiedAt: _t0,
              takenAt: _t0,
            ),
        ])
        .then((_) {});

    Future<void> completedRun({String? stopReason}) async {
      final id = await ledger.startRun(trigger: 'user', at: _t0);
      await ledger.endRun(
        id,
        at: _t0.add(const Duration(minutes: 3)),
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
        stopReason: stopReason,
      );
    }

    setUp(() async {
      reads = _Reads();
      ledger = await open(_scope, reads);
      controller = controllerOn(ledger);
    });
    tearDown(() async {
      controller.dispose();
      await ledger.close();
    });

    test('what_is_left_is_the_number_the_phone_shows', () async {
      await controller.refresh();
      final report = _p(
        found: 9,
        done: 5,
        failed: 1,
        already: 2,
        left: 288,
        over: 12,
      );

      controller.runObserver(report);

      final progress = now().progress!;
      expect((progress.leftItems, progress.totalItems), (288, 300));
      expect(progress.doneItems, 7, reason: 'what the server had is done too');
      expect(runCardWords(report), '${progress.leftItems} left');
    });

    test('a_run_with_nothing_to_do_only_looks_through_the_library', () async {
      await controller.refresh();

      controller.runObserver(_p(left: 0));

      expect(now().progress!.totalItems, isNull);
    });

    test('a_report_before_the_library_is_read_has_no_total', () async {
      await controller.refresh();

      controller.runObserver(
        _p(phase: RunPhase.discovering, found: 3, done: 1, bytes: 10),
      );

      expect(now().phase, PhotosBackupPhase.backingUp);
      final progress = now().progress!;
      expect(progress.doneItems, 1);
      expect(progress.totalItems, isNull);
      expect(progress.doneBytes, 10);
      expect(progress.totalBytes, isNull);
    });

    test('bytes_are_the_finished_items_and_no_item_under_way', () async {
      await controller.refresh();

      controller.runObserver(
        _p(found: 5, total: 5, done: 2, active: 2, bytes: 20, bytesTotal: 50),
      );

      final progress = now().progress!;
      expect(
        (
          progress.doneItems,
          progress.totalItems,
          progress.doneBytes,
          progress.totalBytes,
        ),
        (2, 5, 20, 50),
      );
      expect(progress.currentName, isNull, reason: 'no name leaves the run');
      expect(progress.currentBytesSent, isNull);
      expect(progress.currentBytesTotal, isNull);
    });

    test('a_report_before_the_first_read_is_shown_and_read_later', () async {
      controller.runObserver(_p(found: 2, total: 2, done: 1, active: 1));
      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(reads.reads, 0, reason: 'a report reads nothing');

      await controller.refresh();

      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().progress!.doneItems, 1);
    });

    test('everything_left_waiting_is_a_wait_not_work', () async {
      await controller.refresh();

      controller.runObserver(
        _p(found: 3, total: 3, done: 2, waiting: 1, bytes: 20, bytesTotal: 30),
      );

      expect(now().phase, PhotosBackupPhase.waiting);
      expect(now().hold, PhotosBackupHold.serverBusy);
      expect(now().waitingCount, 1);

      controller.runObserver(
        _p(found: 4, total: 4, done: 2, waiting: 1, active: 1),
      );
      expect(
        now().phase,
        PhotosBackupPhase.backingUp,
        reason: 'a transfer is under way',
      );

      controller.runObserver(
        _p(phase: RunPhase.discovering, found: 3, done: 2, waiting: 1),
      );
      expect(
        now().phase,
        PhotosBackupPhase.backingUp,
        reason: 'the library is still being read',
      );

      controller.runObserver(_p(found: 5, total: 5, done: 2, waiting: 1));
      expect(
        now().phase,
        PhotosBackupPhase.backingUp,
        reason: 'two items have not had their turn',
      );
    });

    test('a_row_promises_a_next_try_only_while_a_run_is_going', () async {
      await scanned(['A']);
      const key = AssetKey(deviceId: 'dev-1', localId: 'A', resource: 'photo');
      await ledger.markHashing(key);
      await ledger.recordHash(key, blake3: 'a' * 64, size: 1);
      await ledger.markUploading(key);
      final until = DateTime.now().add(const Duration(hours: 1));
      await ledger.deferItem(
        key,
        until.toUtc(),
        ifGeneration: (await ledger.asset(key))!.generation!,
      );
      await controller.refresh();

      controller.runObserver(_p(found: 1, total: 1, waiting: 1));
      expect(now().waiting.single.hold, PhotosBackupHold.serverBusy);
      expect(now().waiting.single.retryAt, isNotNull);

      controller.runObserver(
        _p(found: 1, total: 1, phase: RunPhase.ended, stop: 'offline'),
      );
      await pumpEventQueue();

      expect(now().waiting.single.hold, PhotosBackupHold.stillWaiting);
      expect(now().waiting.single.retryAt, isNull);
    });

    test('not_backed_up_counts_down_while_a_run_goes', () async {
      await scanned(['A', 'B', 'C']);
      await controller.refresh();
      expect(now().waitingCount, 3);

      await done('A');
      controller.runObserver(_p(found: 3, total: 3, done: 1));
      await untilRead(2);

      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().waitingCount, 2);
      expect([
        for (final w in now().waiting) w.id.split('|').first,
      ], unorderedEquals(['B', 'C']));

      await done('B');
      controller.runObserver(_p(found: 3, total: 3, done: 2));
      await untilRead(3);

      expect(now().waitingCount, 1);
    });

    test('a_run_in_which_nothing_moves_reads_nothing_more', () async {
      await scanned(['A']);
      await controller.refresh();
      controller.runObserver(_p(found: 1, total: 1));
      await untilRead(2);

      controller
        ..runObserver(_p(found: 1, total: 1, holding: 'waiting-for-wifi'))
        ..runObserver(_p(found: 1, total: 1, active: 1));
      await Future<void>.delayed(readEvery * 10);

      expect(reads.reads, 3, reason: 'only once, as the wait begins');
    });

    test('a_ledger_that_cannot_be_read_mid_run_keeps_what_was_shown', () async {
      await scanned(['A', 'B']);
      await controller.refresh();
      reads.fail = true;

      controller.runObserver(_p(found: 2, total: 2, done: 1));
      await untilRead(2);

      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().waitingCount, 2);
      reads.fail = false;
    });

    test('many_reports_are_one_read', () async {
      await controller.refresh();
      final before = (reads.reads, reads.selects);

      for (var i = 1; i <= 200; i++) {
        controller.runObserver(
          _p(
            phase: i < 100 ? RunPhase.discovering : RunPhase.transferring,
            found: i,
            total: i < 100 ? null : 200,
            done: i,
          ),
        );
      }

      await pumpEventQueue();
      expect((reads.reads, reads.selects), before);
      expect(now().progress!.doneItems, 200);
      await Future<void>.delayed(readEvery * 10);
      expect(reads.reads, before.$1 + 1);
    });

    test('an_older_run_cannot_overwrite_the_current_one', () async {
      await controller.refresh();
      controller.runObserver(_p(run: 2, found: 4, total: 4, done: 1));

      controller.runObserver(_p(found: 9, total: 9, done: 9));
      controller.runObserver(_end(1, done: 9, total: 9));

      expect(now().progress!.doneItems, 1);
      expect(now().progress!.totalItems, 4);
      expect(reads.reads, 1, reason: 'the end of an older run reads nothing');

      controller.runObserver(_p(run: 3, found: 1, total: 1));
      expect(now().progress!.totalItems, 1, reason: 'a newer run replaces it');
    });

    test('nothing_follows_the_end_of_a_run', () async {
      await controller.refresh();
      controller.runObserver(_p(found: 2, total: 2, done: 1));
      controller.runObserver(_end(1, done: 2, total: 2));
      await pumpEventQueue();
      final ended = now();

      controller.runObserver(_p(found: 2, total: 2, done: 1));
      controller.runObserver(_end(1, stop: 'waiting-for-wifi'));
      await pumpEventQueue();

      expect(now(), same(ended));
      expect(reads.reads, 2, reason: 'one read at the start, one at the end');
    });

    test('the_end_of_a_run_reads_the_ledger_once', () async {
      await scanned(['A']);
      await completedRun();
      await controller.refresh();
      controller.runObserver(_p(found: 1, total: 1, done: 1));
      final before = reads.reads;

      controller.runObserver(_end(1, done: 1, total: 1));
      await pumpEventQueue();

      expect(reads.reads, before + 1);
      expect(now().phase, PhotosBackupPhase.idle);
      expect(now().progress, isNull);
      expect(now().lastRun, isNotNull);
    });

    test('a_read_from_before_the_end_cannot_overwrite_the_end', () async {
      await scanned(['A', 'B']);
      final slow = reads.holdRead(0);
      final firstRead = controller.refresh();
      await pumpEventQueue();
      controller.runObserver(_p(found: 2, total: 2, done: 1));
      final counts = <int>[];
      controller.status.addListener(() => counts.add(now().waitingCount));
      final write = scanned(['C']);

      controller.runObserver(_end(1, done: 3, total: 3));
      slow.complete();
      await Future.wait([firstRead, write]);
      while (reads.reads < 2 || now().waitingCount != 3) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }

      expect(
        counts,
        [3],
        reason: 'the read that saw two items, with the run going, never showed',
      );
    });

    test('overlapping_refreshes_show_the_newest_read_last', () async {
      await scanned(['A']);
      final slow = reads.holdRead(0);
      final first = controller.refresh();
      await pumpEventQueue();
      final counts = <int>[];
      controller.status.addListener(() => counts.add(now().waitingCount));
      final write = scanned(['B', 'C']);
      final second = controller.refresh();

      slow.complete();
      await Future.wait([first, write, second]);

      expect(now().waitingCount, 3);
      expect(counts, [1, 3]);
    });

    group('while the read after the end is held, after a clean scan', () {
      // A ledger that says "up to date": one item done and a run that took everything.
      Future<void> cleanScan() async {
        await scanned(['A']);
        const key = AssetKey(
          deviceId: 'dev-1',
          localId: 'A',
          resource: 'photo',
        );
        await ledger.markHashing(key);
        await ledger.recordHash(key, blake3: 'a' * 64, size: 10);
        await ledger.markUploading(key);
        await ledger.markLinking(key);
        await ledger.markDone(key, fileId: 'stube:files:file:1', fileName: 'A');
        await completedRun();
        await controller.refresh();
        expect(now().isClean, isTrue);
      }

      for (final reason in [
        'cancelled',
        'account-switched',
        'files-unreachable',
        'error',
      ]) {
        test(
          'a_${reason.replaceAll('-', '_')}_end_is_not_up_to_date',
          () async {
            await cleanScan();
            final read = reads.holdRead(reads.reads);
            controller.runObserver(_p(found: 1, total: 1, active: 1));

            controller.runObserver(_end(1, stop: reason, total: 1));
            await pumpEventQueue();

            expect(reads.reads, 2, reason: 'the read after the end is held');
            expect(now().isClean, isFalse);
            expect(now().phase, PhotosBackupPhase.unknown);
            expect(now().progress, isNull);
            expect(now().lastRunError, reason == 'error');
            read.complete();
          },
        );
      }

      test(
        'a_run_that_ended_system_full_says_more_goes_out_next_time',
        () async {
          await cleanScan();
          controller.runObserver(_p(found: 1, total: 1, active: 1));

          controller.runObserver(_end(1, stop: 'system-full', total: 1));
          await pumpEventQueue();

          expect(now().hold, PhotosBackupHold.systemFull);
          expect(now().phase, PhotosBackupPhase.waiting);
          expect(now().holdEnded, isTrue);
          expect(now().isClean, isFalse, reason: 'never up to date');
        },
      );

      test('a_known_hold_is_shown_at_once', () async {
        await cleanScan();
        final read = reads.holdRead(reads.reads);
        controller.runObserver(_p(found: 1, total: 1, active: 1));

        controller.runObserver(_end(1, stop: 'waiting-for-wifi', total: 1));
        await pumpEventQueue();

        expect(now().phase, PhotosBackupPhase.waiting);
        expect(now().hold, PhotosBackupHold.waitingForWifi);
        expect(now().isClean, isFalse);
        read.complete();
      });

      test('a_run_that_took_everything_keeps_the_run_until_the_read', () async {
        await cleanScan();
        final read = reads.holdRead(reads.reads);
        controller.runObserver(_p(found: 1, total: 1, done: 1));
        final shown = now();

        controller.runObserver(_end(1, done: 1, total: 1));
        await pumpEventQueue();

        expect(now(), same(shown));
        read.complete();
        await pumpEventQueue();
        expect(now().phase, PhotosBackupPhase.idle);
        expect(now().isClean, isTrue);
      });

      test(
        'a_ledger_that_still_says_clean_cannot_call_a_stopped_run_done',
        () async {
          await cleanScan();
          controller.runObserver(_p(found: 1, total: 1, active: 1));

          controller.runObserver(_end(1, stop: 'cancelled', total: 1));
          await Future<void>.delayed(const Duration(milliseconds: 20));

          expect(reads.reads, 2, reason: 'the read after the end is applied');
          expect(now().isClean, isFalse);
          expect(now().phase, PhotosBackupPhase.unknown);
        },
      );

      test('the_read_then_says_what_the_ledger_knows', () async {
        await cleanScan();
        final read = reads.holdRead(reads.reads);
        await completedRun(stopReason: 'error');
        controller.runObserver(_p(found: 1, total: 1, active: 1));
        controller.runObserver(_end(1, stop: 'error', total: 1));
        await pumpEventQueue();

        read.complete();
        await Future<void>.delayed(const Duration(milliseconds: 20));

        expect(now().lastRunError, isTrue);
        expect(now().isClean, isFalse);
        expect(now().phase, PhotosBackupPhase.unknown);
      });
    });

    test('counts_from_before_the_run_are_not_shown_as_what_is_left', () async {
      await scanned(['A', 'B']);
      await completedRun();
      await controller.refresh();
      expect(now().phase, PhotosBackupPhase.idle);
      expect(now().waitingCount, 2);
      final read = reads.holdRead(reads.reads);
      controller.runObserver(_p(found: 2, total: 2, active: 1));

      controller.runObserver(_end(1, stop: 'cancelled', total: 2));
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.unknown);
      read.complete();
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(now().phase, PhotosBackupPhase.idle, reason: 'the read says so');
      expect(now().waitingCount, 2);
    });

    test('an_older_read_that_ends_last_changes_nothing', () async {
      await scanned(['A']);
      final late = reads.holdNextOpen();
      final older = controller.refresh();
      await pumpEventQueue();
      final shown = <PhotosBackupStatus>[];
      controller.status.addListener(() => shown.add(now()));

      await controller.refresh();
      expect(shown, hasLength(1));
      final newest = now();
      late.complete();
      await older;

      expect(shown, hasLength(1), reason: 'the older read ended last');
      expect(now(), same(newest));
    });

    test('a_stop_reason_with_words_is_kept_until_the_next_run', () async {
      await scanned(['A']);
      await completedRun();
      await controller.refresh();

      controller.runObserver(_p(found: 1, total: 1, active: 1));
      controller.runObserver(_end(1, stop: 'waiting-for-wifi', total: 1));
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.waiting);
      expect(now().hold, PhotosBackupHold.waitingForWifi);
      await controller.refresh();
      expect(now().hold, PhotosBackupHold.waitingForWifi);

      controller.runObserver(_p(run: 2, found: 1, total: 1, active: 1));
      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().hold, isNull);
    });

    test('a_stop_that_needs_the_person_is_paused', () async {
      await controller.refresh();

      controller.runObserver(_end(1, stop: 'sign-in-required', total: 1));
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.paused);
      expect(now().hold, PhotosBackupHold.signInRequired);
    });

    test('a_run_that_gave_up_on_a_busy_server_says_so', () async {
      await scanned(['A']);
      await completedRun(stopReason: 'server-busy');
      await controller.refresh();

      controller.runObserver(_end(1, stop: 'server-busy', total: 1));
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.paused);
      expect(now().hold, PhotosBackupHold.serverStillBusy);
      expect(now().hold!.message, contains('Back up now'));
      expect(now().waiting.single.hold, PhotosBackupHold.serverStillBusy);
    });

    test('a_run_that_waits_for_the_home_server_names_it', () async {
      await scanned(['A']);
      await controller.refresh();

      controller.runObserver(
        _p(found: 1, total: 1, holding: 'server-unreachable'),
      );

      expect(now().phase, PhotosBackupPhase.waiting);
      expect(now().hold!.message, 'Waiting for Stube');
      expect(now().holdEnded, isFalse);
    });

    test(
      'a_press_that_waits_for_the_server_is_shown_over_the_last_run',
      () async {
        await scanned(['A']);
        await completedRun(stopReason: 'cancelled');
        await controller.refresh();
        controller.runObserver(_end(1, stop: 'cancelled', total: 1));
        await pumpEventQueue();

        controller.showStart(
          const PhotosBackupStartWait(PhotosBackupHold.serverUnreachable),
        );
        expect(now().phase, PhotosBackupPhase.waiting);
        expect(now().holdEnded, isFalse);
        expect(now().waiting.single.hold, PhotosBackupHold.queued);

        controller.showStart(
          const PhotosBackupStartWait(
            PhotosBackupHold.serverUnreachable,
            ended: true,
          ),
        );
        expect(now().holdEnded, isTrue);
        expect(now().waiting.single.hold, PhotosBackupHold.notStarted);

        controller.showStart(null);
        expect(now().hold, isNull);
      },
    );

    test('a_run_that_waits_counts_what_is_really_left', () async {
      await scanned(['A', 'B', 'C']);
      await controller.refresh();
      expect(now().waitingCount, 3);
      const key = AssetKey(deviceId: 'dev-1', localId: 'A', resource: 'photo');
      await ledger.markHashing(key);
      await ledger.recordHash(key, blake3: 'a' * 64, size: 10);
      await ledger.markUploading(key);
      await ledger.markLinking(key);
      await ledger.markDone(key, fileId: 'stube:files:file:1', fileName: 'A');

      final waiting = _p(
        found: 3,
        total: 3,
        done: 1,
        holding: 'server-unreachable',
      );
      controller.runObserver(waiting);
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.waiting);
      expect(now().waitingCount, 2);
      expect(now().waiting, hasLength(2));
      expect(now().savedCount, 1);
      final since = now().heldSince;
      expect(since, isNotNull);
      final read = reads.reads;
      controller.runObserver(waiting);
      await pumpEventQueue();
      expect(reads.reads, read, reason: 'read once as the wait begins');
      expect(now().heldSince, since, reason: 'the wait began once');

      controller.runObserver(_p(found: 3, total: 3, done: 1, active: 1));
      await pumpEventQueue();
      expect(now().heldSince, isNull);
    });

    test('after_a_run_nothing_is_said_to_wait_for_its_turn', () async {
      await scanned(['A']);
      await completedRun(stopReason: 'server-unreachable');
      await controller.refresh();

      controller.runObserver(_end(1, stop: 'server-unreachable', total: 1));
      await pumpEventQueue();

      expect(now().hold, PhotosBackupHold.serverUnreachable);
      expect(now().holdEnded, isTrue);
      expect(now().waiting.single.hold, PhotosBackupHold.notStarted);
      expect(
        now().waiting.single.hold.message,
        'Press “Back up now” to carry on',
      );
    });

    test('a_stop_without_words_says_nothing_it_does_not_know', () async {
      await scanned(['A']);
      await completedRun(stopReason: 'files-unreachable');
      await controller.refresh();

      controller.runObserver(_end(1, stop: 'files-unreachable', total: 1));
      await pumpEventQueue();

      expect(now().phase, PhotosBackupPhase.idle);
      expect(now().hold, isNull);
      expect(now().lastRunError, isFalse);
      expect(now().isClean, isFalse);
      expect(now().waitingCount, 1);
    });

    test('a_run_that_ended_in_an_error_says_so_and_is_not_clean', () async {
      await controller.refresh();

      controller.runObserver(_p(found: 1, total: 1, active: 1));
      controller.runObserver(_end(1, stop: 'error', total: 1));
      await pumpEventQueue();

      expect(now().lastRunError, isTrue);
      expect(now().isClean, isFalse);

      controller.runObserver(_p(run: 2, found: 1, total: 1, active: 1));
      expect(now().lastRunError, isFalse, reason: 'a new run starts afresh');
    });

    test('a_run_that_took_everything_is_clean_after_the_read', () async {
      await scanned(['A']);
      await ledger.markHashing(
        const AssetKey(deviceId: 'dev-1', localId: 'A', resource: 'photo'),
      );
      await controller.refresh();
      controller.runObserver(_p(found: 1, total: 1, done: 1));

      await completedRun();
      controller.runObserver(_end(1, done: 1, total: 1));
      await pumpEventQueue();

      expect(now().lastRunError, isFalse);
      expect(now().phase, PhotosBackupPhase.idle);
    });

    test('an_unreadable_ledger_during_a_run_keeps_the_progress', () async {
      await ledger.close();
      await controller.refresh();
      expect(now().phase, PhotosBackupPhase.unreadable);

      controller.runObserver(_p(found: 2, total: 2, done: 1, active: 1));

      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().progress!.doneItems, 1);
      ledger = await open(_scope, reads);
    });

    test('a_report_after_disposal_changes_nothing_and_reads_nothing', () async {
      await controller.refresh();
      controller.runObserver(_p(found: 2, total: 2, done: 1));
      final shown = now();
      final readsBefore = reads.reads;

      controller.dispose();
      controller.runObserver(_p(found: 2, total: 2, done: 2));
      controller.runObserver(_end(1, done: 2, total: 2));
      await pumpEventQueue();

      expect(controller.status.value, same(shown));
      expect(reads.reads, readsBefore);
    });

    test('a_read_that_ends_after_disposal_changes_nothing', () async {
      await scanned(['A']);
      final slow = reads.holdRead(0);
      final read = controller.refresh();
      await pumpEventQueue();

      controller.dispose();
      slow.complete();
      await read;

      expect(controller.status.value, isNull);
    });

    test('retrying_failed_items_keeps_a_run_on_screen', () async {
      await scanned(['A']);
      final key = const AssetKey(
        deviceId: 'dev-1',
        localId: 'A',
        resource: 'photo',
      );
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await ledger.markHashing(key);
        await ledger.recordFailure(key, problem: 'read-failed');
      }
      await controller.refresh();
      controller.runObserver(_p(found: 2, total: 2, done: 1, active: 1));

      final retry = controller.retryFailed();
      expect(now().retryingFailed, isTrue);
      expect(now().phase, PhotosBackupPhase.backingUp);
      await retry;

      expect(now().retryingFailed, isFalse);
      expect(now().phase, PhotosBackupPhase.backingUp);
      expect(now().failedCount, 0);
    });
  });

  group('a real run in the Backup screen', () {
    late Directory dir;
    late Directory staging;
    late BackupLedger ledger;
    late _Reads reads;
    late StagedCopies copies;
    late FakeUploadServer server;
    late _Linker linker;
    late _Library library;
    late File lockFile;
    late DeviceConditions conditions;
    late PhotosBackupStatusController controller;
    late List<PhotosBackupStatus> seen;
    var keyCount = 0;
    var clock = DateTime.utc(2026, 4, 1);
    var verify = () async => const DeviceFolderDone() as DeviceFolderResult;

    LibraryAsset photo(int n) => LibraryAsset(
      localId: 'p$n',
      kind: LibraryKind.photo,
      originalName: 'IMG_$n.jpg',
      modifiedAt: _t0.add(Duration(days: n)),
      takenAt: _t0.add(Duration(days: n)),
    );

    ForegroundRun runnerOn(
      BackupLedger l,
      RunObserver observer, {
      String device = 'dev-1',
    }) => ForegroundRun(
      ledger: l,
      deviceId: device,
      source: library,
      copies: copies,
      pipeline: UploadPipeline(
        ledger: l,
        deviceId: device,
        copies: copies,
        linker: linker,
        jitter: () => 0,
        uploaderFor: (store) => ResumableUploader(
          client: StubeClient(
            baseUrl: Uri.parse('https://home.example.org'),
            bearerToken: () => 'tok',
            httpClient: AbortAwareClient(server.client),
          ),
          store: store,
          chunkBytes: 4,
          newIdempotencyKey: () => 'key-${++keyCount}',
        ),
      ),
      verifyFolder: () => verify(),
      policy: const BackupPolicy(),
      conditions: () async => conditions,
      lockFile: lockFile,
      freeBytes: () async => 100 << 30,
      observer: observer,
      clock: () => clock,
      sleep: (d) async => clock = clock.add(d),
    );

    Future<ForegroundRunResult> start([
      BackupLedger? on,
      RunObserver? observer,
    ]) => runnerOn(
      on ?? ledger,
      observer ?? controller.runObserver,
    ).run(origin: RunOrigin.explicit);

    Future<void> show(WidgetTester tester, [PhotosBackupStatusController? c]) {
      final shown = c ?? controller;
      return tester
          .pumpWidget(
            MaterialApp(
              theme: StubeTheme.light(),
              home: PhotosBackupStatusScreen(
                status: shown.status,
                onRetryFailed: shown.retryFailed,
                onReload: shown.refresh,
                now: () => DateTime(2026, 4, 1, 12),
              ),
            ),
          )
          .then((_) => tester.pump());
    }

    /// Leaves the screen while its run goes on.
    Future<void> leave(WidgetTester tester) async {
      await tester.pumpWidget(const SizedBox());
      controller.dispose();
    }

    Future<void> until(
      WidgetTester tester,
      bool Function(PhotosBackupStatus status) done,
    ) async {
      await tester.runAsync(() async {
        for (var i = 0; i < 1000; i++) {
          final value = controller.status.value;
          if (value != null && done(value)) return;
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
        fail('the status never got there: $seen');
      });
      await tester.pump();
    }

    setUp(() async {
      dir = Directory.systemTemp.createTempSync('live');
      staging = Directory('${dir.path}/staging')..createSync();
      lockFile = File('${dir.path}/backup.lock');
      reads = _Reads();
      ledger = await BackupLedger.open(
        NativeDatabase.memory().interceptWith(reads),
        _scope,
      );
      await ledger.registerDevice(
        id: 'dev-1',
        owner: _scope,
        household: 'h1',
        name: 'Pixel',
        createdAt: _t0,
      );
      copies = StagedCopies(staging, deviceId: 'dev-1');
      server = FakeUploadServer();
      linker = _Linker();
      library = _Library();
      conditions = const DeviceConditions(
        network: NetworkState(link: NetworkLink.wifi),
      );
      keyCount = 0;
      clock = DateTime.utc(2026, 4, 1);
      verify = () async => const DeviceFolderDone();
      controller = PhotosBackupStatusController(
        ledger: ledger,
        deviceId: 'dev-1',
        now: () => clock,
      );
      seen = [];
      controller.status.addListener(() {
        final value = controller.status.value;
        if (value != null) seen.add(value);
      });
    });
    tearDown(() async {
      controller.dispose();
      await ledger.close();
      dir.deleteSync(recursive: true);
    });

    testWidgets('progress_with_a_known_total_then_the_ledger_at_the_end', (
      tester,
    ) async {
      library.assetList = [photo(3), photo(2), photo(1)];
      // Made where the run lives: a future of the test's own zone wakes its waiters there.
      await tester.runAsync(() async {
        linker.holdFor = {'IMG_1.jpg': Completer<void>()};
      });
      await tester.runAsync(controller.refresh);
      await show(tester);
      expect(
        find.text('Still looking through the photos on this phone'),
        findsOneWidget,
      );

      late Future<ForegroundRunResult> running;
      await tester.runAsync(() async {
        running = start();
      });
      await until(tester, (s) => s.progress?.doneItems == 2);
      expect(find.text('1 to go'), findsOneWidget);
      expect(find.text('20 B of 30 B'), findsOneWidget);
      await tester.runAsync(() async {
        linker.holdFor['IMG_1.jpg']!.complete();
        await running;
      });
      await until(tester, (s) => s.progress == null);

      final end = controller.status.value!;
      expect(end.phase, PhotosBackupPhase.idle);
      expect(end.isClean, isTrue);
      expect(end.lastRun, isNotNull);
      expect(find.text('All photos and videos backed up'), findsOneWidget);
      final first = seen.firstWhere((s) => s.progress != null).progress!;
      expect(
        (first.doneItems, first.totalItems),
        (0, null),
        reason: 'the run started with nothing known',
      );
      for (final s in seen) {
        final total = s.progress?.totalItems;
        expect(total == null || total == 3, isTrue, reason: '$total of 3');
      }
    });

    for (final reason in ['error', 'cancelled']) {
      testWidgets('a_${reason}_end_after_a_clean_scan_is_not_up_to_date', (
        tester,
      ) async {
        const key = AssetKey(
          deviceId: 'dev-1',
          localId: 'A',
          resource: 'photo',
        );
        await tester.runAsync(() async {
          await ledger.recordScan('dev-1', [
            ScannedResource(
              localId: 'A',
              resource: 'photo',
              modifiedAt: _t0,
              takenAt: _t0,
            ),
          ]);
          await ledger.markHashing(key);
          await ledger.recordHash(key, blake3: 'a' * 64, size: 10);
          await ledger.markUploading(key);
          await ledger.markLinking(key);
          await ledger.markDone(
            key,
            fileId: 'stube:files:file:1',
            fileName: 'A',
          );
          final run = await ledger.startRun(trigger: 'user', at: _t0);
          await ledger.endRun(
            run,
            at: _t0,
            uploaded: 1,
            skipped: 0,
            failed: 0,
            bytes: 10,
            stopReason: null,
          );
          await controller.refresh();
        });
        await show(tester);
        expect(find.text('All photos and videos backed up'), findsOneWidget);
        final read = reads.holdRead(reads.reads);

        controller.runObserver(_p(found: 1, total: 1, active: 1));
        controller.runObserver(_end(1, stop: reason, total: 1));
        await tester.runAsync(pumpEventQueue);
        await tester.pump();

        expect(find.textContaining('up to date'), findsNothing);
        expect(find.textContaining('0 items'), findsNothing);
        expect(
          find.text('Still looking through the photos on this phone'),
          findsOneWidget,
        );
        expect(
          find.text('The last backup stopped because of a problem.'),
          reason == 'error' ? findsOneWidget : findsNothing,
        );
        await tester.runAsync(() async => read.complete());
      });
    }

    testWidgets('a_library_still_being_read_has_no_total_in_its_words', (
      tester,
    ) async {
      await tester.runAsync(controller.refresh);
      await show(tester);

      controller.runObserver(_p(phase: RunPhase.discovering, found: 2));
      await tester.pump();
      expect(find.text('Looking through your photos'), findsOneWidget);
      expect(find.textContaining(' of '), findsNothing);

      controller.runObserver(
        _p(phase: RunPhase.discovering, found: 3, done: 1, bytes: 10),
      );
      await tester.pump();
      expect(find.text('Backing up, 1 done so far'), findsOneWidget);
      expect(find.text('10 B so far'), findsOneWidget);

      controller.runObserver(
        _p(found: 3, total: 3, done: 1, bytes: 10, bytesTotal: 30),
      );
      await tester.pump();
      expect(find.text('2 to go'), findsOneWidget);
      expect(find.text('10 B of 30 B'), findsOneWidget);
      await leave(tester);
    });

    testWidgets(
      'a_wait_that_outlasts_the_run_is_shown_then_left_to_the_ledger',
      (tester) async {
        library.assetList = [photo(2), photo(1)];
        linker.answers.add(const LinkLater(wait: Duration(hours: 1)));
        await tester.runAsync(controller.refresh);
        await show(tester);

        final ended = await tester.runAsync(start);
        await until(tester, (s) => s.progress == null && s.waitingCount == 1);

        expect((ended! as RunEnded).stopReason, 'server-busy');
        expect(
          seen.any(
            (s) =>
                s.phase == PhotosBackupPhase.waiting &&
                s.hold == PhotosBackupHold.serverBusy,
          ),
          isTrue,
          reason: 'it was a wait while nothing else was left',
        );
        final end = controller.status.value!;
        expect(end.waitingCount, 1);
        expect(end.waiting.single.hold, PhotosBackupHold.serverStillBusy);
        expect(end.waiting.single.retryAt, isNull, reason: 'nothing retries');
        expect(find.textContaining('next try'), findsNothing);
        expect(end.isClean, isFalse);
        expect(
          find.text(PhotosBackupHold.serverStillBusy.message),
          findsWidgets,
        );
      },
    );

    testWidgets('a_stop_by_the_network_reads_waiting_for_wifi', (tester) async {
      library.assetList = [photo(2), photo(1)];
      conditions = const DeviceConditions(
        network: NetworkState(link: NetworkLink.cellular),
      );
      await tester.runAsync(controller.refresh);
      await show(tester);

      final ended = await tester.runAsync(start);
      await until(tester, (s) => s.hold == PhotosBackupHold.waitingForWifi);

      expect((ended! as RunEnded).stopReason, 'waiting-for-wifi');
      expect(find.text('Waiting for Wi-\u2060Fi'), findsOneWidget);
      expect(find.text('Press “Back up now” to carry on'), findsWidgets);
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('a_run_sitting_out_a_lost_network_says_what_it_waits_for', (
      tester,
    ) async {
      await tester.runAsync(controller.refresh);
      await show(tester);

      controller.runObserver(_p(found: 2, total: 2, holding: 'offline'));
      await until(tester, (s) => s.hold == PhotosBackupHold.offline);
      // The run goes on by itself, so nobody is asked to press anything.
      expect(find.text('Waiting for a connection'), findsOneWidget);

      controller.runObserver(_p(found: 2, total: 2, done: 1, active: 1));
      await until(tester, (s) => s.phase == PhotosBackupPhase.backingUp);
      expect(find.text('1 to go'), findsOneWidget);
      await leave(tester);
    });

    testWidgets('a_run_that_fails_ends_as_an_error_and_not_up_to_date', (
      tester,
    ) async {
      library.assetList = [photo(1)];
      verify = () async => throw StateError('boom');
      await tester.runAsync(controller.refresh);
      await show(tester);

      await tester.runAsync(() async {
        await expectLater(start(), throwsStateError);
      });
      await until(tester, (s) => s.lastRunError);

      expect(
        find.text('The last backup stopped because of a problem.'),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
      expect(controller.status.value!.progress, isNull);
    });

    testWidgets('a_refresh_at_every_step_never_goes_back_in_the_run', (
      tester,
    ) async {
      library.assetList = [photo(3), photo(2), photo(1)];
      linker.onLink = () => unawaited(controller.refresh());
      await tester.runAsync(controller.refresh);
      await show(tester);

      await tester.runAsync(start);
      await until(tester, (s) => s.progress == null);

      var done = 0;
      for (final s in seen) {
        final d = s.progress?.doneItems;
        if (d == null) continue;
        expect(d >= done, isTrue, reason: 'went from $done to $d');
        done = d;
      }
      expect(controller.status.value!.isClean, isTrue);
    });

    testWidgets('switching_accounts_mid_run_leaves_the_new_session_alone', (
      tester,
    ) async {
      library.assetList = [photo(2), photo(1)];
      // Made where the run lives: a future of the test's own zone wakes its waiters there.
      await tester.runAsync(() async {
        linker.holdFor = {'IMG_1.jpg': Completer<void>()};
      });
      await tester.runAsync(controller.refresh);
      late Future<ForegroundRunResult> running;
      await tester.runAsync(() async {
        running = start();
      });
      await until(tester, (s) => (s.progress?.doneItems ?? 0) >= 1);

      final other = await tester.runAsync(
        () async => BackupLedger.open(NativeDatabase.memory(), _otherScope),
      );
      await tester.runAsync(
        () => other!.registerDevice(
          id: 'dev-1',
          owner: _otherScope,
          household: 'h2',
          name: 'iPad',
          createdAt: _t0,
        ),
      );
      final next = PhotosBackupStatusController(
        ledger: other!,
        deviceId: 'dev-1',
      );
      controller.dispose();
      await tester.runAsync(next.refresh);
      final fresh = next.status.value;
      await show(tester, next);

      linker.holdFor['IMG_1.jpg']!.complete();
      await tester.runAsync(() => running);
      await tester.runAsync(pumpEventQueue);
      await tester.pump();

      expect(next.status.value, same(fresh));
      expect(find.textContaining('Backing up'), findsNothing);
      expect(
        controller.status.value?.progress?.doneItems,
        lessThanOrEqualTo(1),
        reason: 'the old controller shows nothing after it was disposed',
      );
      next.dispose();
      await tester.runAsync(other.close);
    });

    testWidgets('disposing_the_screen_session_mid_run_is_safe', (tester) async {
      library.assetList = [photo(2), photo(1)];
      // Made where the run lives: a future of the test's own zone wakes its waiters there.
      await tester.runAsync(() async {
        linker.holdFor = {'IMG_1.jpg': Completer<void>()};
      });
      await tester.runAsync(controller.refresh);
      late Future<ForegroundRunResult> running;
      await tester.runAsync(() async {
        running = start();
      });
      await until(tester, (s) => (s.progress?.doneItems ?? 0) >= 1);
      final readsBefore = reads.reads;

      controller.dispose();
      linker.holdFor['IMG_1.jpg']!.complete();
      final ended = await tester.runAsync(() => running);

      expect((ended! as RunEnded).uploaded, 2);
      expect(reads.reads, readsBefore, reason: 'no read for a gone session');
    });
  });
}

Uint8List _content(int n) => Uint8List.fromList([
  n >> 8 & 255,
  n & 255,
  for (var i = 2; i < 10; i++) (n * 7 + i) % 251,
]);

final class _Library implements LibrarySource {
  var assetList = <LibraryAsset>[];

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable(assetList);

  @override
  Stream<List<int>> open(String localId, String resource) =>
      Stream.value(_content(int.parse(localId.substring(1))));
}

final class _Linker implements BackupLinker {
  final answers = <LinkResult>[];
  var holdFor = <String, Completer<void>>{};
  void Function()? onLink;
  var _count = 0;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    onLink?.call();
    for (var i = 0; i < 5; i++) {
      await Future<void>.delayed(Duration.zero);
    }
    await holdFor[request.name]?.future;
    if (answers.isNotEmpty) return answers.removeAt(0);
    return Linked(
      fileId: 'stube:files:file:${++_count}',
      fileName: request.name,
    );
  }
}

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:stube_core/upload.dart';

import 'cancel_support.dart';
import 'link_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';
import 'upload_support.dart';

void main() {
  late Rig r;

  setUp(() async {
    r = await Rig.open();
    r.files.claims.add(Rig.hashOf(1));
  });
  tearDown(() async {
    await r.dispose();
    r.stagingWorld.dispose();
  });

  group('cancelling a batch', () {
    test('cancel_aborts_the_upload_and_deletes_staging', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      final inFlight = Completer<void>();
      final reached = Completer<void>();
      r.uploads.during = () async {
        reached.complete();
        await inFlight.future;
      };
      final pending = r.uploader.upload(
        'i1',
        cancel: r.cancellation.signal('b1'),
      );
      await reached.future;
      final path = (await r.row('i1')).uploadPath;
      expect(path, isNotNull);

      final report = await r.cancellation.cancelBatch('b1');
      inFlight.complete();
      final outcome = await pending;

      expect(r.aborts.paths, [path]);
      expect(report.items, 1);
      expect(report.uploadsAborted, 1);
      expect(report.batchesKept, 0);
      expect(await r.area.batch('b1'), isNull, reason: 'staging deleted');
      expect(outcome.step, UploadStep.cancelled, reason: 'late reply dropped');
      final item = await r.row('i1');
      expect(
        (item.state, item.uploadKey, item.uploadPath),
        ('cancelled', null, null),
      );
      expect(r.files.sent, isEmpty);
    });

    test('a_late_reply_to_a_call_nobody_cancelled_is_discarded_too', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      final inFlight = Completer<void>();
      final reached = Completer<void>();
      r.uploads.during = () async {
        reached.complete();
        await inFlight.future;
      };
      final pending = r.uploader.upload('i1');
      await reached.future;

      await r.cancellation.cancelBatch('b1');
      inFlight.complete();
      final outcome = await pending;

      expect(outcome.step, UploadStep.stale, reason: 'nothing revived');
      expect((await r.row('i1')).state, 'cancelled');
      expect((await r.linker.link('i1')).result, LinkResult.notDue);
      expect(r.files.sent, isEmpty);
    });

    test('cancel_keeps_files_already_linked', () async {
      await r.shareBatch('b1', album: 'album-1');
      await r.addItem('i1', 'b1', 'linked');
      await r.addItem('i2', 'b1', 'linked', n: 2);
      await r.addItem('i3', 'b1', 'uploading', n: 3);
      // i1 finished before the cancel; i2 has its file and waits for the album.
      await r.queue.database.customStatement(
        "UPDATE import_item SET state = 'done' WHERE id = 'i1'",
      );
      final before = r.files.nodes.length;

      await r.cancellation.cancelBatch('b1');

      expect((await r.row('i1')).state, 'done');
      expect((await r.row('i1')).fileId, 'stube:files:file:i1');
      expect((await r.row('i2')).fileId, 'stube:files:file:i2');
      expect((await r.row('i2')).state, 'cancelled');
      expect((await r.row('i3')).state, 'cancelled');
      expect(r.files.nodes.length, before, reason: 'no file was deleted');
      expect(r.files.sent, isEmpty);
    });

    test('nothing_is_sent_for_a_cancelled_batch_by_any_step', () async {
      await r.shareBatch('b1', album: 'album-1');
      await r.addItem('i1', 'b1', 'linked');
      await r.addItem('i2', 'b1', 'uploading', n: 2);
      await r.addItem('i3', 'b1', 'linking', n: 3);
      r.albums.library[Rig.hashOf(1)] = 'stube:photos:asset:i1';
      await r.cancellation.cancelBatch('b1');

      expect((await r.uploader.upload('i2')).step, UploadStep.notDue);
      expect((await r.linker.link('i3')).result, LinkResult.notDue);
      expect((await r.adder.step('i1')).result, AlbumResult.notDue);
      expect((await r.landing.prepare('b1')).reason, 'cancelled');
      expect(r.uploads.calls, isEmpty);
      expect(r.files.sent, isEmpty);
      expect(r.albums.calls, isEmpty);
      expect(r.landingFiles.calls, 0);
      expect(await r.queue.retryPart('i2', now: t0), isFalse);
    });

    test('a_held_link_that_answers_after_the_cancel_changes_nothing', () async {
      await r.shareBatch('b1', album: 'album-1');
      await r.addItem('i1', 'b1', 'linking');
      r.albums.library[Rig.hashOf(1)] = 'stube:photos:asset:i1';
      final reached = Completer<void>();
      final release = Completer<void>();
      r.files.afterCall = (call) async {
        if (call != 'create') return;
        r.files.afterCall = null;
        reached.complete();
        await release.future;
      };
      final pending = r.linker.link('i1');
      await reached.future;

      await r.cancellation.cancelBatch('b1');
      release.complete();
      final out = await pending;

      expect(out.result, isNot(LinkResult.linked));
      final item = await r.row('i1');
      expect((item.state, item.fileId), ('cancelled', null));
      expect((await r.adder.step('i1')).result, AlbumResult.notDue);
      expect(r.albums.adds, isEmpty, reason: 'no follow-up after the cancel');
    });

    test('a_cancelled_batch_is_never_held_released_or_retried', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      await r.addItem('i2', 'b1', 'uploading', n: 2);
      await r.queue.database.customStatement(
        "UPDATE import_item SET state = 'failed' WHERE id = 'i2'",
      );
      await r.cancellation.cancelBatch('b1');

      expect(await r.queue.holdBatch('b1', reason: 'access', now: t0), isFalse);
      expect(
        await r.queue.useLandingFolder(
          'b1',
          folderId: FakeFilesLinks.landing,
          verifiedAt: t0,
        ),
        isFalse,
      );
      expect(
        await r.queue.retryPart('i2', now: t0),
        isFalse,
        reason: 'failed stays',
      );

      expect((await r.queue.batch('b1'))!.state, 'cancelled');
      expect((await r.row('i2')).state, 'failed');
    });

    test('a_batch_that_was_not_cancelled_is_never_forgotten', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');

      await r.queue.forgetBatch('b1');

      expect(await r.queue.batch('b1'), isNotNull);
      expect(await r.queue.items('b1'), hasLength(1));
    });

    test('a_cancel_forgets_the_open_upload_it_aborted', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i1');
      final open = await r.row('i1');
      expect(open.uploadKey, isNotNull);
      expect(open.uploadPath, isNotNull);

      await r.cancellation.cancelBatch('b1');

      final item = await r.row('i1');
      expect(item.uploadKey, isNull);
      expect(item.uploadPath, isNull);
      expect(r.aborts.paths, [open.uploadPath]);
    });

    for (final (name, session, household) in <(String, AccountScope?, String?)>[
      ('another_account', grace, 'h1'),
      ('another_household', ada, 'h2'),
      ('no_session', null, null),
    ]) {
      test('no_abort_is_made_under_${name}_and_the_cleanup_still_is', () async {
        await r.shareBatch('b1');
        await r.addItem('i1', 'b1', 'uploading');
        r.uploads.script.add(const Killed());
        await r.uploader.upload('i1');
        r.now = SendConditions(
          network: const NetworkState(link: NetworkLink.wifi),
          session: session,
          household: household,
        );

        final report = await r.cancellation.cancelBatch('b1');

        expect(
          r.aborts.paths,
          isEmpty,
          reason: 'the account is not the batch\'s',
        );
        expect(report.uploadsAborted, 0);
        expect(report.uploadsNotAborted, 1);
        expect((await r.row('i1')).state, 'cancelled');
        expect(await r.area.batch('b1'), isNull, reason: 'staging deleted');
      });
    }

    test('an_aborter_of_another_account_is_never_used', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i1');
      r.aborts.scope = grace;

      final report = await r.cancellation.cancelBatch('b1');

      expect(r.aborts.paths, isEmpty);
      expect(report.uploadsNotAborted, 1);
      expect(await r.area.batch('b1'), isNull);
    });

    test('the_session_is_asked_again_before_every_abort', () async {
      await r.shareBatch('b1');
      for (final (id, n) in [('i1', 1), ('i2', 2)]) {
        await r.addItem(id, 'b1', 'uploading', n: n);
        r.uploads.script.add(const Killed());
        await r.uploader.upload(id);
      }
      r.aborts.after = (path) async {
        r.now = const SendConditions(
          network: NetworkState(link: NetworkLink.wifi),
          session: grace,
          household: 'h1',
        );
      };

      final report = await r.cancellation.cancelBatch('b1');

      expect(
        r.aborts.paths,
        hasLength(1),
        reason: 'the second one was skipped',
      );
      expect((report.uploadsAborted, report.uploadsNotAborted), (1, 1));
    });

    test('an_abort_does_not_wait_for_wifi', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i1');
      r.now = const SendConditions(
        network: NetworkState(link: NetworkLink.cellular),
        session: ada,
        household: 'h1',
      );

      final report = await r.cancellation.cancelBatch('b1');

      expect(report.uploadsAborted, 1);
    });

    test('only_the_cancelled_batch_stops', () async {
      await r.shareBatch('b1');
      await r.shareBatch('b2');
      await r.addItem('i1', 'b1', 'uploading');
      await r.addItem('i2', 'b2', 'uploading', n: 2);

      await r.cancellation.cancelBatch('b1');

      expect((await r.uploader.upload('i2')).step, UploadStep.uploaded);
      expect(await r.area.batch('b2'), isNotNull);
      expect(await r.area.batch('b1'), isNull);
    });

    test('an_abort_that_fails_does_not_stop_the_cancel', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      await r.uploader.upload('i1').then((_) {}); // leaves nothing in flight
      await r.addItem('i2', 'b1', 'uploading', n: 2);
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i2'); // a failed append keeps its path
      r.aborts.fails = true;

      final report = await r.cancellation.cancelBatch('b1');

      expect(report.uploadsNotAborted, 1);
      expect((await r.row('i2')).state, 'cancelled');
      expect(await r.area.batch('b1'), isNull);
    });

    test('a_staging_that_cannot_be_deleted_still_stops_the_batch', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      r.stagingDeleteFails = true;

      final report = await r.cancellation.cancelBatch('b1');

      expect(report.batchesKept, 1);
      expect((await r.queue.batch('b1'))!.state, 'cancelled');
      expect((await r.uploader.upload('i1')).step, UploadStep.notDue);
      r.stagingDeleteFails = false;
      await r.cancellation.cancelBatch('b1');
      expect(
        await r.area.batch('b1'),
        isNull,
        reason: 'a second call finishes',
      );
    });

    test('a_cancel_is_final_across_a_restart_and_a_second_call', () async {
      final dir = Directory.systemTemp.createTempSync('stube-cancel-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      await r.dispose();
      r = await Rig.open(executor: NativeDatabase(file), restartOf: r);
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      expect((await r.cancellation.cancelBatch('b1')).items, 1);
      final old = r;
      await r.queue.close();

      r = await Rig.open(executor: NativeDatabase(file), restartOf: old);

      expect((await r.queue.batch('b1'))!.state, 'cancelled');
      expect((await r.uploader.upload('i1')).step, UploadStep.notDue);
      expect((await r.cancellation.cancelBatch('b1')).items, 0);
      expect(await r.queue.retryPart('i1', now: t0), isFalse);
      expect(r.uploads.calls, isEmpty);
    });
  });

  group('signing out', () {
    test('sign_out_deletes_batches_uploads_and_staging', () async {
      await r.shareBatch('b1');
      await r.shareBatch('b2', album: 'album-1');
      await r.addItem('i1', 'b1', 'uploading');
      r.uploads.script.add(const Killed());
      await r.uploader.upload('i1'); // an open server upload
      await r.addItem('i2', 'b2', 'linked', n: 2);
      final openPath = (await r.row('i1')).uploadPath!;
      final other = r.stagingWorld.area(grace);
      await staging.stage(other, 'g1', ['g1-file']);

      final report = await r.cancellation.signOut();

      expect(r.aborts.paths, [openPath]);
      expect(report.batchesCleared, 2);
      expect(report.batchesKept, 0);
      expect(await r.queue.batches(), isEmpty);
      expect(await r.queue.items('b1'), isEmpty);
      expect(await r.queue.landingFolder('h1'), isNull);
      expect(await r.area.batch('b1'), isNull);
      expect(await r.area.batch('b2'), isNull);
      expect(await other.batch('g1'), isNotNull, reason: 'another account');
      // The wire never got a delete of a file: Files keeps what was linked.
      expect(r.files.sent, isEmpty);
    });

    test(
      'sign_out_makes_no_abort_under_another_account_and_cleans_up',
      () async {
        await r.shareBatch('b1');
        await r.addItem('i1', 'b1', 'uploading');
        r.uploads.script.add(const Killed());
        await r.uploader.upload('i1');
        // The session is already gone when the hook runs.
        r.now = const SendConditions(
          network: NetworkState(link: NetworkLink.wifi),
          session: null,
          household: null,
        );

        final report = await r.cancellation.signOut();

        expect(r.aborts.paths, isEmpty);
        expect(report.uploadsNotAborted, 1);
        expect(report.batchesCleared, 1);
        expect(await r.queue.batches(), isEmpty);
        expect(await r.area.batch('b1'), isNull);
      },
    );

    test('a_request_answering_after_the_sign_out_writes_nothing', () async {
      await r.shareBatch('b1', album: 'album-1');
      await r.addItem('i1', 'b1', 'linking');
      r.albums.library[Rig.hashOf(1)] = 'stube:photos:asset:i1';
      final reached = Completer<void>();
      final release = Completer<void>();
      r.files.afterCall = (call) async {
        if (call != 'create') return;
        r.files.afterCall = null;
        reached.complete();
        await release.future;
      };
      final pending = r.linker.link('i1');
      await reached.future;

      await r.cancellation.signOut();
      release.complete();
      final out = await pending;

      expect(out.result, isNot(LinkResult.linked));
      expect(await r.queue.items('b1'), isEmpty, reason: 'nothing resurrected');
      expect(await r.queue.batches(), isEmpty);
      expect(r.albums.calls, isEmpty);
    });

    test('a_held_upload_is_stopped_by_the_sign_out', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      final reached = Completer<void>();
      final release = Completer<void>();
      r.uploads.during = () async {
        reached.complete();
        await release.future;
      };
      final pending = r.uploader.upload(
        'i1',
        cancel: r.cancellation.signal('b1'),
      );
      await reached.future;

      await r.cancellation.signOut();
      release.complete();

      expect((await pending).step, UploadStep.cancelled);
      expect(await r.queue.items('b1'), isEmpty);
    });

    test('a_staging_that_cannot_be_deleted_keeps_its_stopped_rows', () async {
      await r.shareBatch('b1');
      await r.shareBatch('b2');
      await r.addItem('i1', 'b1', 'uploading');
      r.stagingDeleteFails = true;

      final first = await r.cancellation.signOut();

      expect(first.batchesKept, 2);
      expect((await r.queue.batches()).map((b) => b.state), [
        'cancelled',
        'cancelled',
      ]);
      // The landing records do not wait for the staging.
      expect(first.landingCleared, isTrue);
      expect(await r.queue.landingFolder('h1'), isNull);
      expect((await r.uploader.upload('i1')).step, UploadStep.notDue);

      r.stagingDeleteFails = false;
      final second = await r.cancellation.signOut();

      expect(second.batchesCleared, 2);
      expect(await r.queue.batches(), isEmpty);
      expect(await r.queue.landingFolder('h1'), isNull);
      expect(await r.area.batch('b1'), isNull);
    });

    test('a_signed_out_account_can_start_again_clean', () async {
      final dir = Directory.systemTemp.createTempSync('stube-cancel-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      await r.dispose();
      r = await Rig.open(executor: NativeDatabase(file), restartOf: r);
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      await r.cancellation.signOut();
      final old = r;
      await old.queue.close();

      // The account signs in again: a new handle on the same file.
      r = await Rig.open(executor: NativeDatabase(file), restartOf: old);
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');

      expect((await r.uploader.upload('i1')).step, UploadStep.uploaded);
    });
  });

  group('the wait for a sign-in', () {
    test('sign_in_wait_lasts_until_resumeAfterSignIn_for_every_step', () async {
      await r.shareBatch('b1', album: 'album-1');
      await r.addItem('i1', 'b1', 'uploading');
      await r.addItem('i2', 'b1', 'linking', n: 2);
      await r.addItem('i3', 'b1', 'linked', n: 3);
      r.files.claims.add(Rig.hashOf(2));
      r.albums.library[Rig.hashOf(3)] = 'stube:photos:asset:i3';
      r.uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.signInRequired)),
      );
      r.files.script.add(
        const LinkRejected(UploadFailed(UploadFailureKind.signInRequired)),
      );
      r.albums.script.add(
        const AlbumAddRejected(UploadFailed(UploadFailureKind.signInRequired)),
      );
      expect((await r.uploader.upload('i1')).reason, 'sign_in_required');
      expect((await r.linker.link('i2')).reason, 'sign_in_required');
      expect((await r.adder.step('i3')).reason, 'sign_in_required');

      // Days later, and after a restart's worth of fresh handles: still waiting.
      r.clock = r.clock.add(const Duration(hours: 5));
      final sent = (
        r.uploads.calls.length,
        r.files.sent.length,
        r.albums.adds.length,
      );
      expect((await r.uploader.upload('i1')).step, UploadStep.waiting);
      expect((await r.linker.link('i2')).result, LinkResult.waiting);
      expect((await r.adder.step('i3')).result, AlbumResult.retryLater);
      expect((
        r.uploads.calls.length,
        r.files.sent.length,
        r.albums.adds.length,
      ), sent);

      expect(await r.queue.resumeAfterSignIn(), 3, reason: 'album step too');

      expect((await r.uploader.upload('i1')).step, UploadStep.uploaded);
      expect((await r.linker.link('i2')).result, LinkResult.linked);
      expect((await r.adder.step('i3')).result, AlbumResult.added);
    });

    test('another_accounts_sign_in_wakes_nothing', () async {
      final graceRig = await Rig.open(scope: grace, restartOf: r);
      addTearDown(graceRig.dispose);
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      r.uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.signInRequired)),
      );
      await r.uploader.upload('i1');

      expect(await graceRig.queue.resumeAfterSignIn(), 0);

      expect((await r.row('i1')).reason, 'sign_in_required');
    });
  });
}

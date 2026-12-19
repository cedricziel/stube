import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/upload.dart';

import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';
import 'upload_support.dart';

void main() {
  late ImportQueue queue;
  late FakeFilesLinks files;
  late FakeUploads uploads;
  late ImportUploader uploader;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final bytes = bytesOf(80);
  final hash = blake3Of(bytes);

  ImportUploader uploaderOn(ImportQueue q, FakeUploads u) => ImportUploader(
    queue: q,
    uploads: u,
    sources: const NoSources(),
    now: () => clock,
    jitter: () => 1,
  );

  Future<void> itemInUploading(ImportQueue q, {String id = 'i1'}) async {
    await q.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
    await q.recordHash(id, blake3: hash, size: bytes.length);
    await q.decide(
      id,
      ifCreateKey: (await q.item(id))!.createKey,
      state: 'uploading',
    );
  }

  Future<void> useLanding(ImportQueue q) async {
    await q.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: FakeFilesLinks.landing,
      name: 'Shared to Stube',
      now: t0,
    );
    await q.useLandingFolder(
      'b1',
      folderId: FakeFilesLinks.landing,
      verifiedAt: t0,
    );
  }

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    files = FakeFilesLinks();
    uploads = FakeUploads(queue, onStored: files.claims.add);
    uploader = uploaderOn(queue, uploads);
    await batch(queue);
    await useLanding(queue);
    await itemInUploading(queue);
  });
  tearDown(() => queue.close());

  Future<ImportItemRow> row() async => (await queue.item('i1'))!;

  group('a finished upload', () {
    test('the_item_goes_on_to_linking_and_forgets_the_upload', () async {
      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.uploaded);
      final r = await row();
      expect(r.state, 'linking');
      expect(r.uploadKey, isNull);
      expect(r.uploadPath, isNull);
      expect(r.attempts, 0);
      expect(files.claims, contains(hash));
    });

    test('content_the_server_already_holds_goes_on_without_bytes', () async {
      uploads.script.add(const AlreadyThere());

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.alreadyPresent);
      expect((await row()).state, 'linking');
    });

    test('a_state_that_could_not_be_cleared_is_forgotten_anyway', () async {
      uploads.script.add(const Complete(cleanupFails: true));

      await uploader.upload('i1');

      final r = await row();
      expect(r.state, 'linking');
      expect(r.uploadKey, isNull);
    });

    test('an_item_that_is_not_uploading_is_not_due', () async {
      await uploader.upload('i1');
      final calls = uploads.calls.length;

      final again = await uploader.upload('i1');

      expect(again.step, UploadStep.notDue);
      expect(uploads.calls, hasLength(calls));
    });

    test('missing_blob_404_uploads_then_links', () async {
      // The item reaches the link step from the planner; here it is put there.
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'linking' WHERE id = 'i1'",
      );
      final landingFiles = FakeFiles()
        ..adopt(FakeFilesLinks.landing, 'Shared to Stube');
      final linker = ImportLinker(
        queue: queue,
        files: files,
        landing: LandingFolders(
          queue: queue,
          files: landingFiles,
          now: () => clock,
        ),
        now: () => clock,
        jitter: () => 1,
      );

      final first = await linker.link('i1');
      expect(first.result, LinkResult.needsUpload);
      expect((await row()).state, 'uploading');

      await uploader.upload('i1');
      expect((await row()).state, 'linking');

      final second = await linker.link('i1');
      expect(second.result, LinkResult.linked);
      expect((await row()).state, 'done');
      expect(files.holding(hash), hasLength(1));
    });
  });

  group('a killed upload', () {
    test('killed_mid_append_resumes_the_same_upload', () async {
      final dir = Directory.systemTemp.createTempSync('upload-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await openQueue(
        executor: NativeDatabase(file),
        newKey: countingKeys(),
      );
      await batch(first);
      await useLanding(first);
      await itemInUploading(first);
      final up1 = FakeUploads(first, onStored: files.claims.add)
        ..script.add(const Killed());

      final killed = await uploaderOn(first, up1).upload('i1');

      expect(killed.step, UploadStep.waiting);
      expect(killed.reason, 'network');
      final saved = (await first.item('i1'))!;
      expect(saved.state, 'uploading');
      expect(saved.uploadKey, isNotNull);
      expect(saved.uploadPath, isNotNull);
      await first.close();

      // A new process: a new queue handle on the same file, a new uploader.
      final second = await openQueue(
        executor: NativeDatabase(file),
        newKey: countingKeys(),
      );
      addTearDown(second.close);
      final up2 = FakeUploads(second, onStored: files.claims.add)
        ..byKey.addAll(up1.byKey);
      clock = clock.add(const Duration(minutes: 1));
      final resumed = await uploaderOn(second, up2).upload('i1');

      expect(resumed.step, UploadStep.uploaded);
      expect(up2.calls.single.key, saved.uploadKey);
      expect(up2.calls.single.path, saved.uploadPath);
      expect(up2.calls.single.offset, 4, reason: 'continued, not restarted');
      expect(up2.byKey, hasLength(1), reason: 'one upload on the server');
      expect((await second.item('i1'))!.state, 'linking');
    });

    test('a_retryable_failure_keeps_the_saved_upload', () async {
      uploads.script.add(const Killed());
      await uploader.upload('i1');
      final saved = await row();
      expect(saved.attempts, 1);

      clock = clock.add(const Duration(minutes: 1));
      await uploader.upload('i1');

      expect(uploads.calls.last.key, saved.uploadKey);
      expect(uploads.byKey, hasLength(1));
      final done = await row();
      expect(done.state, 'linking');
      expect(done.attempts, 0, reason: 'the retry that worked is forgotten');
    });
  });

  group('the server says wait or stop', () {
    test('payload_too_large_skips_the_item', () async {
      uploads.script.add(
        const Fails(
          UploadFailed(UploadFailureKind.payloadTooLarge, maxSize: 1000),
          clears: true,
        ),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.skipped);
      expect(outcome.reason, 'too_large');
      expect(outcome.maxSize, 1000);
      final r = await row();
      expect(r.state, 'skipped');
      expect(r.reason, 'too_large');
    });

    test('insufficient_storage_pauses_naming_the_scope', () async {
      uploads.script.add(
        Fails(
          UploadServerFailure(
            status: 507,
            problemType: 'urn:stube:problem:insufficient-storage',
            scope: 'account',
          ),
        ),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.waiting);
      expect(outcome.reason, 'insufficient_storage:account');
      expect(
        outcome.retryAt,
        clock.add(const Duration(hours: 6)),
        reason: 'D17',
      );
      final r = await row();
      expect(r.state, 'uploading');
      expect(r.uploadKey, isNotNull, reason: 'the upload is kept');
    });

    test('rate_limited_waits_for_retry_after', () async {
      uploads.script.add(
        Fails(
          UploadServerFailure(
            status: 429,
            problemType: 'urn:stube:problem:rate-limited',
            retryAfter: const Duration(seconds: 120),
          ),
        ),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.reason, 'rate_limited');
      expect(outcome.retryAt, clock.add(const Duration(seconds: 120)));
      expect(
        (await row()).nextAttemptAt,
        outcome.retryAt!.millisecondsSinceEpoch,
      );
    });

    test('unauthenticated_after_refresh_waits_for_sign_in', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.signInRequired)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.waiting);
      expect(outcome.reason, 'sign_in_required');
      expect(outcome.retryAt, isNull);
      expect((await row()).nextAttemptAt, isNull);
    });

    test('a_refused_token_with_a_live_session_retries_soon', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.authRetry)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.reason, 'auth_retry');
      expect(outcome.retryAt, clock.add(const Duration(seconds: 5)));
    });

    test('a_forbidden_upload_holds_for_access', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.forbidden)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.held);
      expect(outcome.reason, 'access');
      expect((await row()).state, 'held');
    });

    test('a_staged_file_that_changed_holds_the_item', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.sourceChanged)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.reason, 'content_changed');
      expect((await row()).state, 'held');
    });

    test('an_unreadable_staged_file_holds_the_item', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.sourceUnreadable)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.reason, 'unreadable');
      expect((await row()).state, 'held');
    });
  });

  group('the item changes under the upload', () {
    test('a_cancelled_upload_writes_nothing', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.cancelled)),
      );
      final before = await row();

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.cancelled);
      final after = await row();
      expect(after.state, 'uploading');
      expect(after.attempts, before.attempts);
      expect(after.reason, before.reason);
    });

    test('a_restage_during_the_upload_discards_its_result', () async {
      uploads.during = () => queue.restage('i1', size: 64);

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.stale);
      final r = await row();
      expect(r.state, 'staged');
      expect(r.uploadKey, isNull, reason: 'the old bytes left no key behind');
    });

    test('a_hold_that_arrives_during_the_upload_is_not_overwritten', () async {
      final id = await queue.identity('i1');
      uploads.during = () => queue.holdStep(
        'i1',
        identity: id,
        step: 'uploading',
        reason: 'household_changed',
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.notDue, reason: 'not applied');
      final r = await row();
      expect(r.state, 'held');
      expect(r.reason, 'household_changed');
    });

    test('a_late_upload_error_never_regresses_an_advanced_item', () async {
      final id = await queue.identity('i1');
      uploads.during = () => queue.recordUploaded('i1', identity: id);
      uploads.script.add(const Fails(UploadFailed(UploadFailureKind.network)));

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.notDue, reason: 'not applied');
      final r = await row();
      expect(r.state, 'linking');
      expect(r.reason, isNull);
      expect(r.attempts, 0);
    });

    test('a_late_forbidden_never_holds_a_linked_item', () async {
      final id = await queue.identity('i1');
      uploads.during = () => queue.recordUploaded('i1', identity: id);
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.forbidden)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.notDue);
      expect((await row()).state, 'linking');
    });

    test('a_late_too_large_never_skips_an_advanced_item', () async {
      final id = await queue.identity('i1');
      uploads.during = () => queue.recordUploaded('i1', identity: id);
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.payloadTooLarge)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.notDue);
      expect((await row()).state, 'linking');
    });

    test('a_late_too_large_never_skips_a_held_item', () async {
      final id = await queue.identity('i1');
      uploads.during = () =>
          queue.holdStep('i1', identity: id, step: 'uploading', reason: 'x');
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.payloadTooLarge)),
      );

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.notDue);
      final r = await row();
      expect(r.state, 'held');
      expect(r.reason, 'x');
    });

    test('a_failure_after_a_cancel_is_discarded', () async {
      final cancel = Completer<void>();
      uploads.during = () async => cancel.complete();
      uploads.script.add(const Fails(UploadFailed(UploadFailureKind.network)));

      final outcome = await uploader.upload('i1', cancel: cancel.future);

      expect(outcome.step, UploadStep.cancelled);
      final r = await row();
      expect(r.attempts, 0, reason: 'nothing written for a late reply');
      expect(r.reason, isNull);
      expect(r.nextAttemptAt, isNull);
    });

    test('a_success_after_a_cancel_is_discarded', () async {
      final cancel = Completer<void>();
      uploads.during = () async => cancel.complete();

      final outcome = await uploader.upload('i1', cancel: cancel.future);

      expect(outcome.step, UploadStep.cancelled);
      expect((await row()).state, 'uploading');
    });

    test('a_failure_after_a_restage_is_discarded_too', () async {
      uploads.during = () => queue.restage('i1', size: 64);
      uploads.script.add(const Fails(UploadFailed(UploadFailureKind.network)));

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.stale);
      expect((await row()).state, 'staged');
    });
  });
  group('an upload is claimed like a send', () {
    test('a_held_batch_uploads_nothing', () async {
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.blocked);
      expect(outcome.reason, 'household_changed');
      expect(uploads.calls, isEmpty);
      expect((await row()).state, 'uploading');
    });

    test('a_wait_is_respected_until_its_deadline', () async {
      uploads.script.add(
        Fails(
          UploadServerFailure(
            status: 429,
            problemType: 'urn:stube:problem:rate-limited',
            retryAfter: const Duration(seconds: 90),
          ),
        ),
      );
      final first = await uploader.upload('i1');
      expect(first.step, UploadStep.waiting);
      final calls = uploads.calls.length;

      final again = await uploader.upload('i1');
      expect(again.step, UploadStep.waiting);
      expect(again.retryAt, first.retryAt);
      expect(uploads.calls, hasLength(calls), reason: 'no call before due');

      clock = first.retryAt!;
      expect((await uploader.upload('i1')).step, UploadStep.uploaded);
    });

    test('a_wait_survives_a_restart', () async {
      final dir = Directory.systemTemp.createTempSync('uploader_wait');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await openQueue(
        executor: NativeDatabase(file),
        newKey: countingKeys(),
      );
      await batch(first);
      await useLanding(first);
      await itemInUploading(first);
      final up1 = FakeUploads(first, onStored: files.claims.add)
        ..script.add(
          Fails(
            UploadServerFailure(
              status: 429,
              problemType: 'urn:stube:problem:rate-limited',
              retryAfter: const Duration(minutes: 5),
            ),
          ),
        );
      final waiting = await uploaderOn(first, up1).upload('i1');
      await first.close();

      final second = await openQueue(executor: NativeDatabase(file));
      addTearDown(second.close);
      final up2 = FakeUploads(second, onStored: files.claims.add);
      final again = await uploaderOn(second, up2).upload('i1');

      expect(again.step, UploadStep.waiting);
      expect(again.retryAt, waiting.retryAt);
      expect(up2.calls, isEmpty, reason: 'no call before the deadline');

      clock = waiting.retryAt!;
      expect(
        (await uploaderOn(second, up2).upload('i1')).step,
        UploadStep.uploaded,
      );
    });

    test('a_sign_in_wait_lasts_until_the_account_signs_in', () async {
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.signInRequired)),
      );
      await uploader.upload('i1');
      final calls = uploads.calls.length;

      clock = clock.add(const Duration(days: 30));
      final still = await uploader.upload('i1');
      expect(still.step, UploadStep.waiting);
      expect(still.reason, ImportQueue.signInWait);
      expect(uploads.calls, hasLength(calls));

      expect(await queue.resumeAfterSignIn(), 1);
      expect((await uploader.upload('i1')).step, UploadStep.uploaded);
    });

    test(
      'a_folder_replaced_during_the_upload_records_nothing_then_resumes',
      () async {
        uploads.during = () async {
          await queue.recordLandingFolder(
            owner: ada,
            householdId: 'h1',
            folderId: 'stube:files:folder:second',
            name: 'Shared to Stube (2)',
            now: t0,
          );
          await queue.useLandingFolder(
            'b1',
            folderId: 'stube:files:folder:second',
            verifiedAt: t0,
          );
        };

        final first = await uploader.upload('i1');

        expect(first.step, UploadStep.stale);
        expect((await row()).state, 'uploading');

        uploads.during = null;
        final next = await uploader.upload('i1');
        expect(
          next.step,
          anyOf(UploadStep.uploaded, UploadStep.alreadyPresent),
        );
        expect((await row()).state, 'linking');
      },
    );
  });
}

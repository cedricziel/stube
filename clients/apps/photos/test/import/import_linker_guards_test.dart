import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/upload.dart';

import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';

const _second = 'stube:files:folder:second';

void main() {
  late ImportQueue queue;
  late FakeFilesLinks server;
  late FakeFiles landingFiles;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final bytes = bytesOf(70);
  final hash = blake3Of(bytes);
  final other = bytesOf(71);

  ImportLinker linkerOn(ImportQueue q) => ImportLinker(
    queue: q,
    files: server,
    landing: LandingFolders(queue: q, files: landingFiles, now: () => clock),
    now: () => clock,
    jitter: () => 1,
  );

  Future<void> seed(ImportQueue q) async {
    await batch(q);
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
    await q.addItem(
      id: 'i1',
      batchId: 'b1',
      part: 'single',
      stagedName: 'i1.bin',
      displayName: 'IMG_i1.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
    await q.recordHash('i1', blake3: hash, size: bytes.length);
    await q.decide(
      'i1',
      ifCreateKey: (await q.item('i1'))!.createKey,
      state: 'linking',
      reason: 'blob_present',
    );
  }

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeFilesLinks()..claims.add(hash);
    landingFiles = FakeFiles()..adopt(FakeFilesLinks.landing, 'Shared');
    await seed(queue);
  });
  tearDown(() => queue.close());

  Future<ImportItemRow> row() async => (await queue.item('i1'))!;

  // Holds the answer of the next [call] until the returned function is called;
  // the future completes once the request was answered by the server.
  ({Future<void> entered, void Function() release}) holdNext(String call) {
    final entered = Completer<void>();
    final release = Completer<void>();
    server.afterCall = (c) async {
      if (c != call) return;
      server.afterCall = null;
      entered.complete();
      await release.future;
    };
    return (entered: entered.future, release: release.complete);
  }

  // The item as the replacement of a restage: other bytes, back in `linking`.
  Future<void> replaceBytes({bool same = false}) async {
    final to = same ? bytes : other;
    await queue.restage('i1', size: to.length);
    await queue.recordHash('i1', blake3: blake3Of(to), size: to.length);
    await queue.decide(
      'i1',
      ifCreateKey: (await row()).createKey,
      state: 'linking',
    );
  }

  group('a send needs the batch and the item as they are now', () {
    for (final reason in [
      'folder_shared',
      'folder_unknown',
      'access',
      'household_changed',
    ]) {
      test('a_batch_held_for_${reason}_sends_nothing', () async {
        await queue.holdBatch('b1', reason: reason, now: t0);

        final outcome = await linkerOn(queue).link('i1');

        expect(outcome.result, LinkResult.blocked);
        expect(outcome.reason, reason);
        expect(server.sent, isEmpty);
        expect(server.reads, isEmpty);
        expect((await row()).state, 'linking');
      });
    }

    test('a_failed_recheck_clears_the_eligibility_of_the_old_folder', () async {
      landingFiles.folderFails.add(FakeFilesLinks.landing);
      final checked = await LandingFolders(
        queue: queue,
        files: landingFiles,
        now: () => clock,
      ).prepare('b1');
      expect(checked.reason, 'folder_unknown');
      // The batch still points at the old folder id.
      expect((await queue.batch('b1'))!.landingFolder, FakeFilesLinks.landing);

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_unknown');
      expect(server.sent, isEmpty);
    });

    test('a_folder_recorded_but_not_verified_sends_nothing', () async {
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_unverified');
      expect(server.sent, isEmpty);

      await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      final next = await linkerOn(queue).link('i1');

      expect(next.result, LinkResult.linked);
      expect(server.sent.single.body['parent'], _second);
    });

    test('a_lifted_hold_sends_exactly_once', () async {
      await queue.holdBatch('b1', reason: 'folder_shared', now: t0);
      for (var i = 0; i < 3; i++) {
        expect((await linkerOn(queue).link('i1')).result, LinkResult.blocked);
      }
      expect(server.sent, isEmpty);

      await queue.useLandingFolder(
        'b1',
        folderId: FakeFilesLinks.landing,
        verifiedAt: clock,
      );
      expect((await linkerOn(queue).link('i1')).result, LinkResult.linked);
      expect((await linkerOn(queue).link('i1')).result, LinkResult.notDue);

      expect(server.sent, hasLength(1));
    });

    test('re_recording_the_same_folder_needs_a_new_verification', () async {
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: FakeFilesLinks.landing,
        name: 'Shared to Stube',
        now: t0,
      );

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_unverified');
      expect(server.sent, isEmpty);
    });

    test('a_verified_folder_the_batch_does_not_point_at_is_not_used', () async {
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );
      await queue.database.customStatement(
        'UPDATE landing_folder SET verified_at = 1',
      );

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_unverified');
      expect(server.sent, isEmpty);
    });

    test('a_retry_after_deadline_holds_an_immediate_retry', () async {
      server.script.add(
        problem(429, 'rate-limited', retryAfter: const Duration(seconds: 90)),
      );
      final linker = linkerOn(queue);
      final first = await linker.link('i1');
      expect(first.result, LinkResult.waiting);
      final due = first.retryAt!;

      final again = await linker.link('i1');
      expect(again.result, LinkResult.waiting);
      expect(again.retryAt, due);
      clock = due.subtract(const Duration(seconds: 1));
      expect((await linker.link('i1')).result, LinkResult.waiting);
      expect(server.sent, hasLength(1), reason: 'no call before the deadline');

      clock = due;
      expect((await linker.link('i1')).result, LinkResult.linked);
      expect(server.sent, hasLength(2));
    });

    test('the_deadline_survives_a_restart', () async {
      final dir = Directory.systemTemp.createTempSync('linker_guards');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await openQueue(
        executor: NativeDatabase(file),
        newKey: countingKeys(),
      );
      await seed(first);
      server.script.add(
        problem(429, 'rate-limited', retryAfter: const Duration(minutes: 5)),
      );
      final waiting = await linkerOn(first).link('i1');
      await first.close();

      final again = await openQueue(executor: NativeDatabase(file));
      addTearDown(again.close);
      final outcome = await linkerOn(again).link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.retryAt, waiting.retryAt);
      expect(server.sent, hasLength(1));

      clock = waiting.retryAt!;
      expect((await linkerOn(again).link('i1')).result, LinkResult.linked);
      expect(server.sent, hasLength(2));
    });

    test(
      'a_full_store_waits_six_hours_and_a_sign_in_wait_has_no_time',
      () async {
        server.script.add(
          problem(507, 'insufficient-storage', scope: 'account'),
        );
        final paused = await linkerOn(queue).link('i1');
        expect(paused.retryAt, clock.add(const Duration(hours: 6)));
        clock = clock.add(const Duration(hours: 5));
        expect((await linkerOn(queue).link('i1')).result, LinkResult.waiting);
        expect(server.sent, hasLength(1));

        clock = paused.retryAt!;
        server.script.add(problem(401, 'unauthorized'));
        final signIn = await linkerOn(queue).link('i1');
        expect(signIn.reason, ImportQueue.signInWait);
        expect(signIn.retryAt, isNull);

        clock = clock.add(const Duration(days: 30));
        final still = await linkerOn(queue).link('i1');
        expect(still.result, LinkResult.waiting);
        expect(still.reason, ImportQueue.signInWait);
        expect(
          server.sent,
          hasLength(2),
          reason: 'a sign-in wait has no timer',
        );

        expect(await queue.resumeAfterSignIn(), 1);
        expect((await linkerOn(queue).link('i1')).result, LinkResult.linked);
        expect(server.sent, hasLength(3));
      },
    );
  });

  group('a late answer for an item that moved on', () {
    test(
      'a_late_409_after_a_restage_posts_nothing_under_the_new_key',
      () async {
        server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));
        final held = holdNext('create');
        final pending = linkerOn(queue).link('i1');
        await held.entered;
        await replaceBytes();
        held.release();

        final outcome = await pending;

        expect(outcome.result, LinkResult.stale);
        expect(server.sent, hasLength(1), reason: 'no rename of the old bytes');
        final r = await row();
        expect(r.createKeyRename, isNull);
        expect(r.state, 'linking');
        expect(r.blake3, blake3Of(other));
      },
    );

    test(
      'a_late_409_after_a_restage_of_the_same_bytes_posts_nothing',
      () async {
        server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));
        final held = holdNext('create');
        final pending = linkerOn(queue).link('i1');
        await held.entered;
        await replaceBytes(same: true);
        held.release();

        expect((await pending).result, LinkResult.stale);
        expect(server.sent, hasLength(1));
        expect((await row()).createKeyRename, isNull);
      },
    );

    test('a_rename_key_drawn_meanwhile_is_not_used_by_the_late_run', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      final drawn = await queue.renameKeyFor('i1');
      held.release();

      expect((await pending).result, LinkResult.stale);
      expect(server.sent, hasLength(1));
      expect((await row()).createKeyRename, drawn);
    });

    test('bytes_that_changed_under_the_item_are_not_linked', () async {
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await queue.database.customStatement(
        "UPDATE import_item SET blake3 = '${blake3Of(other)}' WHERE id = 'i1'",
      );
      held.release();

      expect((await pending).result, LinkResult.stale);
      expect((await row()).state, 'linking');
    });

    test('a_follow_up_after_a_decision_sends_nothing', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await queue.holdStep(
        'i1',
        identity: await queue.identity('i1'),
        step: 'linking',
        reason: 'unfinished',
      );
      held.release();

      final outcome = await pending;

      expect(outcome.result, LinkResult.notDue);
      expect(server.sent, hasLength(1), reason: 'no rename after the hold');
      expect((await row()).state, 'held');
    });

    test(
      'a_late_422_after_a_restage_posts_nothing_under_the_new_key',
      () async {
        server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));
        server.script.add(problem(422, 'idempotency-key-reused'));
        final held = holdNext('create');
        final pending = linkerOn(queue).link('i1');
        await held.entered;
        await replaceBytes();
        held.release();

        final outcome = await pending;

        expect(outcome.result, LinkResult.stale);
        expect(server.sent, hasLength(1));
        expect((await row()).createKeyRename, isNull);
      },
    );

    test('a_late_node_read_after_a_restage_links_nothing', () async {
      final theirs = server.addFile('IMG_i1.jpg', blake3: hash);
      final held = holdNext('node');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await replaceBytes();
      held.release();

      final outcome = await pending;

      expect(outcome.result, LinkResult.stale);
      final r = await row();
      expect(r.fileId, isNull, reason: 'not $theirs');
      expect(r.state, 'linking');
    });

    test('a_late_created_after_a_restage_links_nothing', () async {
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await replaceBytes();
      held.release();

      expect((await pending).result, LinkResult.stale);
      final r = await row();
      expect(r.fileId, isNull);
      expect(r.state, 'linking');
    });

    test('a_decision_during_the_request_is_not_success', () async {
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await queue.holdStep(
        'i1',
        identity: await queue.identity('i1'),
        step: 'linking',
        reason: 'unfinished',
      );
      held.release();

      final outcome = await pending;

      expect(outcome.result, LinkResult.stale);
      expect(outcome.fileId, isNull);
      final r = await row();
      expect(r.state, 'held');
      expect(r.fileId, isNull);
    });

    test('a_folder_replaced_during_the_request_never_reuses_the_key', () async {
      server.script.add(
        const LinkRejected(UploadFailed(UploadFailureKind.network)),
      );
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );
      await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      held.release();

      final late = await pending;
      expect(late.result, LinkResult.stale, reason: 'no park for the old one');
      expect((await row()).attempts, 0);

      // Nothing of the item is in the old folder: the keys are replaced and the
      // body goes to the new folder under a key the old folder never saw.
      final next = await linkerOn(queue).link('i1');

      expect(next.result, LinkResult.linked);
      expect(server.reads, ['children:${FakeFilesLinks.landing}']);
      expect(server.sent, hasLength(2));
      expect(server.sent[1].body['parent'], _second);
      expect(server.sent[1].key, isNot(server.sent[0].key));
      final r = await row();
      expect(r.createKey, server.sent[1].key);
      expect(r.keyReplaced, 'create_key:parent_changed');
      expect(r.createKeyRename, isNull);
    });

    test(
      'a_lost_answer_is_reconciled_before_anything_goes_elsewhere',
      () async {
        server.loseNextAnswer = true;
        final held = holdNext('create');
        final pending = linkerOn(queue).link('i1');
        await held.entered;
        await queue.recordLandingFolder(
          owner: ada,
          householdId: 'h1',
          folderId: _second,
          name: 'Shared to Stube (2)',
          now: t0,
        );
        await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
        held.release();
        expect((await pending).result, LinkResult.stale);
        expect(
          server.holding(hash),
          hasLength(1),
          reason: 'the old one has it',
        );

        final next = await linkerOn(queue).link('i1');

        expect(next.result, LinkResult.held);
        expect(next.reason, 'unconfirmed');
        expect(
          server.sent,
          hasLength(1),
          reason: 'nothing sent to the new one',
        );
        expect((await row()).state, 'held');
      },
    );

    test('the_persons_retry_accepts_the_old_folder_and_goes_on', () async {
      server.loseNextAnswer = true;
      final held = holdNext('create');
      final pending = linkerOn(queue).link('i1');
      await held.entered;
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );
      await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      held.release();
      await pending;
      expect((await linkerOn(queue).link('i1')).reason, 'unconfirmed');

      await queue.retryUnconfirmed('i1');
      final next = await linkerOn(queue).link('i1');

      expect(next.result, LinkResult.linked);
      expect(server.sent, hasLength(2));
      expect(server.sent[1].body['parent'], _second);
      expect(server.sent[1].key, isNot(server.sent[0].key));
    });

    test('an_unreadable_old_folder_holds_instead_of_sending', () async {
      server.script.add(
        const LinkRejected(UploadFailed(UploadFailureKind.network)),
      );
      await linkerOn(queue).link('i1');
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );
      await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      server.childrenFail = true;
      clock = clock.add(const Duration(minutes: 1));

      final next = await linkerOn(queue).link('i1');

      expect(next.result, LinkResult.held);
      expect(next.reason, 'unconfirmed');
      expect(server.sent, hasLength(1));
    });
  });

  group('a 404 says the folder or the blob', () {
    test('404_with_the_folder_gone_holds_and_does_not_upload', () async {
      server.claims.clear();
      landingFiles.folderFails.add(FakeFilesLinks.landing);

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_unknown');
      final r = await row();
      expect(r.state, 'linking', reason: 'not sent back to upload');
      expect(r.blobMisses, 0);
      expect((await queue.batch('b1'))!.state, 'held');
    });

    test('404_with_the_folder_replaced_is_stale_not_an_upload', () async {
      server.claims.clear();
      landingFiles.trash(FakeFilesLinks.landing);

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.stale);
      expect((await row()).state, 'linking');
    });

    test('404_with_a_healthy_folder_uploads_once_then_links', () async {
      server.claims.clear();

      final first = await linkerOn(queue).link('i1');

      expect(first.result, LinkResult.needsUpload);
      final r = await row();
      expect(r.state, 'uploading');
      expect(r.reason, 'blob_missing');
      expect(r.blobMisses, 1);

      server.claims.add(hash);
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'linking', reason = NULL "
        "WHERE id = 'i1'",
      );
      expect((await linkerOn(queue).link('i1')).result, LinkResult.linked);
      expect(server.sent, hasLength(2));
    });

    test('repeated_404s_end_in_a_hold_not_a_loop', () async {
      server.claims.clear();
      for (var i = 0; i < maxBlobMisses; i++) {
        expect(
          (await linkerOn(queue).link('i1')).result,
          LinkResult.needsUpload,
        );
        await queue.database.customStatement(
          "UPDATE import_item SET state = 'linking' WHERE id = 'i1'",
        );
      }

      final last = await linkerOn(queue).link('i1');

      expect(last.result, LinkResult.held);
      expect(last.reason, 'blob_missing');
      final r = await row();
      expect(r.state, 'held');
      expect(r.reason, 'blob_missing');
      expect(server.sent, hasLength(maxBlobMisses + 1));
    });
  });
}

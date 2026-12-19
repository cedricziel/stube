import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_groups.dart';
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
  late FakeFilesLinks server;
  late ImportLinker linker;
  late ImportGroups groups;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final stillBytes = bytesOf(81);
  final motionBytes = bytesOf(82);
  final stillHash = blake3Of(stillBytes);
  final motionHash = blake3Of(motionBytes);

  // One Live Photo: the still and its clip, in `linking` with their hashes.
  Future<void> livePhoto(
    ImportQueue q, {
    String group = 'g1',
    String stem = 'IMG_1',
    String state = 'linking',
  }) async {
    for (final (id, part, ext, bytes) in [
      ('still', 'still', 'HEIC', stillBytes),
      ('motion', 'motion', 'MOV', motionBytes),
    ]) {
      await q.addItem(
        id: id,
        batchId: 'b1',
        groupId: group,
        part: part,
        stagedName: '$id.bin',
        displayName: '$stem.$ext',
        mediaType: part == 'still' ? 'image/heic' : 'video/quicktime',
        size: bytes.length,
      );
      await q.recordHash(id, blake3: blake3Of(bytes), size: bytes.length);
      await q.decide(
        id,
        ifCreateKey: (await q.item(id))!.createKey,
        state: state,
        reason: 'blob_present',
      );
    }
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeFilesLinks()..claims.addAll([stillHash, motionHash]);
    final landingFiles = FakeFiles()
      ..adopt(FakeFilesLinks.landing, 'Shared to Stube');
    linker = ImportLinker(
      queue: queue,
      files: server,
      landing: LandingFolders(
        queue: queue,
        files: landingFiles,
        now: () => clock,
      ),
      now: () => clock,
      jitter: () => 1,
    );
    groups = ImportGroups(queue);
    await batch(queue);
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: FakeFilesLinks.landing,
      name: 'Shared to Stube',
      now: t0,
    );
    await queue.useLandingFolder(
      'b1',
      folderId: FakeFilesLinks.landing,
      verifiedAt: t0,
    );
  });
  tearDown(() => queue.close());

  group('two parts, two items', () {
    test('pair_parts_have_independent_keys_and_state', () async {
      await livePhoto(queue);
      final still = await row('still');
      final motion = await row('motion');

      expect(still.groupId, motion.groupId);
      expect({
        still.createKey,
        still.addKey,
        motion.createKey,
        motion.addKey,
      }, hasLength(4));
      expect(still.blake3, isNot(motion.blake3));

      await queue.holdStep(
        'motion',
        identity: await queue.identity('motion'),
        step: 'linking',
        reason: 'access',
      );

      expect((await row('motion')).state, 'held');
      expect((await row('still')).state, 'linking', reason: 'untouched');
      expect((await row('still')).createKey, still.createKey);
    });

    test('group_is_done_only_when_both_parts_are_done', () async {
      await livePhoto(queue);
      expect((await groups.status('b1', 'g1')).isDone, isFalse);

      expect((await linker.link('motion')).result, LinkResult.linked);
      final half = await groups.status('b1', 'g1');
      expect(half.isDone, isFalse);
      expect(half.doneCount, 1);

      expect((await linker.link('still')).result, LinkResult.linked);
      final whole = await groups.status('b1', 'g1');
      expect(whole.isDone, isTrue);
      expect(whole.doneCount, 2);
    });

    test('unpaired_by_the_server_still_completes_the_group', () async {
      await livePhoto(queue);

      await linker.link('motion');
      await linker.link('still');

      // The fake server never pairs anything: two plain files in the folder.
      expect(server.holding(motionHash), hasLength(1));
      expect(server.holding(stillHash), hasLength(1));
      expect((await groups.status('b1', 'g1')).isDone, isTrue);
    });
  });

  group('the clip is linked before the still', () {
    test('a_still_waits_for_its_clip', () async {
      await livePhoto(queue);

      final early = await linker.link('still');

      expect(early.result, LinkResult.waiting);
      expect(early.reason, 'motion_first');
      expect(server.sent, isEmpty);

      await linker.link('motion');
      expect((await linker.link('still')).result, LinkResult.linked);
      expect(server.sent.map((s) => s.body['blob']), [motionHash, stillHash]);
    });

    test('a_clip_still_uploading_holds_the_still_back', () async {
      await livePhoto(queue);
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'uploading' WHERE id = 'motion'",
      );

      expect((await linker.link('still')).result, LinkResult.waiting);
      expect(server.sent, isEmpty);
    });

    for (final state in ['held', 'skipped']) {
      test('a_clip_that_is_${state}_does_not_hold_the_still_back', () async {
        await livePhoto(queue);
        await queue.database.customStatement(
          "UPDATE import_item SET state = '$state' WHERE id = 'motion'",
        );

        expect((await linker.link('still')).result, LinkResult.linked);
      });
    }
  });

  group('names', () {
    test('conflict_rename_gives_both_parts_the_same_suffix', () async {
      await livePhoto(queue);
      // Only the still's name is taken; the clip's is free.
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(99)));

      await linker.link('motion');
      await linker.link('still');

      expect(server.sent.map((s) => s.body['name']), [
        'IMG_1 (2).MOV',
        'IMG_1 (2).HEIC',
      ]);
      expect(server.sent.map((s) => s.body['on_conflict']), ['fail', 'fail']);
      expect((await row('motion')).displayName, 'IMG_1 (2).MOV');
      expect((await groups.status('b1', 'g1')).isDone, isTrue);
    });

    test('the_suffix_is_the_first_one_free_for_both_parts', () async {
      await livePhoto(queue);
      server.addFile('IMG_1.MOV', blake3: blake3Of(bytesOf(98)));
      server.addFile('IMG_1 (2).HEIC', blake3: blake3Of(bytesOf(97)));

      await linker.link('motion');
      await linker.link('still');

      expect(server.sent.map((s) => s.body['name']), [
        'IMG_1 (3).MOV',
        'IMG_1 (3).HEIC',
      ]);
    });

    test('free_names_stay_as_supplied', () async {
      await livePhoto(queue);

      await linker.link('motion');
      await linker.link('still');

      expect(server.sent.map((s) => s.body['name']), [
        'IMG_1.MOV',
        'IMG_1.HEIC',
      ]);
    });

    test('a_group_is_read_once_and_a_sent_part_fixes_the_names', () async {
      await livePhoto(queue);
      await linker.link('motion');
      final reads = server.reads.length;
      // A file takes the still's name after the clip was sent.
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(96)));

      await linker.link('still');

      expect(
        server.reads.sublist(reads).where((r) => r.startsWith('children:')),
        isEmpty,
        reason: 'names are fixed',
      );
      expect(server.sent.last.body['name'], 'IMG_1.HEIC');
    });

    test('an_incomplete_listing_renames_and_sends_nothing', () async {
      await livePhoto(queue);
      server.addFile('a.jpg', blake3: blake3Of(bytesOf(1)));
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(95)));
      server.pageSize = 1;
      server.truncateOnPage = 2;

      final outcome = await linker.link('motion');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.reason, 'unavailable');
      expect(server.sent, isEmpty);
      expect((await row('motion')).displayName, 'IMG_1.MOV');
      expect((await row('still')).displayName, 'IMG_1.HEIC');
    });

    test('names_taken_on_a_later_page_are_still_avoided', () async {
      await livePhoto(queue);
      server.addFile('a.jpg', blake3: blake3Of(bytesOf(1)));
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(94)));
      server.pageSize = 1;

      await linker.link('motion');

      expect(server.sent.single.body['name'], 'IMG_1 (2).MOV');
    });

    test('a_held_batch_reads_nothing_for_the_names', () async {
      await livePhoto(queue);
      await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

      final outcome = await linker.link('motion');

      expect(outcome.result, LinkResult.blocked);
      expect(server.reads, isEmpty);
      expect(server.sent, isEmpty);
    });

    test('shared_suffix_helper_works_on_names_without_an_extension', () {
      expect(suffixed('IMG_1.HEIC', 2), 'IMG_1 (2).HEIC');
      expect(suffixed('README', 3), 'README (3)');
      expect(suffixed('.hidden', 2), '.hidden (2)');
      expect(suffixed('a.tar.gz', 2), 'a.tar (2).gz');
      expect(sharedSuffixNames({'a': 'x.jpg'}, {'y.jpg'}), isNull);
    });
  });

  group('album and retry', () {
    test('album_add_names_the_still_only', () async {
      await queue.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');
      await livePhoto(queue);
      await queue.addItem(
        id: 'plain',
        batchId: 'b1',
        part: 'single',
        stagedName: 'p.bin',
        displayName: 'P.jpg',
        mediaType: 'image/jpeg',
        size: 1,
      );

      await linker.link('motion');
      await linker.link('still');

      expect((await row('motion')).state, 'done', reason: 'not an album entry');
      expect((await row('still')).state, 'waiting_asset');
      expect(
        [for (final i in await groups.albumTargets('b1')) i.id],
        ['still', 'plain'],
      );
    });

    test('still_done_video_failed_retry_uploads_only_the_video', () async {
      final uploads = FakeUploads(queue, onStored: server.claims.add);
      final uploader = ImportUploader(
        queue: queue,
        uploads: uploads,
        sources: const NoSources(),
        now: () => clock,
        jitter: () => 1,
      );
      await livePhoto(queue, state: 'uploading');
      // The still goes through; the clip's staged file cannot be read.
      expect((await uploader.upload('still')).step, UploadStep.uploaded);
      uploads.script.add(
        const Fails(UploadFailed(UploadFailureKind.sourceUnreadable)),
      );
      expect((await uploader.upload('motion')).step, UploadStep.held);
      server.claims.remove(motionHash);

      // The still waits for a clip that needs the person only while it is
      // transient; held, it no longer holds the still back.
      expect((await linker.link('still')).result, LinkResult.linked);
      final stillBefore = await row('still');
      expect(stillBefore.state, 'done');
      final calls = uploads.calls.length;

      final moved = await groups.retry('b1', 'g1');

      expect(moved, ['motion']);
      expect((await row('motion')).state, 'uploading');
      expect(await row('still'), stillBefore, reason: 'nothing of it moved');
      expect((await uploader.upload('motion')).step, UploadStep.uploaded);
      expect(uploads.calls, hasLength(calls + 1), reason: 'only the video');
      expect(
        await linker.link('motion').then((o) => o.result),
        LinkResult.linked,
      );
      expect((await groups.status('b1', 'g1')).isDone, isTrue);
    });

    test('a_failed_part_is_retried_like_a_held_one', () async {
      await livePhoto(queue);
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'failed' WHERE id = 'motion'",
      );

      expect(await groups.retry('b1', 'g1'), ['motion']);
      expect((await row('motion')).state, 'uploading');
    });

    test('a_name_is_fixed_once_the_body_is_claimed_or_renamed', () async {
      await livePhoto(queue);
      await queue.database.customStatement(
        "UPDATE import_item SET create_parent = 'stube:files:folder:x' "
        "WHERE id = 'still'",
      );
      await queue.database.customStatement(
        "UPDATE import_item SET create_key_rename = 'rk' WHERE id = 'motion'",
      );

      final renamed = await queue.renameUnsentParts({
        'still': 'IMG_1 (2).HEIC',
        'motion': 'IMG_1 (2).MOV',
      });

      expect(renamed, isEmpty);
      expect((await row('still')).displayName, 'IMG_1.HEIC');
      expect((await row('motion')).displayName, 'IMG_1.MOV');
    });

    test('a_retry_leaves_done_and_running_parts_alone', () async {
      await livePhoto(queue);
      await linker.link('motion');

      expect(await groups.retry('b1', 'g1'), isEmpty);
      expect((await row('still')).state, 'linking');
      expect((await row('motion')).state, 'done');
    });
  });
}

import 'dart:io';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_groups.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/landing_folder.dart';

import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';
import 'upload_support.dart';

void main() {
  late ImportQueue queue;
  late FakeFilesLinks server;
  late FakeServer library;
  late FakeSource source;
  late ImportLinker linker;
  late ImportPlanner planner;
  late ImportGroups groups;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final stillBytes = bytesOf(81);
  final motionBytes = bytesOf(82);
  final stillHash = blake3Of(stillBytes);
  final motionHash = blake3Of(motionBytes);

  // A Live Photo of two staged items, not yet planned.
  Future<void> stagePair(
    String suffix, {
    List<int>? still,
    List<int>? motion,
    String stem = 'IMG_1',
  }) async {
    for (final (part, ext, bytes) in [
      ('still', 'HEIC', still ?? stillBytes),
      ('motion', 'MOV', motion ?? motionBytes),
    ]) {
      final id = '$part$suffix';
      source.files['$id.bin'] = bytes;
      await queue.addItem(
        id: id,
        batchId: 'b1',
        groupId: 'g$suffix',
        part: part,
        stagedName: '$id.bin',
        displayName: '$stem.$ext',
        mediaType: part == 'still' ? 'image/heic' : 'video/quicktime',
        size: bytes.length,
      );
    }
  }

  // A pair in `linking` with its hashes.
  Future<void> linkingPair({String stem = 'IMG_1'}) async {
    await stagePair('', stem: stem);
    for (final id in ['still', 'motion']) {
      final bytes = id == 'still' ? stillBytes : motionBytes;
      await queue.recordHash(id, blake3: blake3Of(bytes), size: bytes.length);
      await queue.decide(
        id,
        ifCreateKey: (await queue.item(id))!.createKey,
        state: 'linking',
        reason: 'blob_present',
      );
    }
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  // Another run of the linker over [q], as a second engine pass would be.
  ImportLinker linkerOn(ImportQueue q, FakeFilesLinks files) => ImportLinker(
    queue: q,
    files: files,
    landing: LandingFolders(
      queue: q,
      files: FakeFiles()..adopt(FakeFilesLinks.landing, 'Shared to Stube'),
      now: () => clock,
    ),
    now: () => clock,
    jitter: () => 1,
  );

  Future<void> sql(String statement) =>
      queue.database.customStatement(statement);

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeFilesLinks()..claims.addAll([stillHash, motionHash]);
    library = FakeServer();
    source = FakeSource();
    planner = ImportPlanner(
      queue: queue,
      source: source,
      library: library,
      blobs: library,
    );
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

  group('the status of a group is one snapshot', () {
    // Runs [afterFirstRead] once, after the first select on the items has
    // answered and before it is handed back, and counts those selects.
    Future<(ImportQueue, _ItemReads)> watched() async {
      final reads = _ItemReads();
      final q = await openQueue(
        executor: NativeDatabase.memory().interceptWith(reads),
        newKey: countingKeys(),
      );
      return (q, reads);
    }

    test('parts_and_batch_come_from_the_same_read', () async {
      final (q, reads) = await watched();
      addTearDown(q.close);
      await batch(q);
      for (final (id, group, part) in [
        ('a', 'other', 'single'),
        ('still', 'g', 'still'),
        ('plain', null, 'single'),
        ('motion', 'g', 'motion'),
      ]) {
        await q.addItem(
          id: id,
          batchId: 'b1',
          groupId: group,
          part: part,
          stagedName: '$id.bin',
          displayName: 'IMG_$id',
          mediaType: 'image/heic',
          size: 5,
        );
      }
      await batch(q, id: 'b2');
      await q.addItem(
        id: 'elsewhere',
        batchId: 'b2',
        groupId: 'g',
        part: 'still',
        stagedName: 'e.bin',
        displayName: 'IMG_e',
        mediaType: 'image/heic',
        size: 5,
      );
      await q.database.customStatement(
        "UPDATE import_item SET state = 'done' WHERE id = 'still'",
      );
      // The clip changes the moment after the batch was read.
      reads.afterFirst = () => q.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = 'motion'",
      );
      reads.count = 0;

      final status = await ImportGroups(q).status('b1', 'g');

      expect(reads.count, 1, reason: 'the batch is read once');
      expect([for (final p in status.parts) p.id], ['still', 'motion']);
      expect([for (final p in status.parts) p.state], ['done', 'staged']);
      for (final p in status.parts) {
        expect(
          status.batchItems.firstWhere((i) => i.id == p.id),
          p,
          reason: 'the same row in both',
        );
      }
      expect((status.isDone, status.needsAttention), (false, false));
      // The next status sees the change, as one whole snapshot again.
      final next = await ImportGroups(q).status('b1', 'g');
      expect(next.needsAttention, isTrue);
    });
  });

  group('a clip is never album work', () {
    setUp(() => queue.changeAlbum('b1', albumId: 'alb1', albumRole: 'owner'));

    test('a_library_hit_for_both_parts_adds_only_the_still', () async {
      library.library[stillHash] = 'stube:photos:asset:s';
      library.library[motionHash] = 'stube:photos:asset:m';
      await stagePair('');

      await planner.plan('b1');

      expect((await row('still')).state, 'adding_to_album');
      final motion = await row('motion');
      expect((motion.state, motion.reason), ('done', 'in_library'));
      expect(motion.assetId, 'stube:photos:asset:m');
      expect(motion.albumAdded, isFalse);
    });

    test(
      'a_library_hit_for_the_clip_alone_is_done_the_still_uploads',
      () async {
        library.library[motionHash] = 'stube:photos:asset:m';
        await stagePair('');

        await planner.plan('b1');

        expect((await row('motion')).state, 'done');
        expect((await row('still')).state, 'uploading');
      },
    );

    test('no_item_is_album_work_that_the_album_add_never_names', () async {
      library.library[stillHash] = 'stube:photos:asset:s';
      library.library[motionHash] = 'stube:photos:asset:m';
      await stagePair('');
      await stagePair('2', still: bytesOf(5), motion: bytesOf(6));
      library.library[blake3Of(bytesOf(6))] = 'stube:photos:asset:m2';

      await planner.plan('b1');

      final targets = {for (final i in await groups.albumTargets('b1')) i.id};
      for (final i in await queue.items('b1')) {
        if (i.state == 'adding_to_album' || i.state == 'waiting_asset') {
          expect(targets, contains(i.id), reason: '${i.id} would be stuck');
        }
      }
      expect((await row('motion2')).state, 'done');
    });
  });

  group('a pair shared twice and a pair with a part that failed', () {
    Future<void> allDone(List<String> ids) async {
      for (final id in ids) {
        await sql("UPDATE import_item SET state = 'done' WHERE id = '$id'");
      }
    }

    Future<void> twice() async {
      await stagePair('');
      await stagePair('2', stem: 'IMG_1_copy');
      await planner.plan('b1');
    }

    test('a_pair_shared_twice_is_left_out_whole_and_covered', () async {
      await twice();
      expect((await row('still2')).reason, 'duplicate');
      expect((await row('motion2')).reason, 'duplicate');

      // While the first is not done, the copy is not either: no false success.
      var copy = await groups.status('b1', 'g2');
      expect(copy.isDone, isFalse);
      expect(copy.needsAttention, isFalse);

      await allDone(['still', 'motion']);

      copy = await groups.status('b1', 'g2');
      expect(copy.isDone, isTrue);
      expect(copy.isDuplicate, isTrue, reason: 'terminal, nothing lost');
      expect(copy.needsAttention, isFalse);
      expect((await groups.status('b1', 'g')).isDuplicate, isFalse);
    });

    test('a_pair_partly_a_copy_is_done_when_the_rest_is', () async {
      await stagePair('');
      await stagePair('2', motion: bytesOf(9));
      await planner.plan('b1');
      await allDone(['still', 'motion']);
      expect((await row('still2')).state, 'skipped');
      expect((await groups.status('b1', 'g2')).isDone, isFalse);

      await allDone(['motion2']);

      final status = await groups.status('b1', 'g2');
      expect(status.isDone, isTrue);
      expect(status.isDuplicate, isFalse, reason: 'its clip is its own');
    });

    test('a_copy_of_a_part_that_failed_is_not_covered', () async {
      await twice();
      await allDone(['motion']);
      await sql("UPDATE import_item SET state = 'failed' WHERE id = 'still'");

      final copy = await groups.status('b1', 'g2');

      expect(copy.isDone, isFalse);
      expect(copy.needsAttention, isTrue);
    });

    test('a_pair_with_an_oversize_part_is_not_done', () async {
      await stagePair('');
      await planner.plan('b1');
      await allDone(['still']);
      await sql(
        "UPDATE import_item SET state = 'skipped', reason = 'too_large' "
        "WHERE id = 'motion'",
      );

      final status = await groups.status('b1', 'g');

      expect(status.isDone, isFalse);
      expect(status.needsAttention, isTrue);
      expect(status.isDuplicate, isFalse);
    });

    test('a_part_left_out_for_size_is_not_covered_by_an_equal_hash', () async {
      await stagePair('');
      await planner.plan('b1');
      await allDone(['still']);
      await sql(
        "UPDATE import_item SET state = 'skipped', reason = 'too_large', "
        "blake3 = '$stillHash' WHERE id = 'motion'",
      );

      final status = await groups.status('b1', 'g');

      expect(status.isDone, isFalse);
      expect(status.needsAttention, isTrue);
    });

    test('a_pair_with_a_held_or_failed_part_needs_attention', () async {
      for (final state in ['held', 'failed']) {
        await sql('DELETE FROM import_item');
        await stagePair('');
        await sql("UPDATE import_item SET state = 'done' WHERE id = 'still'");
        await sql(
          "UPDATE import_item SET state = '$state' WHERE id = 'motion'",
        );

        final status = await groups.status('b1', 'g');

        expect((status.isDone, status.needsAttention), (false, true));
      }
    });

    test('retry_leaves_a_skipped_part_alone', () async {
      await twice();
      final before = await row('still2');

      expect(await queue.retryPart('still2', now: t0), isFalse);
      expect(await groups.retry('b1', 'g2', now: t0), isEmpty);

      expect(await row('still2'), before);
    });
  });

  group('the names of a pair stay one stem', () {
    test('a_held_clip_keeps_the_stem_of_the_still_it_waited_for', () async {
      await linkingPair();
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(99)));
      await sql(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = 'motion'",
      );

      expect((await linker.link('still')).result, LinkResult.linked);

      expect(server.sent.single.body['name'], 'IMG_1 (2).HEIC');
      expect((await row('motion')).displayName, 'IMG_1 (2).MOV');

      // The clip is retried later and links under the same stem.
      expect(await queue.retryPart('motion', now: t0), isTrue);
      await sql("UPDATE import_item SET state = 'linking' WHERE id = 'motion'");
      expect((await linker.link('motion')).result, LinkResult.linked);
      expect(server.sent.last.body['name'], 'IMG_1 (2).MOV');
    });

    for (final (name, change) in <(String, Future<void> Function())>[
      (
        'a_part_restaged',
        () async {
          await queue.restage('motion', size: 9);
        },
      ),
      (
        'a_part_claimed',
        () => queue.database.customStatement(
          "UPDATE import_item SET create_parent = 'stube:files:folder:x' "
          "WHERE id = 'motion'",
        ),
      ),
      (
        'a_name_changed',
        () => queue.database.customStatement(
          "UPDATE import_item SET display_name = 'IMG_9.MOV' "
          "WHERE id = 'motion'",
        ),
      ),
      (
        'a_part_added',
        () => queue.addItem(
          id: 'extra',
          batchId: 'b1',
          groupId: 'g',
          part: 'motion',
          stagedName: 'extra.bin',
          displayName: 'IMG_1.MOV',
          mediaType: 'video/quicktime',
          size: 3,
        ),
      ),
      (
        'the_batch_held',
        () async {
          await queue.holdBatch('b1', reason: 'access', now: t0);
        },
      ),
      (
        'the_folder_replaced',
        () async {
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
        },
      ),
    ]) {
      test('a_plan_is_dropped_when_${name}_during_the_listing', () async {
        await linkingPair();
        server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(99)));
        server.afterCall = (call) async {
          if (call != 'children') return;
          server.afterCall = null;
          await change();
        };
        final before = {
          for (final id in ['still', 'motion']) id: (await row(id)).displayName,
        };

        final out = await linker.link('motion');

        expect(out.result, LinkResult.stale);
        expect(server.sent, isEmpty, reason: 'nothing is sent on a stale plan');
        expect((await row('still')).displayName, before['still']);
        // The clip's name is the stored one in every case but the one that
        // changed it itself: the plan's rename was not applied to it.
        expect(
          (await row('motion')).displayName,
          name == 'a_name_changed' ? 'IMG_9.MOV' : before['motion'],
          reason: 'a rejected plan renames no part',
        );
      });
    }

    test('a_conflict_after_the_listing_holds_instead_of_splitting', () async {
      await linkingPair();
      // The names are free when they are listed; the clip's name is taken a
      // moment later.
      server.afterListing = () async {
        server.afterListing = null;
        server.addFile('IMG_1.MOV', blake3: blake3Of(bytesOf(98)));
      };

      final out = await linker.link('motion');

      expect((out.result, out.reason), (LinkResult.held, 'name_conflict'));
      expect(server.sent, hasLength(1), reason: 'no rename body was sent');
      expect(server.sent.single.body['on_conflict'], 'fail');
      expect((await row('motion')).state, 'held');
      // The still waits for the decision rather than going out alone.
      final still = await linker.link('still');
      expect(
        (still.result, still.reason),
        (LinkResult.waiting, 'name_conflict'),
      );
      expect(server.sent, hasLength(1));

      // The person retries: both parts are planned again under one new stem.
      expect(await queue.retryPart('motion', now: t0), isTrue);
      expect((await linker.link('motion')).result, LinkResult.linked);
      expect((await linker.link('still')).result, LinkResult.linked);
      expect(server.sent.skip(1).map((s) => s.body['name']), [
        'IMG_1 (2).MOV',
        'IMG_1 (2).HEIC',
      ]);
    });

    test('a_conflict_for_the_still_after_the_clip_linked_holds_it', () async {
      await linkingPair();
      expect((await linker.link('motion')).result, LinkResult.linked);
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(97)));

      final out = await linker.link('still');

      expect((out.result, out.reason), (LinkResult.held, 'name_conflict'));
      expect(server.sent, hasLength(2));
      expect(server.sent.last.body['on_conflict'], 'fail');
      expect((await row('motion')).displayName, 'IMG_1.MOV', reason: 'linked');
    });

    test('a_part_with_a_file_fixes_the_names_even_without_a_claim', () async {
      await linkingPair();
      expect(await queue.groupNameSnapshot('b1', 'g'), isNotNull);
      await sql("UPDATE import_item SET file_id = 'f' WHERE id = 'motion'");

      expect(await queue.groupNameSnapshot('b1', 'g'), isNull);
    });

    test('a_single_item_still_takes_the_next_free_name', () async {
      await queue.addItem(
        id: 'one',
        batchId: 'b1',
        part: 'single',
        stagedName: 'one.bin',
        displayName: 'IMG_1.HEIC',
        mediaType: 'image/heic',
        size: stillBytes.length,
      );
      await queue.recordHash('one', blake3: stillHash, size: stillBytes.length);
      await queue.decide(
        'one',
        ifCreateKey: (await row('one')).createKey,
        state: 'linking',
      );
      server.addFile('IMG_1.HEIC', blake3: blake3Of(bytesOf(96)));

      expect((await linker.link('one')).result, LinkResult.linked);

      expect(server.sent.last.body['on_conflict'], 'rename');
    });
  });

  group('a create body is the stored one, whatever an older listing said', () {
    // Every body sent under one key.
    Map<String, Set<String>> bodiesByKey() {
      final out = <String, Set<String>>{};
      for (final sent in server.sent) {
        out.putIfAbsent(sent.key, () => {}).add(sent.body.toString());
      }
      return out;
    }

    Future<Set<String>> stems() async => {
      for (final id in ['still', 'motion'])
        (await row(id)).displayName.replaceAll(RegExp(r'\.[A-Z]+$'), ''),
    };

    test('a_listing_that_says_free_cannot_send_an_old_name', () async {
      await linkingPair();
      final other = linkerOn(queue, server);
      server.afterListing = () async {
        server.afterListing = null;
        // Another run lists after the name was taken, commits the suffix and
        // claims the key; its answer is lost.
        server.addFile('IMG_1.MOV', blake3: blake3Of(bytesOf(98)));
        server.loseNextAnswer = true;
        expect((await other.link('motion')).result, LinkResult.waiting);
        clock = clock.add(const Duration(days: 1));
      };

      final out = await linker.link('motion');

      expect(out.result, LinkResult.stale, reason: 'the plan is replanned');
      expect(server.sent, hasLength(1), reason: 'the old name is not sent');
      expect(bodiesByKey().values.every((b) => b.length == 1), isTrue);
      expect((await row('motion')).displayName, 'IMG_1 (2).MOV');
      expect((await row('still')).displayName, 'IMG_1 (2).HEIC');

      // The next run goes on under the same key with the same body.
      expect((await linker.link('motion')).result, LinkResult.linked);
      expect((await linker.link('still')).result, LinkResult.linked);
      expect(bodiesByKey().values.every((b) => b.length == 1), isTrue);
      expect(await stems(), {'IMG_1 (2)'});
      expect(
        {for (final n in server.nodes.values) n.name}
            .where((n) => n.startsWith('IMG_1 (2)')),
        hasLength(2),
      );
    });

    test('a_name_that_changed_after_the_read_is_not_sent', () async {
      await linkingPair();
      final read = await row('motion');
      final identity = await queue.identity('motion');
      await queue.database.customStatement(
        "UPDATE import_item SET display_name = 'IMG_1 (2).MOV' "
        "WHERE id = 'motion'",
      );

      final claim = await queue.claimStep(
        'motion',
        identity: identity,
        from: 'linking',
        now: clock,
        body: CreateBody.fail,
        expectName: read.displayName,
      );

      expect(claim.kind, SendClaimKind.stale);
      expect((await row('motion')).createParent, isNull, reason: 'no claim');
      // The claim that goes names the stored name.
      final go = await queue.claimStep(
        'motion',
        identity: identity,
        from: 'linking',
        now: clock,
        body: CreateBody.fail,
        expectName: 'IMG_1 (2).MOV',
      );
      expect((go.kind, go.name), (SendClaimKind.go, 'IMG_1 (2).MOV'));
    });

    test('a_restart_sends_the_same_body_under_the_same_key', () async {
      final dir = Directory.systemTemp.createTempSync('name-race-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      await queue.close();
      queue = await openQueue(executor: NativeDatabase(file));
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
      await linkingPair();
      server.addFile('IMG_1.MOV', blake3: blake3Of(bytesOf(98)));
      server.loseNextAnswer = true;
      expect(
        (await linkerOn(queue, server).link('motion')).result,
        LinkResult.waiting,
      );
      final first = server.sent.single;
      await queue.close();

      queue = await openQueue(executor: NativeDatabase(file));
      clock = clock.add(const Duration(days: 1));
      final again = linkerOn(queue, server);
      expect((await again.link('motion')).result, LinkResult.linked);
      expect((await again.link('still')).result, LinkResult.linked);

      expect(server.sent[1].key, first.key);
      expect(server.sent[1].body.toString(), first.body.toString());
      expect(first.body['name'], 'IMG_1 (2).MOV');
      expect(await stems(), {'IMG_1 (2)'});
      expect(bodiesByKey().values.every((b) => b.length == 1), isTrue);
    });
  });

  group('only the link is ordered, never the upload', () {
    late FakeUploads uploads;
    late ImportUploader uploader;

    setUp(() {
      uploads = FakeUploads(queue, onStored: server.claims.add);
      uploader = ImportUploader(
        queue: queue,
        uploads: uploads,
        sources: const NoSources(),
        now: () => clock,
        jitter: () => 1,
      );
    });

    Future<void> uploadingPair() async {
      await linkingPair();
      await sql("UPDATE import_item SET state = 'uploading'");
    }

    test('a_still_uploads_while_the_clip_is_pending', () async {
      await uploadingPair();

      final out = await uploader.upload('still');

      expect(out.step, UploadStep.uploaded);
      expect((await row('still')).state, 'linking');
      expect((await row('motion')).state, 'uploading');
      // Only the link waits for the clip.
      final link = await linker.link('still');
      expect((link.result, link.reason), (LinkResult.waiting, 'motion_first'));
      expect(server.sent, isEmpty);
    });

    test('a_still_uploads_while_the_clip_is_held', () async {
      await uploadingPair();
      await sql(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = 'motion'",
      );

      expect((await uploader.upload('still')).step, UploadStep.uploaded);
      expect((await linker.link('still')).result, LinkResult.linked);
    });

    test('the_clip_uploads_while_the_still_waits_to_link', () async {
      await uploadingPair();
      await uploader.upload('still');

      expect((await uploader.upload('motion')).step, UploadStep.uploaded);
      expect((await linker.link('motion')).result, LinkResult.linked);
      expect((await linker.link('still')).result, LinkResult.linked);
      expect(server.sent.map((s) => s.body['blob']), [motionHash, stillHash]);
    });
  });
}

final class _ItemReads extends QueryInterceptor {
  int count = 0;
  Future<void> Function()? afterFirst;

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    final rows = await super.runSelect(executor, statement, args);
    if (statement.contains('FROM "import_item"')) {
      count++;
      final hook = afterFirst;
      afterFirst = null;
      if (hook != null) await hook();
    }
    return rows;
  }
}

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';

import 'link_support.dart';
import 'network_support.dart';
import 'planner_support.dart';
import 'support.dart';
import 'upload_support.dart';

// What changes while an answer is on its way, each of which the gate refuses.
final changes = <(String, SendConditions, String)>[
  (
    'another_account',
    const SendConditions(network: wifi, session: grace, household: 'h1'),
    'account_mismatch',
  ),
  (
    'another_household',
    const SendConditions(network: wifi, session: ada, household: 'h2'),
    'household_mismatch',
  ),
  (
    'mobile_data',
    const SendConditions(network: cellular, session: ada, household: 'h1'),
    'waiting_for_wifi',
  ),
];

void main() {
  late World w;

  setUp(() async {
    w = await World.open();
  });
  tearDown(() => w.queue.close());

  group('the gate fails closed', () {
    test('a_queue_without_a_reader_sends_nothing', () async {
      final q = await openQueueWith(conditions: null, newKey: countingKeys());
      addTearDown(q.close);
      await batch(q);
      await item(q);
      await q.recordHash('i1', blake3: World.hashOf(1), size: 42);
      await q.decide(
        'i1',
        ifCreateKey: (await q.item('i1'))!.createKey,
        state: 'uploading',
      );
      final uploads = FakeUploads(q, onStored: (_) {});
      final uploader = ImportUploader(
        queue: q,
        uploads: uploads,
        sources: const NoSources(),
      );

      final out = await uploader.upload('i1');

      expect((out.step, out.reason), (UploadStep.waiting, 'no_conditions'));
      expect(uploads.calls, isEmpty);
      expect(await q.sendBlockFor('b1'), 'no_conditions');
      final r = await q.item('i1');
      expect((r!.state, r.attempts, r.nextAttemptAt), ('uploading', 0, null));
    });

    test('a_reader_that_fails_sends_nothing', () async {
      final q = await openQueue(conditions: () => throw StateError('gone'));
      addTearDown(q.close);
      await batch(q);

      expect(await q.sendBlockFor('b1'), 'conditions_unavailable');
    });

    test('a_missing_batch_cannot_send', () async {
      expect(await w.queue.sendBlockFor('nope'), 'batch_unknown');
    });

    test('a_deleted_batch_cannot_send_for_its_items', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      await w.queue.database.customStatement('DELETE FROM import_batch');

      // The item belongs to no batch of this account any more: it is unknown,
      // and nothing is sent for it.
      await expectLater(
        w.uploader.upload('i1'),
        throwsA(isA<ImportUnknownItem>()),
      );
      expect(w.uploads.calls, isEmpty);
      expect(await w.queue.sendBlockFor('b1'), 'batch_unknown');
    });

    test('a_foreign_batch_cannot_send_or_be_changed', () async {
      await w.queue.database.customStatement(
        'INSERT INTO import_batch (id, created_at, server, account, '
        "household_id) VALUES ('foreign', 0, 'https://home.example', "
        "'grace', 'h1')",
      );

      expect(await w.queue.sendBlockFor('foreign'), 'batch_unknown');
      expect(await w.queue.allowCellular('foreign', allowed: true), isFalse);
      final rows = await select(
        w.queue,
        "SELECT cellular_ok FROM import_batch WHERE id = 'foreign'",
      );
      expect(rows.single['cellular_ok'], 0, reason: 'not touched');
    });

    test('allow_cellular_reports_whether_it_changed_a_batch', () async {
      await w.shareBatch('b1');

      expect(await w.queue.allowCellular('b1', allowed: true), isTrue);
      expect(await w.queue.allowCellular('missing', allowed: true), isFalse);
    });
  });

  group('the landing folder asks again before every request', () {
    // The first answer of [call] is held while [change] happens; nothing more
    // may be asked afterwards, and nothing is held or recorded as verified.
    for (final (name, conditions, reason) in changes) {
      for (final call in [
        'homeRoot',
        'folder',
        'createFolder',
        'chain',
        'shareCount',
        'linkCount',
      ]) {
        test('${name}_after_${call}_makes_no_further_request', () async {
          await w.queue.createBatch(
            id: 'b1',
            owner: ada,
            householdId: 'h1',
            createdAt: t0,
          );
          if (call == 'folder') {
            // A recorded folder is read before it is checked.
            await w.queue.recordLandingFolder(
              owner: ada,
              householdId: 'h1',
              folderId: FakeFilesLinks.landing,
              name: 'Shared to Stube',
              now: t0,
            );
          }
          if (call == 'createFolder') {
            // The first name is taken, so the loop asks a second time.
            w.landingFiles.addFolder('Shared to Stube');
          }
          // A shared folder would be held for the person if the check went on.
          w.landingFiles.shares[FakeFilesLinks.landing] = 1;
          var calls = 0;
          w.landingFiles.afterCall = (c) async {
            if (c != call) return;
            w.landingFiles.afterCall = null;
            calls = w.landingFiles.calls;
            w.now = conditions;
          };

          final out = await w.landing.prepare('b1');

          expect(out.isReady, isFalse);
          expect(out.reason, reason);
          expect(w.landingFiles.calls, calls, reason: 'no request after it');
          final b = await w.queue.batch('b1');
          expect(b!.state, isNot('held'), reason: 'no hold was written');
          expect(b.landingFolder, isNull, reason: 'nothing was used');
          final folder = await w.queue.landingFolder('h1');
          expect(folder?.verifiedAt, isNull);
        });
      }
    }

    test('the_result_is_not_written_when_the_gate_closed_at_the_end', () async {
      await w.queue.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
      );
      // The check ends with the link read of the last node of the chain (the
      // root and the folder): deny exactly after that answer.
      var links = 0;
      w.landingFiles.afterCall = (c) async {
        if (c == 'linkCount' && ++links == 2) w.now = changes.first.$2;
      };

      final out = await w.landing.prepare('b1');

      expect(links, 2, reason: 'every read was made while it was allowed');
      expect(out.isReady, isFalse);
      expect(out.reason, 'account_mismatch');
      final b = await w.queue.batch('b1');
      expect(b!.landingFolder, isNull);
      expect(b.state, isNot('held'));
    });

    test('a_recorded_folder_is_not_read_after_the_home_root_changed', () async {
      await w.queue.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
      );
      await w.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: FakeFilesLinks.landing,
        name: 'Shared to Stube',
        now: t0,
      );
      w.landingFiles.afterCall = (c) async {
        if (c == 'homeRoot') w.now = changes.first.$2;
      };

      final out = await w.landing.prepare('b1');

      expect(out.reason, 'account_mismatch');
      expect(w.landingFiles.reads, isEmpty, reason: 'the folder was not read');
    });

    test('choosing_a_new_folder_asks_again_after_the_home_root', () async {
      await w.queue.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
      );
      w.landingFiles.afterCall = (c) async {
        if (c == 'homeRoot') w.now = changes.first.$2;
      };

      final out = await w.landing.chooseNewFolder('b1');

      expect(out.reason, 'account_mismatch');
      expect(w.landingFiles.created, isEmpty, reason: 'no folder was created');
      expect(await w.queue.landingFolder('h1'), isNull);
    });
  });

  group('a listing asks again before every page', () {
    Future<void> pair() async {
      await w.shareBatch('b1');
      for (final (id, part, ext, n) in [
        ('still', 'still', 'HEIC', 1),
        ('motion', 'motion', 'MOV', 2),
      ]) {
        await w.queue.addItem(
          id: id,
          batchId: 'b1',
          groupId: 'g',
          part: part,
          stagedName: '$id.bin',
          displayName: 'IMG_1.$ext',
          mediaType: part == 'still' ? 'image/heic' : 'video/quicktime',
          size: bytesOf(n).length,
        );
        await w.queue.recordHash(
          id,
          blake3: World.hashOf(n),
          size: bytesOf(n).length,
        );
        await w.queue.decide(
          id,
          ifCreateKey: (await w.queue.item(id))!.createKey,
          state: 'linking',
          reason: 'blob_present',
        );
        w.files.claims.add(World.hashOf(n));
      }
      // Names taken in the landing folder, on several pages.
      w.files.addFile('IMG_1.HEIC', blake3: World.hashOf(50));
      w.files.addFile('other-a.jpg', blake3: World.hashOf(51));
      w.files.addFile('other-b.jpg', blake3: World.hashOf(52));
      w.files.pageSize = 1;
    }

    for (final (name, conditions, reason) in changes) {
      test('${name}_between_pages_of_the_group_name_plan', () async {
        await pair();
        var pages = 0;
        w.files.afterCall = (call) async {
          if (call != 'children') return;
          pages++;
          if (pages == 1) w.now = conditions;
        };
        final before = {
          for (final id in ['still', 'motion'])
            id: (await w.queue.item(id))!.displayName,
        };

        final out = await w.linker.link('motion');

        expect(out.result, LinkResult.waiting);
        expect(out.reason, reason);
        expect(pages, 1, reason: 'the second page was never asked for');
        expect(w.files.sent, isEmpty);
        for (final id in ['still', 'motion']) {
          final r = (await w.queue.item(id))!;
          expect(r.displayName, before[id], reason: 'no partial plan');
          expect(r.state, 'linking');
        }
      });
    }

    test('a_conflict_read_and_the_422_listing_ask_again_too', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      await w.queue.recordUploaded(
        'i1',
        identity: await w.queue.identity('i1'),
      );
      w.files.claims.add(World.hashOf(1));
      w.files.addFile('IMG_i1.jpg', blake3: World.hashOf(60));
      // 409: the name is taken; the node read that follows is held while the
      // session changes.
      w.files.afterCall = (call) async {
        if (call != 'create') return;
        w.files.afterCall = null;
        w.now = changes.first.$2;
      };

      final out = await w.linker.link('i1');

      expect(out.result, LinkResult.waiting);
      expect(out.reason, 'account_mismatch');
      expect(w.files.reads, isEmpty, reason: 'no read after the change');
      expect((await w.queue.item('i1'))!.state, 'linking');
    });

    test('the_album_list_is_asked_after_the_lookup', () async {
      await w.shareBatch('b1', album: 'album-1');
      await w.queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'IMG_i1.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await w.queue.recordHash('i1', blake3: World.hashOf(1), size: 64);
      await w.queue.decide(
        'i1',
        ifCreateKey: (await w.queue.item('i1'))!.createKey,
        state: 'linking',
      );
      await w.queue.recordLinked(
        'i1',
        identity: await w.queue.identity('i1'),
        fileId: 'stube:files:file:i1',
      );
      w.albums.library[World.hashOf(1)] = 'stube:photos:asset:i1';
      w.albums.afterLookup = () async {
        w.albums.afterLookup = null;
        w.now = changes.first.$2;
      };

      final out = await w.adder.step('i1');

      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'account_mismatch');
      expect(w.albums.listReads, 0, reason: 'the list was not asked for');
      expect(w.albums.adds, isEmpty);
    });
  });

  group('the planner stops for a cancel that came while the gate was read', () {
    // A queue whose reader the test can hold: the cancel arrives while the
    // plan awaits the gate.
    for (final (label, after) in [
      ('lookup', 'before_the_lookup'),
      ('check', 'before_the_blob_check'),
    ]) {
      test('a_cancel_during_the_gate_sends_nothing_$after', () async {
        await w.shareBatch('b1');
        await w.queue.addItem(
          id: 'i1',
          batchId: 'b1',
          part: 'single',
          stagedName: 'i1.bin',
          displayName: 'IMG_i1.jpg',
          mediaType: 'image/jpeg',
          size: bytesOf(1).length,
        );
        w.source.files['i1.bin'] = bytesOf(1);
        final cancel = ImportCancel();
        var reads = 0;
        // The Nth reading of the conditions is the one the plan awaits when
        // the cancel comes: 1 for the lookup gate, 2 for the blob check gate.
        final target = label == 'lookup' ? 1 : 2;
        w.state.reader = () {
          reads++;
          if (reads == target) cancel.cancel();
          return World.normal;
        };
        // A lookup that finds nothing, so a check would follow.
        final report = await w.planner.plan('b1', cancel: cancel);

        expect(report.cancelled, isTrue);
        expect(
          w.plannerServer.checks,
          isEmpty,
          reason: 'no blob check after the cancel',
        );
        if (label == 'lookup') {
          expect(w.plannerServer.lookups, isEmpty);
        }
        expect(report.decisions, isEmpty);
        expect((await w.queue.item('i1'))!.state, isNot('uploading'));
      });
    }
  });
}

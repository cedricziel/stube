import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show Variable;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';

import 'cancel_support.dart';
import 'planner_support.dart';
import 'real_upload_support.dart';
import 'support.dart';

// A cancelled batch (and one that is gone) is terminal: every write, claim and
// send for it is refused, also for a row a state check alone would let through.
// Those rows are made by hand: the batch is cancelled and then an item is put
// back into a live state, so that only the guard under test can refuse.
late Rig r;

ImportQueue get q => r.queue;

void main() {
  setUp(() async {
    r = await Rig.open();
    await r.shareBatch('b1', album: 'album-1');
    await r.addItem('i1', 'b1', 'uploading');
    // The same bytes, for the duplicate verdict to name as its representative.
    await r.addItem('twin', 'b1', 'uploading');
  });
  tearDown(() async {
    await r.dispose();
    r.stagingWorld.dispose();
  });

  Future<Map<String, Object?>> raw(String id) async =>
      (await q.database
              .customSelect(
                'SELECT * FROM import_item WHERE id = ?1',
                variables: [Variable.withString(id)],
              )
              .getSingle())
          .data;

  Future<Map<String, Object?>> rawBatch() async =>
      (await q.database
              .customSelect("SELECT * FROM import_batch WHERE id = 'b1'")
              .getSingle())
          .data;

  // The item, put back into [state] with no wait, as if nothing had cancelled it.
  Future<void> resurrect(
    String id,
    String state, {
    String? reason,
    String? uploadKey,
    String? uploadPath,
    String? createParent,
    String? fileId,
    String? assetId,
  }) => q.database.customStatement(
    'UPDATE import_item SET state = ?, reason = ?, attempts = 0, '
    'next_attempt_at = NULL, upload_key = ?, upload_path = ?, '
    'create_parent = ?, file_id = ?, asset_id = ? WHERE id = ?',
    [state, reason, uploadKey, uploadPath, createParent, fileId, assetId, id],
  );

  Future<void> cancel() async => expect(await q.cancelBatch('b1'), isNotNull);

  AlbumSnapshot at(String state) => AlbumSnapshot(
    state: state,
    reason: null,
    attempts: 0,
    nextAttemptAt: null,
  );

  // Every write that answers a [PlanWrite], with the state its item is in.
  late StepIdentity step;
  late AlbumIdentity album;
  var twinKey = 'none';
  final writes =
      <({String name, String state, Future<Object?> Function(String id) call})>[
        (
          name: 'recordUploaded',
          state: 'uploading',
          call: (id) => q.recordUploaded(id, identity: step),
        ),
        (
          name: 'recordLinked',
          state: 'linking',
          call: (id) => q.recordLinked(id, identity: step, fileId: 'f'),
        ),
        (
          name: 'holdStep',
          state: 'uploading',
          call: (id) =>
              q.holdStep(id, identity: step, step: 'uploading', reason: 'x'),
        ),
        (
          name: 'skipStep',
          state: 'uploading',
          call: (id) =>
              q.skipStep(id, identity: step, step: 'uploading', reason: 'x'),
        ),
        (
          name: 'parkStep',
          state: 'uploading',
          call: (id) => q.parkStep(
            id,
            identity: step,
            step: 'uploading',
            reason: 'x',
            retryAt: null,
          ),
        ),
        (
          name: 'sendToUpload',
          state: 'linking',
          call: (id) =>
              q.sendToUpload(id, identity: step, body: CreateBody.fail),
        ),
        (
          name: 'beginHashing',
          state: 'staged',
          call: (id) async => q.beginHashing(id, ifCreateKey: step.createKey),
        ),
        (
          name: 'abandonHashing',
          state: 'hashing',
          call: (id) => q.abandonHashing(id, ifCreateKey: step.createKey),
        ),
        (
          name: 'decide',
          state: 'staged',
          call: (id) =>
              q.decide(id, ifCreateKey: step.createKey, state: 'uploading'),
        ),
        (
          name: 'decideInLibrary',
          state: 'staged',
          call: (id) =>
              q.decideInLibrary(id, ifCreateKey: step.createKey, assetId: 'a'),
        ),
        (
          name: 'decideDuplicate',
          state: 'staged',
          call: (id) => q.decideDuplicate(
            id,
            ifCreateKey: step.createKey,
            blake3: Rig.hashOf(1),
            ofItem: 'twin',
            ofCreateKey: twinKey,
          ),
        ),
        (
          name: 'recordPlannedHash',
          state: 'staged',
          call: (id) => q.recordPlannedHash(
            id,
            ifCreateKey: step.createKey,
            blake3: otherHash,
            size: 1,
          ),
        ),
        (
          name: 'recordAsset',
          state: 'waiting_asset',
          call: (id) => q.recordAsset(
            id,
            identity: album,
            at: at('waiting_asset'),
            assetId: 'a',
          ),
        ),
        (
          name: 'parkAlbumStep',
          state: 'waiting_asset',
          call: (id) => q.parkAlbumStep(
            id,
            identity: album,
            at: at('waiting_asset'),
            reason: 'x',
            retryAt: null,
          ),
        ),
        (
          name: 'recordAlbumAdded',
          state: 'adding_to_album',
          call: (id) => q.recordAlbumAdded(
            id,
            identity: album,
            at: at('adding_to_album'),
          ),
        ),
        (
          name: 'endAlbumStep',
          state: 'adding_to_album',
          call: (id) => q.endAlbumStep(
            id,
            identity: album,
            at: at('adding_to_album'),
            state: 'held',
            reason: 'x',
          ),
        ),
      ];

  Future<void> captureIdentities() async {
    step = await q.identity('i1');
    twinKey = (await q.item('twin'))?.createKey ?? 'none';
    album = AlbumIdentity.of((await q.item('i1'))!, await q.batch('b1'));
  }

  group('a cancelled batch answers stale to every write', () {
    test('no_write_of_any_step_changes_a_cancelled_batchs_item', () async {
      await captureIdentities();
      await cancel();
      final batchBefore = await rawBatch();
      for (final w in writes) {
        await resurrect('i1', w.state);
        // The twin for decideDuplicate, so the guard is the only refusal.
        final before = await raw('i1');

        final answer = await w.call('i1');

        expect(
          answer,
          anyOf(PlanWrite.stale, UploadSend.stale),
          reason: w.name,
        );
        expect(await raw('i1'), before, reason: '${w.name} wrote nothing');
      }
      expect(await rawBatch(), batchBefore);
    });

    test('no_claim_goes_for_a_cancelled_batch', () async {
      await captureIdentities();
      await cancel();

      await resurrect('i1', 'uploading');
      final upload = await q.claimStep(
        'i1',
        identity: step,
        from: 'uploading',
        now: r.clock,
      );
      await resurrect('i1', 'linking');
      final link = await q.claimStep(
        'i1',
        identity: step,
        from: 'linking',
        now: r.clock,
        body: CreateBody.fail,
      );
      await resurrect('i1', 'waiting_asset');
      final asset = await q.claimAlbumStep('i1', identity: album, now: r.clock);
      await resurrect('i1', 'adding_to_album', assetId: 'a');
      final add = await q.claimAlbumStep('i1', identity: album, now: r.clock);

      expect(upload.kind, SendClaimKind.stale);
      expect(link.kind, SendClaimKind.stale);
      expect(asset.kind, SendClaimKind.stale);
      expect(add.kind, SendClaimKind.stale);
    });

    test('the_album_add_claim_is_refused_too', () async {
      await captureIdentities();
      await cancel();
      await resurrect('i1', 'adding_to_album', assetId: 'a');
      final item = (await q.item('i1'))!;
      final owner = (await q.batch('b1'))!;

      final claim = await q.claimAlbumAdd(
        'i1',
        identity: album,
        consent: AlbumConsent.of(owner),
        at: AlbumSnapshot.of(item),
        assetId: 'a',
        now: r.clock,
      );

      expect(claim.kind, SendClaimKind.stale);
    });

    test('the_gate_says_cancelled_but_the_session_still_comes_first', () async {
      await cancel();

      expect(await q.sendBlockFor('b1'), 'cancelled');
      // Whether a request may go out under this session is asked of the
      // session: another account's session is never made allowed by a cancel.
      r.now = SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: grace,
        household: 'h1',
      );
      expect(await q.sendBlockFor('b1'), 'account_mismatch');
      r.now = const SendConditions(
        network: NetworkState(link: NetworkLink.wifi),
        session: ada,
        household: 'h2',
      );
      expect(await q.sendBlockFor('b1'), 'household_mismatch');
    });
  });

  group('a cancelled batch refuses every other write', () {
    test('restage_and_the_key_draws_are_refused_and_write_nothing', () async {
      await cancel();
      await resurrect('i1', 'held', reason: 'unconfirmed');
      final item = await raw('i1');
      final owner = await rawBatch();
      final calls = <String, Future<Object?> Function()>{
        'restage': () => q.restage('i1', size: 3),
        'recordHash': () => q.recordHash('i1', blake3: otherHash, size: 1),
        'renameKeyFor': () => q.renameKeyFor('i1'),
        'replaceAddKey': () => q.replaceAddKey('i1'),
        'replaceCreateKey': () => q.replaceCreateKey(
          'i1',
          body: CreateBody.fail,
          reason: CreateKeyReplacement.userRetry,
        ),
        'retryUnconfirmed': () => q.retryUnconfirmed('i1'),
        'changeAlbum': () => q.changeAlbum('b1', albumId: 'other'),
        'chooseAlbum': () =>
            q.chooseAlbum('b1', albumId: 'other', role: 'owner'),
        'acknowledgeAudience': () => q.acknowledgeAudience(
          'b1',
          albumId: 'album-1',
          role: 'owner',
          shared: false,
          now: t0,
        ),
        'addItem': () => r.addItem('i9', 'b1', 'uploading', n: 9),
      };
      for (final e in calls.entries) {
        await expectLater(
          e.value(),
          throwsA(isA<ImportBatchCancelled>()),
          reason: e.key,
        );
      }
      expect(await raw('i1'), item);
      expect(await rawBatch(), owner);
      expect(await q.item('i9'), isNull);
    });

    test('retry_hold_cellular_and_the_sweeps_change_nothing', () async {
      await cancel();
      await resurrect('i1', 'held', reason: 'x');
      await q.database.customStatement(
        'UPDATE import_batch SET confirmed_at = 1',
      );
      final item = await raw('i1');
      final owner = await rawBatch();

      expect(await q.retryPart('i1', now: t0), isFalse);
      expect(
        await q.holdBatch('b1', reason: 'x', now: t0),
        isFalse,
        reason: 'a cancelled batch is never held',
      );
      expect(await q.allowCellular('b1', allowed: true), isFalse);
      expect(
        await q.useLandingFolder('b1', folderId: 'f', verifiedAt: t0),
        false,
      );
      await resurrect('i1', 'uploading', reason: 'sign_in_required');
      expect(await q.holdUnfinished(DateTime.utc(2100)), 0);
      expect(await q.resumeAfterSignIn(), 0);

      expect((await raw('i1'))['state'], 'uploading');
      expect((await raw('i1'))['reason'], 'sign_in_required');
      expect(await rawBatch(), owner);
      expect(item['id'], 'i1');
    });

    test('a_group_rename_is_dropped_for_a_cancelled_batch', () async {
      await q.addItem(
        id: 'g-still',
        batchId: 'b1',
        part: 'still',
        stagedName: 'g-still.bin',
        displayName: 'IMG_1.HEIC',
        mediaType: 'image/heic',
        size: 1,
        groupId: 'grp',
      );
      await q.addItem(
        id: 'g-motion',
        batchId: 'b1',
        part: 'motion',
        stagedName: 'g-motion.bin',
        displayName: 'IMG_1.MOV',
        mediaType: 'video/quicktime',
        size: 1,
        groupId: 'grp',
      );
      final snapshot = (await q.groupNameSnapshot('b1', 'grp'))!;
      await cancel();
      await resurrect('g-still', 'staged');
      await resurrect('g-motion', 'staged');

      final committed = await q.commitGroupNames(snapshot, {
        'g-still': 'IMG_1 (1).HEIC',
        'g-motion': 'IMG_1 (1).MOV',
      });

      expect(committed, isFalse);
      expect((await raw('g-still'))['display_name'], 'IMG_1.HEIC');
      expect((await raw('g-motion'))['display_name'], 'IMG_1.MOV');
    });

    test(
      'upload_state_is_neither_saved_nor_cleared_for_a_cancelled_item',
      () async {
        final createKey = (await q.item('i1'))!.createKey;
        await cancel();
        await resurrect('i1', 'uploading');

        await expectLater(
          q.saveUploadState(
            createKey,
            blake3: Rig.hashOf(1),
            size: (await q.item('i1'))!.size,
            key: 'late-key',
            path: '/api/v1/uploads/late',
          ),
          throwsA(isA<ImportUploadStateMismatch>()),
        );
        expect((await raw('i1'))['upload_key'], isNull);
        expect((await raw('i1'))['upload_path'], isNull);

        await resurrect(
          'i1',
          'uploading',
          uploadKey: 'kept',
          uploadPath: '/api/v1/uploads/kept',
        );
        await q.clearUploadState(createKey);
        expect((await raw('i1'))['upload_key'], 'kept');
      },
    );

    test('the_keys_of_a_changed_parent_are_not_replaced', () async {
      await captureIdentities();
      await cancel();
      await resurrect('i1', 'linking', createParent: 'old');
      final before = await raw('i1');

      final identity = await q.replaceKeysForParent(
        'i1',
        identity: step,
        oldParent: 'old',
      );

      expect(identity, isNull);
      expect(await raw('i1'), before);
    });
  });

  group('a batch that is gone answers stale, not an error', () {
    test('every_write_of_a_deleted_item_is_stale', () async {
      await captureIdentities();
      await q.database.customStatement('DELETE FROM import_item');
      await q.database.customStatement('DELETE FROM import_batch');

      for (final w in writes) {
        expect(
          await w.call('i1'),
          anyOf(PlanWrite.stale, UploadSend.stale),
          reason: w.name,
        );
      }
      expect(
        (await q.claimStep(
          'i1',
          identity: step,
          from: 'uploading',
          now: r.clock,
        )).kind,
        SendClaimKind.stale,
      );
      expect(
        (await q.claimAlbumStep('i1', identity: album, now: r.clock)).kind,
        SendClaimKind.stale,
      );
      expect(
        await q.replaceKeysForParent('i1', identity: step, oldParent: 'o'),
        isNull,
      );
    });
  });

  group('the cancel stays final', () {
    test('after_a_restart_every_guard_still_holds', () async {
      final dir = Directory.systemTemp.createTempSync('stube-terminal-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      await r.dispose();
      r = await Rig.open(executor: NativeDatabase(file), restartOf: r);
      await r.shareBatch('b1', album: 'album-1', stageFiles: false);
      await r.addItem('i1', 'b1', 'uploading');
      await captureIdentities();
      final createKey = (await q.item('i1'))!.createKey;
      await cancel();
      final old = r;
      await old.queue.close();

      r = await Rig.open(executor: NativeDatabase(file), restartOf: old);

      expect((await q.batch('b1'))!.state, 'cancelled');
      expect(await q.sendBlockFor('b1'), 'cancelled');
      await expectLater(
        q.restage('i1', size: 1),
        throwsA(isA<ImportBatchCancelled>()),
      );
      expect(await q.retryPart('i1', now: t0), isFalse);
      await expectLater(
        q.saveUploadState(
          createKey,
          blake3: Rig.hashOf(1),
          size: (await q.item('i1'))!.size,
          key: 'late',
        ),
        throwsA(isA<ImportUploadStateMismatch>()),
      );
      expect(
        await q.recordPlannedHash(
          'i1',
          ifCreateKey: createKey,
          blake3: otherHash,
          size: 1,
        ),
        PlanWrite.stale,
      );
      expect((await r.uploader.upload('i1')).step, UploadStep.notDue);
      expect((await raw('i1'))['state'], 'cancelled');
    });
  });

  group('the real SDK', () {
    bool creation(Seen s) => s.method == 'POST' && s.path.endsWith('/uploads');

    test('a_create_answering_after_the_cancel_stores_nothing', () async {
      final server = MiniUploadServer();
      final sources = BytesSources({'i1.bin': bytesOf(1)});
      final release = server.hold(creation);
      final pending = realUploader(
        q,
        server,
        sources,
        now: () => r.clock,
      ).upload('i1');
      await server.held!.future;

      // The cancel does not reach the uploader: only the queue knows.
      await cancel();
      release();
      final outcome = await pending;

      expect(outcome.step, isNot(UploadStep.uploaded));
      final item = await raw('i1');
      expect(item['state'], 'cancelled');
      expect(
        item['upload_key'],
        isNull,
        reason: 'the late save stored nothing',
      );
      expect(item['upload_path'], isNull);
      expect(server.seen.where((s) => s.method == 'PATCH'), isEmpty);
    });

    test('a_hash_held_back_and_a_cancel_records_no_hash', () async {
      r.plannerSource.files['p1.bin'] = bytesOf(5);
      await q.addItem(
        id: 'p1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'p1.bin',
        displayName: 'IMG_p1.jpg',
        mediaType: 'image/jpeg',
        size: bytesOf(5).length,
      );
      final gate = Completer<void>();
      r.plannerSource.gates[1] = gate;
      final pending = r.planner.plan('b1');
      for (var i = 0; i < 400 && r.plannerSource.opened.isEmpty; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(r.plannerSource.opened, ['p1.bin'], reason: 'the read is held');

      await cancel();
      gate.complete();
      await pending;

      final item = await raw('p1');
      expect(item['blake3'], isNull, reason: 'the hash was not recorded');
      expect(item['state'], 'cancelled');
      expect(r.plannerServer.lookups, isEmpty);
      expect(r.plannerServer.checks, isEmpty);
    });

    group('restage and retry meet a held call and a cancel', () {
      Future<void> stageForPlanner(String id, List<int> bytes) async {
        r.plannerSource.files['$id.bin'] = bytes;
        await q.addItem(
          id: id,
          batchId: 'b1',
          part: 'single',
          stagedName: '$id.bin',
          displayName: 'IMG_$id.jpg',
          mediaType: 'image/jpeg',
          size: bytes.length,
        );
      }

      Future<void> readHeld() async {
        for (var i = 0; i < 400 && r.plannerSource.opened.isEmpty; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
        expect(r.plannerSource.opened, isNotEmpty, reason: 'the read is held');
      }

      test(
        'a_restage_after_the_cancel_is_refused_while_the_create_is_held',
        () async {
          final server = MiniUploadServer();
          final sources = BytesSources({'i1.bin': bytesOf(1)});
          final release = server.hold(creation);
          final pending = realUploader(
            q,
            server,
            sources,
            now: () => r.clock,
          ).upload('i1');
          await server.held!.future;
          await cancel();
          final afterCancel = await raw('i1');

          // The person's retry arrives after the cancel, while the create is held.
          await expectLater(
            q.restage('i1', size: 1),
            throwsA(isA<ImportBatchCancelled>()),
          );
          expect(await q.retryPart('i1', now: t0), isFalse);
          release();
          final outcome = await pending;

          expect(outcome.step, isNot(UploadStep.uploaded));
          expect(await raw('i1'), afterCancel, reason: 'nothing written after');
          expect(server.seen.where((s) => s.method == 'PATCH'), isEmpty);
        },
      );

      test(
        'a_restage_before_the_cancel_leaves_nothing_for_the_late_save',
        () async {
          final server = MiniUploadServer();
          final sources = BytesSources({'i1.bin': bytesOf(1)});
          final release = server.hold(creation);
          final pending = realUploader(
            q,
            server,
            sources,
            now: () => r.clock,
          ).upload('i1');
          await server.held!.future;

          await q.restage('i1', size: 1);
          await cancel();
          final afterCancel = await raw('i1');
          release();
          final outcome = await pending;

          expect(outcome.step, isNot(UploadStep.uploaded));
          expect(
            await raw('i1'),
            afterCancel,
            reason: 'the late save wrote nothing',
          );
          expect(afterCancel['state'], 'cancelled');
          expect(afterCancel['upload_key'], isNull);
          expect(afterCancel['blake3'], isNull);
          expect(server.seen.where((s) => s.method == 'PATCH'), isEmpty);
        },
      );

      test(
        'a_restage_after_the_cancel_is_refused_while_a_hash_is_held',
        () async {
          await stageForPlanner('p1', bytesOf(5));
          final gate = Completer<void>();
          r.plannerSource.gates[1] = gate;
          final pending = r.planner.plan('b1');
          await readHeld();
          await cancel();
          final afterCancel = await raw('p1');

          await expectLater(
            q.restage('p1', size: 5),
            throwsA(isA<ImportBatchCancelled>()),
          );
          expect(await q.retryPart('p1', now: t0), isFalse);
          gate.complete();
          await pending;

          expect(await raw('p1'), afterCancel, reason: 'nothing written after');
          expect(afterCancel['blake3'], isNull);
          expect(r.plannerServer.lookups, isEmpty);
          expect(r.plannerServer.checks, isEmpty);
        },
      );

      test('a_restage_before_the_cancel_discards_the_held_hash', () async {
        await stageForPlanner('p1', bytesOf(5));
        final gate = Completer<void>();
        r.plannerSource.gates[1] = gate;
        final pending = r.planner.plan('b1');
        await readHeld();

        await q.restage('p1', size: 5);
        await cancel();
        final afterCancel = await raw('p1');
        gate.complete();
        await pending;

        expect(await raw('p1'), afterCancel);
        expect(afterCancel['state'], 'cancelled');
        expect(afterCancel['blake3'], isNull);
        expect(r.plannerServer.lookups, isEmpty);
      });
    });
  });
}

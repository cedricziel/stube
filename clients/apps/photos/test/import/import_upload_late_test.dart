import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_upload_state_store.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:stube_core/upload.dart';

import 'planner_support.dart';
import 'real_upload_support.dart';
import 'support.dart';

// The real SDK uploader against a synthetic server, with its answers held back
// while the item is restaged or its queue handle is replaced.
void main() {
  late Directory dir;
  late File file;
  late MiniUploadServer server;
  late BytesSources sources;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final bytes = bytesOf(90, length: 10);
  final hash = blake3Of(bytes);
  final others = <ImportQueue>[];

  Future<ImportQueue> open({String prefix = 'k'}) async {
    var n = 0;
    final q = await openQueue(
      executor: NativeDatabase(file),
      newKey: () => '$prefix${n++}',
    );
    others.add(q);
    return q;
  }

  Future<void> seed(ImportQueue q) async {
    await batch(q);
    await q.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: 'stube:files:folder:landing',
      name: 'Shared to Stube',
      now: t0,
    );
    await q.useLandingFolder(
      'b1',
      folderId: 'stube:files:folder:landing',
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
      state: 'uploading',
    );
  }

  // What a second process (or the replacement's own uploader) does after the
  // item was restaged with the same bytes: new keys, its own saved upload.
  Future<String> replaceWithSameBytes(ImportQueue q) async {
    await q.restage('i1', size: bytes.length);
    await q.recordHash('i1', blake3: hash, size: bytes.length);
    final key = (await q.item('i1'))!.createKey;
    await q.decide('i1', ifCreateKey: key, state: 'uploading');
    return key;
  }

  Future<void> saveReplacementState(ImportQueue q, String createKey) =>
      ImportUploadStateStore(q).save(
        createKey,
        UploadState(
          blake3: hash,
          size: bytes.length,
          idempotencyKey: 'replacement-key',
          uploadPath: '/api/v1/uploads/replacement',
        ),
      );

  // The process dies after the first append: the cancel stands in for the kill,
  // the saved key and path stay.
  Future<void> killAfterFirstAppend(ImportQueue q) async {
    final release = server.hold((r) => r.method == 'PATCH');
    final cancel = Completer<void>();
    final pending = realUploader(
      q,
      server,
      sources,
      now: () => clock,
    ).upload('i1', cancel: cancel.future);
    await server.held!.future;
    cancel.complete();
    release();
    expect((await pending).step, UploadStep.cancelled);
    expect((await q.item('i1'))!.uploadPath, isNotNull);
  }

  setUp(() {
    clock = DateTime.utc(2026, 4, 1, 12);
    dir = Directory.systemTemp.createTempSync('upload_late');
    file = File('${dir.path}/queue.db');
    server = MiniUploadServer();
    sources = BytesSources({'i1.bin': bytes});
  });
  tearDown(() async {
    for (final q in others) {
      await q.close();
    }
    others.clear();
    dir.deleteSync(recursive: true);
  });

  bool completingPatch(Seen r) =>
      r.method == 'PATCH' && r.headers['upload-complete'] == '?1';
  bool creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

  group('a late callback of the real uploader', () {
    test('a_late_clear_never_wipes_the_replacements_resume_state', () async {
      final first = await open();
      await seed(first);
      final second = await open(prefix: 'r');
      final release = server.hold(completingPatch);
      final pending = realUploader(
        first,
        server,
        sources,
        now: () => clock,
      ).upload('i1');
      await server.held!.future;

      final replacement = await replaceWithSameBytes(second);
      await saveReplacementState(second, replacement);
      release();
      final outcome = await pending;

      expect(outcome.step, UploadStep.stale);
      final r = (await second.item('i1'))!;
      expect(r.uploadKey, 'replacement-key', reason: 'not cleared');
      expect(r.uploadPath, '/api/v1/uploads/replacement');
      expect(r.state, 'uploading', reason: 'not recorded as uploaded');
      expect(r.createKey, replacement);
    });

    test('a_late_save_never_overwrites_the_replacements_state', () async {
      final first = await open();
      await seed(first);
      final second = await open(prefix: 'r');
      final release = server.hold(creation);
      final pending = realUploader(
        first,
        server,
        sources,
        now: () => clock,
      ).upload('i1');
      await server.held!.future;

      final replacement = await replaceWithSameBytes(second);
      await saveReplacementState(second, replacement);
      release();
      final outcome = await pending;

      expect(outcome.step, UploadStep.stale);
      final r = (await second.item('i1'))!;
      expect(r.uploadKey, 'replacement-key');
      expect(r.uploadPath, '/api/v1/uploads/replacement');
      expect(r.state, 'uploading');
    });

    test('a_late_load_after_a_restage_finds_nothing', () async {
      final q = await open();
      await seed(q);
      final old = (await q.item('i1'))!.createKey;
      final store = ImportUploadStateStore(q);
      await store.save(
        old,
        UploadState(blake3: hash, size: bytes.length, idempotencyKey: 'old'),
      );
      final replacement = await replaceWithSameBytes(q);
      await saveReplacementState(q, replacement);

      expect(await store.load(old), isNull, reason: 'not the replacement');
      expect(
        (await store.load(replacement))?.idempotencyKey,
        'replacement-key',
      );
    });

    test('the_replacement_starts_its_own_upload', () async {
      final q = await open();
      await seed(q);
      await killAfterFirstAppend(q);

      await replaceWithSameBytes(q);
      final next = await realUploader(
        q,
        server,
        sources,
        now: () => clock,
      ).upload('i1');

      expect(next.step, UploadStep.uploaded);
      expect(server.uploadCount, 2, reason: 'its own upload, not the old one');
      expect(server.creationKeys.toSet(), hasLength(2));
      expect((await q.item('i1'))!.state, 'linking');
    });

    test('a_restart_resumes_the_same_upload', () async {
      final first = await open();
      await seed(first);
      await killAfterFirstAppend(first);
      await first.close();
      others.remove(first);

      final second = await open(prefix: 'r');
      clock = clock.add(const Duration(minutes: 1));
      final resumed = await realUploader(
        second,
        server,
        sources,
        now: () => clock,
      ).upload('i1');

      expect(resumed.step, UploadStep.uploaded);
      expect(server.uploadCount, 1, reason: 'the same server upload');
      expect((await second.item('i1'))!.state, 'linking');
    });
  });

  group('nothing is read before the claim, and a cancel is truthful', () {
    test('a_held_batch_opens_no_source_and_makes_no_request', () async {
      final q = await open();
      await seed(q);
      await q.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await realUploader(
        q,
        server,
        sources,
        now: () => clock,
      ).upload('i1');

      expect(outcome.step, UploadStep.blocked);
      expect(sources.made, 0);
      expect(server.seen, isEmpty);
    });

    test('a_parked_item_opens_no_source_and_makes_no_request', () async {
      final q = await open();
      await seed(q);
      await q.parkStep(
        'i1',
        identity: await q.identity('i1'),
        step: 'uploading',
        reason: 'rate_limited',
        retryAt: clock.add(const Duration(minutes: 5)),
      );

      final outcome = await realUploader(
        q,
        server,
        sources,
        now: () => clock,
      ).upload('i1');

      expect(outcome.step, UploadStep.waiting);
      expect(sources.made, 0);
      expect(server.seen, isEmpty);
    });

    test('a_reply_after_a_cancel_is_discarded_and_found_again', () async {
      final q = await open();
      await seed(q);
      final release = server.hold(completingPatch);
      final cancel = Completer<void>();
      final pending = realUploader(
        q,
        server,
        sources,
        now: () => clock,
      ).upload('i1', cancel: cancel.future);
      await server.held!.future;

      cancel.complete();
      release();
      final outcome = await pending;

      expect(outcome.step, UploadStep.cancelled);
      final r = (await q.item('i1'))!;
      expect(r.state, 'uploading', reason: 'nothing written for a late reply');
      expect(r.attempts, 0);
      expect(r.reason, isNull);

      // The bytes did reach the server: the next run finds them.
      final next = await realUploader(
        q,
        server,
        sources,
        now: () => clock,
      ).upload('i1');
      expect(next.step, UploadStep.alreadyPresent);
      expect((await q.item('i1'))!.state, 'linking');
    });
  });
}

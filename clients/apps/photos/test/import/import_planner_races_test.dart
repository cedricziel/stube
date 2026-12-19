import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';

import 'planner_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeServer server;
  late FakeSource source;
  late ImportPlanner planner;

  setUp(() async {
    queue = await openQueue();
    server = FakeServer();
    source = FakeSource();
    planner = ImportPlanner(
      queue: queue,
      source: source,
      library: server,
      blobs: server,
    );
    await batch(queue);
  });
  tearDown(() => queue.close());

  Future<void> stage(String id, List<int> bytes) async {
    source.files['$id.bin'] = bytes;
    await queue.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  // Waits (bounded) until [condition] holds: a request is in flight, a read is
  // waiting at its gate.
  Future<void> until(bool Function() condition) async {
    for (var i = 0; i < 400 && !condition(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(condition(), isTrue, reason: 'never reached');
  }

  // Hashes recorded without deciding: what an earlier run leaves behind.
  Future<void> cache(String id, List<int> bytes) =>
      queue.recordHash(id, blake3: blake3Of(bytes), size: bytes.length);

  group('cancel is honoured at every boundary', () {
    test('a_pre_cancelled_run_over_cached_hashes_sends_nothing', () async {
      final a = bytesOf(1), b = bytesOf(2);
      await stage('a', a);
      await stage('b', b);
      await cache('a', a);
      await cache('b', b);
      final cancel = ImportCancel()..cancel();

      final report = await planner.plan('b1', cancel: cancel);

      expect(report.cancelled, isTrue);
      expect(report.decisions, isEmpty);
      expect(report.undecided, 2);
      expect(report.stale, 0);
      expect(server.lookups, isEmpty);
      expect(server.checks, isEmpty);
      expect((await row('a')).state, 'staged');
      expect(source.opened, isEmpty);
    });

    test('a_pre_cancelled_run_writes_no_duplicate_verdict', () async {
      final same = bytesOf(30);
      await stage('a', same);
      await stage('b', same);
      await cache('a', same);
      await cache('b', same);

      final report = await planner.plan('b1', cancel: ImportCancel()..cancel());

      expect(report.decisions, isEmpty);
      expect((await row('b')).state, 'staged');
    });

    test(
      'cancel_after_the_last_read_and_before_the_hash_is_recorded',
      () async {
        await stage('a', bytesOf(31));
        final cancel = ImportCancel();
        source.onClose = cancel.cancel;

        final report = await planner.plan('b1', cancel: cancel);

        expect(report.cancelled, isTrue);
        expect(report.undecided, 1);
        expect((await row('a')).blake3, isNull);
        expect(server.lookups, isEmpty);
      },
    );

    test(
      'cancel_arriving_exactly_at_eof_records_and_decides_nothing',
      () async {
        await stage('a', bytesOf(3));
        final cancel = ImportCancel();
        source.onEof = cancel.cancel;

        final report = await planner.plan('b1', cancel: cancel);

        expect(report.cancelled, isTrue);
        expect(report.undecided, 1);
        expect((await row('a')).blake3, isNull);
        expect((await row('a')).state, 'staged');
        expect(server.lookups, isEmpty);
      },
    );

    test('cancel_while_the_lookup_response_is_held_sends_no_blob_check_and_writes_nothing', () async {
      final a = bytesOf(4), b = bytesOf(5);
      await stage('a', a);
      await stage('b', b);
      server.library[blake3Of(a)] = 'stube:photos:asset:1';
      server.lookupGate = Completer<void>();
      final cancel = ImportCancel();

      final run = planner.plan('b1', cancel: cancel);
      await until(() => server.lookups.isNotEmpty);
      cancel.cancel();
      server.lookupGate!.complete();
      final report = await run;

      expect(report.cancelled, isTrue);
      expect(report.decisions, isEmpty);
      expect(report.undecided, 2);
      expect(server.checks, isEmpty);
      for (final id in ['a', 'b']) {
        final r = await row(id);
        expect(['staged', 'hashing'], contains(r.state));
        expect(r.assetId, isNull);
      }
    });

    test('cancel_while_the_blob_check_is_held_writes_nothing_more', () async {
      final a = bytesOf(6), b = bytesOf(7), c = bytesOf(8);
      await stage('a', a);
      await stage('b', b);
      await stage('c', c);
      server.library[blake3Of(a)] = 'stube:photos:asset:2';
      server.blobs.add(blake3Of(b));
      server.checkGate = Completer<void>();
      final cancel = ImportCancel();

      final run = planner.plan('b1', cancel: cancel);
      await until(() => server.checks.isNotEmpty);
      cancel.cancel();
      server.checkGate!.complete();
      final report = await run;

      // The library hit was written before the cancel arrived and is reported;
      // nothing the held check answered is written.
      expect(report.cancelled, isTrue);
      expect(report.decisions, {'a': PlanDecision.inLibrary});
      expect(report.undecided, 2);
      expect((await row('a')).state, 'done');
      expect((await row('b')).state, isIn(['staged', 'hashing']));
      expect((await row('c')).state, isIn(['staged', 'hashing']));
    });

    test('a_cancelled_run_resumes_and_decides_everything_once', () async {
      final a = bytesOf(9), b = bytesOf(10);
      await stage('a', a);
      await stage('b', b);
      server.library[blake3Of(a)] = 'stube:photos:asset:3';
      server.lookupGate = Completer<void>();
      final cancel = ImportCancel();
      final first = planner.plan('b1', cancel: cancel);
      await until(() => server.lookups.isNotEmpty);
      cancel.cancel();
      server.lookupGate!.complete();
      await first;
      final readsAfterFirst = source.reads;

      final report = await planner.plan('b1');

      expect(report.cancelled, isFalse);
      expect(report.decisions, {
        'a': PlanDecision.inLibrary,
        'b': PlanDecision.upload,
      });
      expect(report.undecided, 0);
      // Hashes the first run recorded are not read again.
      expect(source.reads, readsAfterFirst);
      expect((await row('a')).state, 'done');
      expect((await row('b')).state, 'uploading');
    });
  });

  group('work for a replaced item is discarded', () {
    // The same-size replacement of an item's staged bytes.
    Future<void> replace(String id, List<int> bytes) async {
      source.files['$id.bin'] = bytes;
      await queue.restage(id, size: bytes.length);
    }

    test(
      'restage_during_a_delayed_read_does_not_write_the_old_digest',
      () async {
        final old = bytesOf(11), fresh = bytesOf(12);
        await stage('a', old);
        source.gates[2] = Completer<void>();

        final run = planner.plan('b1');
        await until(() => source.reads == 1);
        await replace('a', fresh);
        source.gates[2]!.complete();
        final report = await run;

        expect(report.stale, 1);
        expect(report.undecided, 0);
        expect(report.decisions, isEmpty);
        expect((await row('a')).blake3, isNull);
        expect((await row('a')).state, 'staged');
        expect(server.lookups, isEmpty);

        // A fresh run plans the new content from scratch.
        final again = await planner.plan('b1');
        expect(again.decisions, {'a': PlanDecision.upload});
        expect((await row('a')).blake3, blake3Of(fresh));
      },
    );

    test(
      'late_library_hit_after_restage_does_not_mark_the_replacement_done',
      () async {
        final old = bytesOf(13), fresh = bytesOf(14);
        await stage('a', old);
        server.library[blake3Of(old)] = 'stube:photos:asset:4';
        server.lookupGate = Completer<void>();

        final run = planner.plan('b1');
        await until(() => server.lookups.isNotEmpty);
        await replace('a', fresh);
        server.lookupGate!.complete();
        final report = await run;

        expect(report.decisions, isEmpty);
        expect(report.stale, 1);
        expect(report.undecided, 0);
        final a = await row('a');
        expect(a.state, 'staged');
        expect(a.assetId, isNull);
        expect(a.blake3, isNull);

        server.lookupGate = null;
        final again = await planner.plan('b1');
        expect(again.decisions, {'a': PlanDecision.upload});
      },
    );

    test(
      'late_blob_answer_after_restage_does_not_decide_the_replacement',
      () async {
        final old = bytesOf(15), fresh = bytesOf(16);
        await stage('a', old);
        server.blobs.add(blake3Of(old));
        server.checkGate = Completer<void>();

        final run = planner.plan('b1');
        await until(() => server.checks.isNotEmpty);
        await replace('a', fresh);
        server.checkGate!.complete();
        final report = await run;

        expect(report.decisions, isEmpty);
        expect(report.stale, 1);
        expect(report.undecided, 0);
        expect((await row('a')).state, 'staged');
      },
    );

    test('a_duplicate_verdict_for_a_replaced_item_is_discarded_too', () async {
      final same = bytesOf(17);
      await stage('a', same);
      await stage('b', same);
      source.gates[4] = Completer<void>(); // b's first read

      final run = planner.plan('b1');
      await until(() => source.reads == 3);
      await replace('b', bytesOf(18));
      source.gates[4]!.complete();
      final report = await run;

      expect((await row('b')).state, 'staged');
      expect(report.decisions.containsKey('b'), isFalse);
      expect(report.stale, 1);
      expect(report.undecided, 0);
    });
  });

  group('the destination is the current one', () {
    test('an_album_chosen_during_the_lookup_is_used', () async {
      final a = bytesOf(19);
      await stage('a', a);
      server.library[blake3Of(a)] = 'stube:photos:asset:5';
      server.lookupGate = Completer<void>();

      final run = planner.plan('b1');
      await until(() => server.lookups.isNotEmpty);
      await queue.changeAlbum('b1', albumId: 'alb1', albumRole: 'owner');
      server.lookupGate!.complete();
      await run;

      expect((await row('a')).state, 'adding_to_album');
    });

    test('an_album_removed_during_the_lookup_is_not_added_to', () async {
      await queue.changeAlbum('b1', albumId: 'alb1', albumRole: 'owner');
      final a = bytesOf(20);
      await stage('a', a);
      server.library[blake3Of(a)] = 'stube:photos:asset:6';
      server.lookupGate = Completer<void>();

      final run = planner.plan('b1');
      await until(() => server.lookups.isNotEmpty);
      await queue.changeAlbum('b1', albumId: null);
      server.lookupGate!.complete();
      await run;

      expect((await row('a')).state, 'done');
    });
  });
}

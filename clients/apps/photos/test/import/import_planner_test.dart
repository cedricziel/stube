import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:stube_core/hashing.dart';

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
  });
  tearDown(() => queue.close());

  Future<void> stage(
    String id,
    List<int> bytes, {
    String part = 'single',
    String? groupId,
  }) async {
    source.files['$id.bin'] = bytes;
    await queue.addItem(
      id: id,
      batchId: 'b1',
      part: part,
      groupId: groupId,
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  group('exact copies only', () {
    setUp(() => batch(queue));

    test('same_bytes_twice_in_one_share_uploads_once', () async {
      final same = bytesOf(1);
      await stage('a', same);
      await stage('b', same);
      await stage('c', bytesOf(2));

      final report = await planner.plan('b1');

      expect(report.duplicatesLeftOut, 1);
      expect(report.decisions, {
        'a': PlanDecision.upload,
        'b': PlanDecision.duplicate,
        'c': PlanDecision.upload,
      });
      expect((await row('a')).state, 'uploading');
      expect((await row('b')).state, 'skipped');
      expect((await row('b')).reason, 'duplicate');
      expect((await row('c')).state, 'uploading');
      // The twin is neither looked up nor checked.
      expect(server.lookups, hasLength(1));
      expect(
        server.lookups.single,
        unorderedEquals([blake3Of(same), blake3Of(bytesOf(2))]),
      );
    });

    test('library_hit_skips_upload_and_link', () async {
      final bytes = bytesOf(3);
      server.library[blake3Of(bytes)] = 'stube:photos:asset:1';
      await stage('a', bytes);

      final report = await planner.plan('b1');

      expect(report.decisions['a'], PlanDecision.inLibrary);
      final a = await row('a');
      expect(a.state, 'done');
      expect(a.assetId, 'stube:photos:asset:1');
      expect(a.reason, 'in_library');
      expect(a.fileId, isNull);
      expect(server.checks, isEmpty);
    });

    test('library_hit_adds_existing_asset_to_the_chosen_album', () async {
      await queue.changeAlbum('b1', albumId: 'alb1', albumRole: 'owner');
      final bytes = bytesOf(4);
      server.library[blake3Of(bytes)] = 'stube:photos:asset:2';
      await stage('a', bytes);

      await planner.plan('b1');

      final a = await row('a');
      expect(a.state, 'adding_to_album');
      expect(a.assetId, 'stube:photos:asset:2');
      expect(a.albumAdded, isFalse);
    });

    test('blob_present_not_in_library_links_without_bytes', () async {
      final bytes = bytesOf(5);
      server.blobs.add(blake3Of(bytes));
      await stage('a', bytes);

      final report = await planner.plan('b1');

      expect(report.decisions['a'], PlanDecision.linkFromClaim);
      final a = await row('a');
      expect(a.state, 'linking');
      expect(a.reason, 'blob_present');
      expect(a.assetId, isNull);
      expect(server.checks.single, [blake3Of(bytes)]);
    });

    test('trashed_or_hidden_copy_is_imported_as_a_new_file', () async {
      // The lookup leaves a trashed or hidden asset out, so the hash is not in
      // `library`; the household still stores the blob and the caller may
      // claim it. The photo comes in as a new file, not as a lost duplicate.
      final bytes = bytesOf(6);
      server.blobs.add(blake3Of(bytes));
      await queue.changeAlbum('b1', albumId: 'alb1', albumRole: 'owner');
      await stage('a', bytes);

      await planner.plan('b1');

      final a = await row('a');
      expect(a.state, 'linking');
      expect(a.state, isNot('done'));
      expect(a.assetId, isNull);
    });

    test('similar_but_different_photo_is_imported', () async {
      final original = bytesOf(7);
      final similar = [...original]..[10] ^= 1;
      server.library[blake3Of(original)] = 'stube:photos:asset:3';
      server.blobs.add(blake3Of(original));
      await stage('a', similar);

      final report = await planner.plan('b1');

      expect(report.decisions['a'], PlanDecision.upload);
      expect((await row('a')).state, 'uploading');
      expect(await row('a'), isA<ImportItemRow>());
    });

    test('lookup_without_photos_read_pauses_with_access_reason', () async {
      server.lookupForbidden = true;
      await stage('a', bytesOf(8));
      await stage('b', bytesOf(9));

      final report = await planner.plan('b1');

      expect(report.pausedFor, 'access');
      for (final id in ['a', 'b']) {
        final r = await row(id);
        expect(r.state, 'held');
        expect(r.reason, 'access');
      }
      expect(server.checks, isEmpty);
      expect(report.decisions.values, everyElement(PlanDecision.held));
    });

    test('a_forbidden_blob_check_pauses_the_same_way', () async {
      server.checkForbidden = true;
      await stage('a', bytesOf(10));

      final report = await planner.plan('b1');

      expect(report.pausedFor, 'access');
      expect((await row('a')).state, 'held');
    });

    test('live_photo_part_already_in_library_imports_only_the_other', () async {
      final still = bytesOf(11);
      final motion = bytesOf(12);
      server.library[blake3Of(motion)] = 'stube:photos:asset:4';
      await stage('s', still, part: 'still', groupId: 'g1');
      await stage('m', motion, part: 'motion', groupId: 'g1');

      final report = await planner.plan('b1');

      expect(report.decisions, {
        's': PlanDecision.upload,
        'm': PlanDecision.inLibrary,
      });
      expect((await row('s')).state, 'uploading');
      expect((await row('m')).state, 'done');
    });
  });

  group('a plan is made once', () {
    setUp(() => batch(queue));

    test('a_second_run_hashes_and_asks_nothing_again', () async {
      await stage('a', bytesOf(13));
      await stage('b', bytesOf(13));
      await planner.plan('b1');
      final reads = source.reads;
      final opened = source.opened.length;
      final lookups = server.lookups.length;

      final report = await planner.plan('b1');

      expect(report.decisions, isEmpty);
      expect(source.reads, reads);
      expect(source.opened, hasLength(opened));
      expect(server.lookups, hasLength(lookups));
      expect((await row('a')).state, 'uploading');
      expect((await row('b')).state, 'skipped');
    });

    test('twins_across_runs_are_still_one_upload', () async {
      final same = bytesOf(21);
      await stage('a', same);
      await planner.plan('b1');
      await stage('c', same);

      final report = await planner.plan('b1');

      expect(report.decisions, {'c': PlanDecision.duplicate});
      expect((await row('a')).state, 'uploading');
      expect((await row('c')).state, 'skipped');
    });

    test('only_hashes_the_library_missed_go_to_the_blob_check', () async {
      final hit = bytesOf(22);
      final miss = bytesOf(23);
      server.library[blake3Of(hit)] = 'stube:photos:asset:5';
      await stage('a', hit);
      await stage('b', miss);

      await planner.plan('b1');

      expect(server.checks.single, [blake3Of(miss)]);
    });

    test('a_decision_is_never_overwritten', () async {
      await stage('a', bytesOf(24));
      await planner.plan('b1');

      final key = (await row('a')).createKey;
      await queue.decide(
        'a',
        ifCreateKey: key,
        state: 'held',
        reason: 'access',
      );
      expect(
        await queue.decideInLibrary('a', ifCreateKey: key, assetId: 'x'),
        PlanWrite.alreadyDecided,
      );

      final a = await row('a');
      expect(a.state, 'uploading');
      expect(a.reason, isNull);
      expect(a.assetId, isNull);
    });

    test('the_hash_and_size_are_recorded_before_any_request', () async {
      final bytes = bytesOf(14, length: 100);
      await stage('a', bytes);
      late ImportItemRow during;
      server.lookupForbidden = false;
      final probe = _Probe(server, () async => during = await row('a'));
      planner = ImportPlanner(
        queue: queue,
        source: source,
        library: probe,
        blobs: server,
      );

      await planner.plan('b1');

      expect(during.blake3, blake3Of(bytes));
      expect(during.size, 100);
    });

    test('a_staged_file_that_changed_on_disk_holds_its_item', () async {
      await stage('a', bytesOf(15, length: 64));
      source.files['a.bin'] = bytesOf(15, length: 80);
      await stage('b', bytesOf(16));

      final report = await planner.plan('b1');

      expect(report.decisions['a'], PlanDecision.held);
      expect((await row('a')).state, 'held');
      expect((await row('a')).reason, 'content_changed');
      expect((await row('b')).state, 'uploading');
    });
  });

  group('hashing is responsive and cancellable', () {
    setUp(() => batch(queue));

    test('hashing_lets_a_scheduled_timer_run_between_pieces', () async {
      // Every read answers at once, the worst case for starving the event
      // loop. A timer scheduled before hashing must fire before the file ends.
      source = FakeSource(pieceSize: 8);
      planner = ImportPlanner(
        queue: queue,
        source: source,
        library: server,
        blobs: server,
      );
      await stage('a', bytesOf(17, length: 800));
      int? readsWhenTimerFired;
      Timer(Duration.zero, () => readsWhenTimerFired = source.reads);

      await planner.plan('b1');

      expect(source.reads, 100);
      expect(readsWhenTimerFired, isNotNull);
      expect(readsWhenTimerFired, lessThan(source.reads));
    });

    test('cancel_mid_file_stops_reads_and_hasher_updates_promptly', () async {
      source = FakeSource(pieceSize: 8);
      final updates = <int>[];
      planner = ImportPlanner(
        queue: queue,
        source: source,
        library: server,
        blobs: server,
        newHasher: () => CountingHasher(updates),
      );
      await stage('a', bytesOf(18, length: 800));
      await stage('b', bytesOf(19));
      final cancel = ImportCancel();
      source.onRead = (reads) {
        if (reads == 5) cancel.cancel();
      };

      final report = await planner.plan('b1', cancel: cancel);

      expect(report.cancelled, isTrue);
      expect(source.reads, 5);
      // The fifth piece was read after the person cancelled: it is not hashed.
      expect(updates, hasLength(4));
      expect(source.closed, 1);
      expect(source.opened, ['a.bin']);
      expect(server.lookups, isEmpty);
      // Nothing was decided; the item is back to staged and unhashed.
      expect((await row('a')).state, 'staged');
      expect((await row('a')).blake3, isNull);
      expect((await row('b')).state, 'staged');
    });

    test('cancel_between_pieces_stops_before_the_next_read', () async {
      source = FakeSource(pieceSize: 8);
      final cancel = ImportCancel();
      final updates = <int>[];
      planner = ImportPlanner(
        queue: queue,
        source: source,
        library: server,
        blobs: server,
        newHasher: () => _StopAfter(updates, 3, cancel),
      );
      await stage('a', bytesOf(25, length: 800));

      final report = await planner.plan('b1', cancel: cancel);

      expect(report.cancelled, isTrue);
      expect(updates, hasLength(3));
      expect(source.reads, 3);
    });

    test('a_hashed_item_is_not_read_again_after_a_cancelled_run', () async {
      await stage('a', bytesOf(26));
      await stage('b', bytesOf(27, length: 160));
      final cancel = ImportCancel();
      source.onRead = (reads) {
        // a is 64 bytes in pieces of 16: reads 1 to 4; b starts at read 5.
        if (reads == 6) cancel.cancel();
      };
      await planner.plan('b1', cancel: cancel);
      expect((await row('a')).blake3, blake3Of(bytesOf(26)));
      source.onRead = null;

      await planner.plan('b1');

      expect(source.opened.where((n) => n == 'a.bin'), hasLength(1));
      expect((await row('a')).state, 'uploading');
      expect((await row('b')).state, 'uploading');
    });

    test('a_cancelled_run_can_be_planned_again', () async {
      await stage('a', bytesOf(20, length: 200));
      final cancel = ImportCancel()..cancel();
      expect((await planner.plan('b1', cancel: cancel)).cancelled, isTrue);
      expect(source.reads, 0);

      final report = await planner.plan('b1');

      expect(report.cancelled, isFalse);
      expect((await row('a')).state, 'uploading');
    });
  });
}

/// A lookup that runs [before] first.
final class _Probe implements LibraryLookup {
  _Probe(this._inner, this._before);

  final LibraryLookup _inner;
  final Future<void> Function() _before;

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async {
    await _before();
    return _inner.lookup(blake3);
  }
}

/// A hasher that cancels the run after [after] updates.
final class _StopAfter implements Blake3Hasher {
  _StopAfter(this.counter, this.after, this.cancel);

  final List<int> counter;
  final int after;
  final ImportCancel cancel;
  final Blake3Hasher _inner = Blake3Hasher();

  @override
  void update(List<int> bytes) {
    counter.add(bytes.length);
    _inner.update(bytes);
    if (counter.length == after) cancel.cancel();
  }

  @override
  String finalizeHex() => _inner.finalizeHex();
}

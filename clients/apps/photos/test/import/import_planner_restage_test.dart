import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';

import 'planner_support.dart';
import 'support.dart';

/// Two items with the same bytes: one is left out as the twin of the other.
/// When the other is restaged, or changes while the twin is judged, the bytes
/// must still be covered by exactly one item that is not skipped.
void main() {
  late ImportQueue queue;
  late FakeServer server;
  late FakeSource source;
  late ImportPlanner planner;

  ImportPlanner plannerOn(ImportQueue q) =>
      ImportPlanner(queue: q, source: source, library: server, blobs: server);

  setUp(() async {
    queue = await openQueue();
    server = FakeServer();
    source = FakeSource();
    planner = plannerOn(queue);
    await batch(queue);
  });
  tearDown(() => queue.close());

  Future<void> stage(String id, List<int> bytes, {ImportQueue? into}) async {
    source.files['$id.bin'] = bytes;
    await (into ?? queue).addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
  }

  Future<void> replace(String id, List<int> bytes, {ImportQueue? on}) async {
    source.files['$id.bin'] = bytes;
    await (on ?? queue).restage(id, size: bytes.length);
  }

  Future<ImportItemRow> row(String id, {ImportQueue? of}) async =>
      (await (of ?? queue).item(id))!;

  Future<void> until(bool Function() condition) async {
    for (var i = 0; i < 400 && !condition(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(condition(), isTrue, reason: 'never reached');
  }

  // Every distinct content of [ids] is held by exactly one item that is not
  // skipped; no item is skipped without such a holder.
  Future<void> expectCovered(
    Map<String, List<int>> contents, {
    ImportQueue? of,
  }) async {
    final q = of ?? queue;
    final byHash = <String, List<ImportItemRow>>{};
    for (final entry in contents.entries) {
      final r = (await q.item(entry.key))!;
      byHash.putIfAbsent(blake3Of(entry.value), () => []).add(r);
    }
    for (final entry in byHash.entries) {
      final live = entry.value.where((r) => r.state != 'skipped').toList();
      expect(live, hasLength(1), reason: 'holders of ${entry.key}');
      expect(const {
        'uploading',
        'linking',
        'done',
        'adding_to_album',
      }, contains(live.single.state));
    }
  }

  group('a twin is not lost when its representative is restaged', () {
    test('restage_during_a_held_lookup_reopens_the_twin', () async {
      final x = bytesOf(40), y = bytesOf(41);
      await stage('a', x);
      await stage('b', x);
      server.lookupGate = Completer<void>();

      final run = planner.plan('b1');
      await until(() => server.lookups.isNotEmpty);
      expect((await row('b')).state, 'skipped');
      await replace('a', y);
      server.lookupGate!.complete();
      final first = await run;

      expect(first.stale, 1);
      final b = await row('b');
      expect(b.state, 'staged', reason: 'the twin of a gone item is reopened');
      expect(b.reason, isNull);
      expect(b.blake3, blake3Of(x), reason: 'its hash is kept');

      final opened = source.opened.length;
      final again = await planner.plan('b1');

      expect(again.decisions.keys, unorderedEquals(['a', 'b']));
      expect(source.opened.length, opened + 1, reason: 'only a is read again');
      await expectCovered({'a': y, 'b': x});
    });

    test('a_restage_while_the_twin_is_hashing_does_not_skip_it', () async {
      final x = bytesOf(42), y = bytesOf(43);
      await stage('a', x);
      await stage('b', x);
      await queue.recordHash('a', blake3: blake3Of(x), size: x.length);
      source.gates[1] = Completer<void>(); // b's first read

      final run = planner.plan('b1');
      await until(() => source.opened.length == 1);
      await replace('a', y);
      source.gates[1]!.complete();
      final first = await run;

      expect(first.stale, greaterThanOrEqualTo(1));
      expect((await row('b')).state, isNot('skipped'));
      expect((await row('b')).blake3, blake3Of(x));

      await planner.plan('b1');
      await expectCovered({'a': y, 'b': x});
    });

    test('three_identical_items_keep_one_representative_after_the_first_is_'
        'restaged', () async {
      final x = bytesOf(44), y = bytesOf(45);
      await stage('a', x);
      await stage('b', x);
      await stage('c', x);
      server.lookupGate = Completer<void>();

      final run = planner.plan('b1');
      await until(() => server.lookups.isNotEmpty);
      expect((await row('b')).state, 'skipped');
      expect((await row('c')).state, 'skipped');
      await replace('a', y);
      server.lookupGate!.complete();
      await run;
      server.lookupGate = null;

      await planner.plan('b1');

      await expectCovered({'a': y, 'b': x, 'c': x});
      expect((await row('b')).state, isNot('skipped'));
      expect((await row('c')).state, 'skipped');
      expect((await row('c')).reason, 'duplicate');
    });

    test('restaging_a_twin_leaves_the_others_skipped', () async {
      final x = bytesOf(46), y = bytesOf(47);
      await stage('a', x);
      await stage('b', x);
      await stage('c', x);
      await planner.plan('b1');
      expect((await row('b')).state, 'skipped');

      await replace('b', y);

      expect((await row('c')).state, 'skipped');
      expect((await row('a')).state, isNot('skipped'));
    });

    test('a_restage_that_leaves_no_holder_reopens_every_twin', () async {
      final x = bytesOf(48), y = bytesOf(49);
      await stage('a', x);
      await stage('b', x);
      await stage('c', x);
      await planner.plan('b1');

      await replace('a', y);

      for (final id in ['b', 'c']) {
        expect((await row(id)).state, 'staged', reason: id);
        expect((await row(id)).blake3, blake3Of(x));
      }
    });

    test('an_item_without_a_hash_reopens_nothing', () async {
      final x = bytesOf(50), y = bytesOf(51);
      await stage('a', x);
      await stage('b', x);
      await stage('c', y);
      await planner.plan('b1');
      await stage('d', y);
      await queue.decide(
        'd',
        ifCreateKey: (await row('d')).createKey,
        state: 'skipped',
        reason: 'duplicate',
      );
      await queue.restage('c', size: y.length);
      expect((await row('b')).state, 'skipped');
    });

    test('restart_after_a_restage_still_covers_both_contents', () async {
      final dir = Directory.systemTemp.createTempSync('restage-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await openQueue(executor: NativeDatabase(file));
      await batch(first);
      final x = bytesOf(52), y = bytesOf(53);
      await stage('a', x, into: first);
      await stage('b', x, into: first);
      server.lookupGate = Completer<void>();
      final run = plannerOn(first).plan('b1');
      await until(() => server.lookups.isNotEmpty);
      await replace('a', y, on: first);
      server.lookupGate!.complete();
      await run;
      await first.close();
      server.lookupGate = null;

      final second = await openQueue(executor: NativeDatabase(file));
      addTearDown(second.close);
      expect((await row('b', of: second)).state, isNot('skipped'));
      await plannerOn(second).plan('b1');

      await expectCovered({'a': y, 'b': x}, of: second);
    });

    test('a_settled_batch_rerun_writes_nothing', () async {
      final x = bytesOf(54), y = bytesOf(55);
      await stage('a', x);
      await stage('b', x);
      await stage('c', y);
      await planner.plan('b1');
      Future<int> changes() async =>
          (await queue.database
                  .customSelect('SELECT total_changes() AS c')
                  .getSingle())
              .read<int>('c');
      final before = await changes();
      final opened = source.opened.length;

      final again = await planner.plan('b1');

      expect(again.decisions, isEmpty);
      expect(await changes(), before);
      expect(source.opened.length, opened);
      expect(
        await Future.wait([
          for (final id in ['a', 'b', 'c']) row(id),
        ]),
        hasLength(3),
      );
    });
  });

  group('the restage and the reopening are one transaction', () {
    test('a_reopening_that_fails_rolls_the_restage_back', () async {
      final x = bytesOf(56), y = bytesOf(57);
      await stage('a', x);
      await stage('b', x);
      await planner.plan('b1');
      final before = await row('a');
      await queue.database.customStatement(
        'CREATE TRIGGER no_reopen BEFORE UPDATE ON import_item '
        "WHEN OLD.state = 'skipped' AND NEW.state = 'staged' "
        "BEGIN SELECT RAISE(ABORT, 'no reopening'); END",
      );

      await expectLater(queue.restage('a', size: y.length), throwsA(anything));

      final after = await row('a');
      expect(after.createKey, before.createKey);
      expect(after.blake3, before.blake3);
      expect((await row('b')).state, 'skipped');
    });
  });

  group('a duplicate verdict names its representative', () {
    late String aKey, bKey;
    late String hashX;

    Future<void> twins() async {
      final x = bytesOf(60);
      hashX = blake3Of(x);
      await stage('a', x);
      await stage('b', x);
      await queue.recordHash('a', blake3: hashX, size: x.length);
      await queue.recordHash('b', blake3: hashX, size: x.length);
      aKey = (await row('a')).createKey;
      bKey = (await row('b')).createKey;
    }

    Future<PlanWrite> judge({String? of, String? ofKey, String? hashOf}) =>
        queue.decideDuplicate(
          'b',
          ifCreateKey: bKey,
          blake3: hashOf ?? hashX,
          ofItem: of ?? 'a',
          ofCreateKey: ofKey ?? aKey,
        );

    test('a_representative_that_still_holds_the_bytes_is_accepted', () async {
      await twins();

      expect(await judge(), PlanWrite.applied);
      expect((await row('b')).state, 'skipped');
      expect((await row('b')).reason, 'duplicate');
    });

    test('a_restaged_representative_leaves_the_twin_undecided', () async {
      await twins();
      await queue.restage('a', size: 64);

      expect(await judge(), PlanWrite.stale);
      expect((await row('b')).state, isNot('skipped'));
    });

    test(
      'a_representative_restaged_to_the_same_bytes_is_another_one',
      () async {
        await twins();
        await queue.restage('a', size: 64);
        await queue.recordHash('a', blake3: hashX, size: 64);

        expect(await judge(), PlanWrite.stale);
      },
    );

    test('a_representative_with_other_bytes_is_refused', () async {
      await twins();
      await queue.restage('a', size: 64);
      final other = blake3Of(bytesOf(61));
      await queue.recordHash('a', blake3: other, size: 64);

      expect(await judge(ofKey: (await row('a')).createKey), PlanWrite.stale);
    });

    test('a_skipped_representative_is_refused', () async {
      await twins();
      await queue.decide(
        'a',
        ifCreateKey: aKey,
        state: 'skipped',
        reason: 'duplicate',
      );

      expect(await judge(), PlanWrite.stale);
    });

    test('a_representative_of_another_batch_or_none_is_refused', () async {
      await twins();
      await batch(queue, id: 'b2');
      await queue.addItem(
        id: 'z',
        batchId: 'b2',
        part: 'single',
        stagedName: 'z.bin',
        displayName: 'z.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await queue.recordHash('z', blake3: hashX, size: 64);

      expect(
        await judge(of: 'z', ofKey: (await row('z')).createKey),
        PlanWrite.stale,
      );
      expect(await queue.item('nobody'), isNull);
    });

    test('the_twin_itself_must_hold_the_judged_bytes', () async {
      await twins();

      expect(await judge(hashOf: blake3Of(bytesOf(62))), PlanWrite.stale);
    });
  });
}

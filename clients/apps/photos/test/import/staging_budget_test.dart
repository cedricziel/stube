import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  setUp(() => world = World());
  tearDown(() => world.dispose());

  Future<ShareStaged> share(
    StagingArea area,
    String id,
    List<IncomingItem> items,
  ) async => await area.stageShare(id, items) as ShareStaged;

  group('the budget counts the bytes actually written', () {
    test('dishonest_declared_sizes_are_judged_by_the_real_bytes', () async {
      final area = world.area(ada, bounds: const StagingBounds(maxBytes: 100));
      // Declared 10, really 50: accepted, and recorded at its real size.
      final first = await share(area, 'b1', [
        custom('a', () => bytesOf(50), size: 10),
        // Declared 10, really 60: the cap is passed while copying.
        custom('b', () => bytesOf(60, chunk: 20), size: 10),
        // A later honest item still fits.
        custom('c', () => bytesOf(20), size: 10),
      ]);
      expect(
        [for (final i in first.staged) '${i.id}:${i.size}'],
        ['a:50', 'c:20'],
      );
      expect(first.refused, {'b': StagingRefusal.cap});
      expect(await area.stagedBytes(), 70);
      final dir = (await area.batch('b1'))!.directory;
      expect(File('${dir.path}/b').existsSync(), isFalse);
      expect(File('${dir.path}/b.tmp').existsSync(), isFalse);

      // Declared far larger than the room: refused without reading it.
      var opened = 0;
      final big = await share(area, 'b2', [
        custom('d', () {
          opened++;
          return bytesOf(5);
        }, size: 500),
        // Declared larger than it is, but the room is there for the real size.
        custom('e', () => bytesOf(10), size: 25),
      ]);
      expect(opened, 0);
      expect(big.refused, {'d': StagingRefusal.cap});
      expect([for (final i in big.staged) '${i.id}:${i.size}'], ['e:10']);
    });

    test(
      'unknown_size_is_accepted_at_the_exact_boundary_and_refused_one_over',
      () async {
        const floor = 1000, room = 50;
        final area = world.area(
          ada,
          bounds: const StagingBounds(freeSpaceFloor: floor),
        );
        world.free = floor + room;
        // Free space is counted once, and the disk fills as items are staged.
        final result = await share(area, 'b1', [
          custom('over', () => bytesOf(room + 1, chunk: 10)),
          custom('small', () => bytesOf(10, chunk: 10)),
          custom('exact', () => bytesOf(room - 10, chunk: 10)),
          custom('none', () => bytesOf(1)),
        ]);
        expect([for (final i in result.staged) i.id], ['small', 'exact']);
        expect(result.refused, {
          'over': StagingRefusal.noSpace,
          'none': StagingRefusal.noSpace,
        });

        // The same boundary for the byte cap.
        final capped = world.area(
          grace,
          bounds: const StagingBounds(maxBytes: 50),
        );
        world.free = 100 * gib;
        final cap = await share(capped, 'b2', [
          custom('over', () => bytesOf(51)),
          custom('exact', () => bytesOf(50)),
        ]);
        expect(cap.refused, {'over': StagingRefusal.cap});
        expect([for (final i in cap.staged) i.id], ['exact']);
      },
    );

    test('a_refused_item_removes_only_its_own_partial_file', () async {
      final area = world.area(ada, bounds: const StagingBounds(maxBytes: 100));
      final kept = await share(area, 'b1', [custom('keep', () => bytesOf(40))]);
      expect(kept.staged, hasLength(1));
      await (await area.batch('b1'))!.confirm(householdId: 'h1');
      final result = await share(area, 'b2', [
        custom('big', () => bytesOf(90)),
        custom('ok', () => bytesOf(10)),
      ]);
      expect(result.refused, {'big': StagingRefusal.cap});
      expect(await area.stagedBytes(), 50);
      expect(
        File('${(await area.batch('b1'))!.directory.path}/keep').lengthSync(),
        40,
      );
    });

    test(
      'a_stream_that_fails_leaves_no_partial_file_and_no_budget_behind',
      () async {
        final area = world.area(
          ada,
          bounds: const StagingBounds(maxBytes: 100),
        );
        await expectLater(
          area.stageShare('b1', [
            custom('boom', () async* {
              yield List<int>.filled(60, 1);
              throw StateError('unreadable');
            }),
          ]),
          throwsStateError,
        );
        expect(await area.batch('b1'), isNull);
        expect(await area.stagedBytes(), 0);
        // The 60 bytes were released: a full-size share still fits.
        expect(
          (await share(area, 'b2', [custom('a', () => bytesOf(100))])).staged,
          hasLength(1),
        );
      },
    );

    test(
      'a_failed_share_releases_its_bytes_while_another_is_running',
      () async {
        final area = world.area(
          ada,
          bounds: const StagingBounds(maxBytes: 100),
        );
        final gate = Completer<void>();
        // This share is mid-flight, so the account's count is not re-read.
        final waiting = area.stageShare('b1', [
          custom('slow', () async* {
            await gate.future;
            yield* bytesOf(100, chunk: 25);
          }),
        ]);
        await expectLater(
          area.stageShare('b2', [
            custom('boom', () async* {
              yield List<int>.filled(60, 1);
              throw StateError('unreadable');
            }),
          ]),
          throwsStateError,
        );
        gate.complete();
        expect(((await waiting) as ShareStaged).staged.single.size, 100);
      },
    );

    test('two_batches_staged_at_once_cannot_exceed_the_account_cap', () async {
      final bounds = const StagingBounds(maxBytes: 100);
      final one = world.area(ada, bounds: bounds);
      final two = world.area(ada, bounds: bounds);
      List<IncomingItem> items(String prefix) => [
        for (var i = 0; i < 10; i++)
          custom('$prefix$i', () => bytesOf(20, chunk: 5)),
      ];
      final results = await Future.wait([
        share(one, 'b1', items('x')),
        share(two, 'b2', items('y')),
      ]);
      final accepted = results.fold<int>(
        0,
        (sum, r) => sum + r.staged.fold<int>(0, (s, i) => s + i.size),
      );
      expect(accepted, lessThanOrEqualTo(100));
      expect(await one.stagedBytes(), accepted);
      expect(accepted, greaterThan(0));
    });

    test('peak_memory_stays_bounded_for_a_large_stream', () async {
      final area = world.area(
        ada,
        bounds: const StagingBounds(maxBytes: 4 * gib),
      );
      const total = 192 * 1024 * 1024;
      final before = ProcessInfo.currentRss;
      final result = await share(area, 'b1', [
        custom('large', () => bytesOf(total, chunk: 256 * 1024)),
      ]);
      expect(result.staged.single.size, total);
      // Never buffered whole: growth stays far below the stream's size.
      expect(ProcessInfo.currentRss - before, lessThan(96 * 1024 * 1024));
    });
  });
}

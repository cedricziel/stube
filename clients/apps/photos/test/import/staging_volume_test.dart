import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  setUp(() => world = World());
  tearDown(() => world.dispose());

  const floor = 1000;
  const kb = 1024;
  StagingBounds bounds() => const StagingBounds(freeSpaceFloor: floor);

  Future<StagingResult> share(StagingArea area, String id, IncomingItem item) =>
      area.stageShare(id, [item]);

  // Chunks of 1 KiB that yield between chunks, so streams interleave.
  Stream<List<int>> stream(int kib) => bytesOf(kib * kb, chunk: kb);

  group('simultaneous copies on one volume share its free space', () {
    test(
      'two_concurrent_unknown_size_streams_never_spend_the_same_room',
      () async {
        world.free = floor + 12 * kb;
        final area = world.area(ada, bounds: bounds());
        final other = world.area(grace, bounds: bounds());

        final results = await Future.wait([
          share(area, 'b1', custom('a', () => stream(10))),
          share(other, 'b2', custom('b', () => stream(10))),
        ]);

        final staged = [for (final r in results) ...(r as ShareStaged).staged];
        final refused = [
          for (final r in results) ...(r as ShareStaged).refused.values,
        ];
        // A refused copy's room comes back only once its partial file is
        // deleted, so streams that overrun together may both be refused; they
        // are never both staged, and never spend more than the room.
        expect(staged.length, lessThanOrEqualTo(1));
        expect(refused.length, 2 - staged.length);
        expect(refused, everyElement(StagingRefusal.noSpace));
        final onDisk = await area.stagedBytes() + await other.stagedBytes();
        expect(onDisk, staged.length * 10 * kb);
        expect(onDisk, lessThanOrEqualTo(12 * kb));
        // Only the refused items' partial files are gone.
        final leftovers = world.root
            .listSync(recursive: true, followLinks: false)
            .where((e) => e.path.endsWith('.tmp'));
        expect(leftovers, isEmpty);

        // The room it gave back serves a later small item.
        final later = await share(area, 'b3', custom('c', () => stream(2)));
        expect((later as ShareStaged).staged, hasLength(1));
      },
    );

    test('streams_of_the_same_account_share_the_room_too', () async {
      world.free = floor + 12 * kb;
      final area = world.area(ada, bounds: bounds());

      final results = await Future.wait([
        share(area, 'b1', custom('a', () => stream(10))),
        share(area, 'b2', custom('b', () => stream(10))),
      ]);

      final stagedCount = [
        for (final r in results) (r as ShareStaged).staged.length,
      ].fold<int>(0, (a, b) => a + b);
      expect(stagedCount, lessThanOrEqualTo(1));
      expect(await area.stagedBytes(), stagedCount * 10 * kb);
    });

    test('exactly_the_room_is_accepted_and_one_byte_more_is_refused', () async {
      for (final extra in [0, -1]) {
        final w = World()..free = floor + 12 * kb + extra;
        addTearDown(w.dispose);
        final area = w.area(ada, bounds: bounds());
        final other = w.area(grace, bounds: bounds());

        final results = await Future.wait([
          share(area, 'b1', custom('a', () => stream(6))),
          share(other, 'b2', custom('b', () => stream(6))),
        ]);

        final refused = [
          for (final r in results) ...(r as ShareStaged).refused.values,
        ];
        expect(refused, extra == 0 ? isEmpty : hasLength(1), reason: '$extra');
      }
    });

    test('a_failed_copy_gives_its_room_back_while_another_runs', () async {
      world.free = floor + 12 * kb;
      final area = world.area(ada, bounds: bounds());
      final other = world.area(grace, bounds: bounds());
      final failed = Completer<void>();

      Stream<List<int>> failing() async* {
        for (var i = 0; i < 8; i++) {
          yield List<int>.filled(kb, 1);
          await Future<void>.delayed(Duration.zero);
        }
        failed.complete();
        throw StateError('the sender went away');
      }

      Stream<List<int>> afterFailure() async* {
        await failed.future;
        await Future<void>.delayed(const Duration(milliseconds: 20));
        yield* stream(10);
      }

      final results = await Future.wait([
        share(
          area,
          'b1',
          custom('a', failing),
        ).then<Object?>((r) => r, onError: (Object e) => e),
        share(other, 'b2', custom('b', afterFailure)),
      ]);

      expect(results.first, isA<StateError>());
      expect((results.last as ShareStaged).staged, hasLength(1));
      expect((results.last as ShareStaged).refused, isEmpty);
    });

    test('a_refused_copy_gives_its_room_back_while_another_runs', () async {
      world.free = floor + 12 * kb;
      final other = world.area(grace, bounds: bounds());
      final refusedAt = Completer<void>();

      // Refused by the byte cap of its own account long before the volume's.
      final capped = world.area(
        ada,
        bounds: const StagingBounds(freeSpaceFloor: floor, maxBytes: 3 * kb),
      );
      Stream<List<int>> late() async* {
        await refusedAt.future;
        await Future<void>.delayed(const Duration(milliseconds: 20));
        yield* stream(10);
      }

      final results = await Future.wait([
        capped
            .stageShare('b1', [custom('a', () => stream(8))])
            .whenComplete(refusedAt.complete),
        share(other, 'b2', custom('b', late)),
      ]);

      expect((results.first as ShareStaged).refused, {'a': StagingRefusal.cap});
      expect((results.last as ShareStaged).staged, hasLength(1));
    });

    test('a_failed_share_gives_back_the_room_of_its_finished_items', () async {
      world.free = floor + 12 * kb;
      final area = world.area(ada, bounds: bounds());
      final other = world.area(grace, bounds: bounds());
      final failed = Completer<void>();

      // Already running (so the free space is not read again) and waiting.
      Stream<List<int>> waiting() async* {
        await failed.future;
        await Future<void>.delayed(const Duration(milliseconds: 30));
        yield* stream(10);
      }

      Stream<List<int>> breaks() async* {
        failed.complete();
        throw StateError('the sender went away');
      }

      final running = share(other, 'b2', custom('x', waiting));
      await Future<void>.delayed(const Duration(milliseconds: 10));
      final broken = area
          .stageShare('b1', [custom('a', () => stream(8)), custom('b', breaks)])
          .then<Object?>((r) => r, onError: (Object e) => e);

      expect(await broken, isA<StateError>());
      final result = await running as ShareStaged;
      expect(result.refused, isEmpty);
      expect(result.staged, hasLength(1));
    });

    test('a_declared_size_beyond_the_room_left_is_refused_unread', () async {
      world.free = floor + 12 * kb;
      final area = world.area(ada, bounds: bounds());
      final other = world.area(grace, bounds: bounds());
      final eight = Completer<void>();

      Stream<List<int>> long() async* {
        for (var i = 0; i < 10; i++) {
          yield List<int>.filled(kb, 1);
          if (i == 7) eight.complete();
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
      }

      final running = share(area, 'b1', custom('a', long));
      await eight.future;
      var opened = 0;
      final result = await other.stageShare('b2', [
        custom('b', () {
          opened++;
          return stream(5);
        }, size: 5 * kb),
      ]) as ShareStaged;

      expect(opened, 0);
      expect(result.refused, {'b': StagingRefusal.noSpace});
      expect((await running as ShareStaged).staged, hasLength(1));
    });

    test('sequential_and_concurrent_items_are_not_subtracted_twice', () async {
      world.free = floor + 14 * kb;
      final area = world.area(ada, bounds: bounds());
      final other = world.area(grace, bounds: bounds());

      final results = await Future.wait([
        // 10 KiB streamed slowly, in flight while the others are copied.
        share(area, 'b1', custom('a', () => stream(10))),
        other.stageShare('b2', [
          custom('b1', () => stream(2), size: 2 * kb),
          custom('b2', () => stream(2), size: 2 * kb),
        ]),
      ]);

      for (final r in results) {
        expect((r as ShareStaged).refused, isEmpty);
      }
    });
  });
}

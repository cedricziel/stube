import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'foreground_support.dart' show until;
import 'staging_support.dart';
import 'support.dart';

/// A copy gives its room back only once its bytes are gone: after the stream
/// is cancelled, the sink closed and the partial file deleted. These tests hold
/// a stream's `onCancel` open, and make deletions, renames and lease writes
/// fail, while a second copy competes for the same free space.
void main() {
  late World world;
  setUp(() => world = World());
  tearDown(() => world.dispose());

  const floor = 1000;
  const kb = 1024;
  const room = 5 * kb;
  StagingBounds bounds({int? maxBytes}) => StagingBounds(
    freeSpaceFloor: floor,
    maxBytes: maxBytes ?? StagingBounds().maxBytes,
  );

  Stream<List<int>> stream(int kib) => bytesOf(kib * kb, chunk: kb);

  Future<Object?> settle(Future<StagingResult> run) =>
      run.then<Object?>((r) => r, onError: (Object e) => e);

  ShareStaged staged(Object? r) => r! as ShareStaged;

  // A copy that is running, so the volume's free space is not read again.
  late Completer<void> finishRunning;
  late Future<Object?> running;
  Future<void> startRunning() async {
    finishRunning = Completer<void>();
    final waiting = Stream<List<int>>.fromFuture(
      finishRunning.future.then((_) => <int>[]),
    );
    running = settle(
      world.area(grace, bounds: bounds()).stageShare('running', [
        custom('r', () => waiting),
      ]),
    );
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }

  Future<Object?> competing(String batch, IncomingItem item) =>
      settle(world.area(grace, bounds: bounds()).stageShare(batch, [item]));

  // [kib] chunks of 1 KiB whose cancellation stays open until [release].
  Stream<List<int>> heldOnCancel(
    int kib,
    Completer<void> entered,
    Completer<void> release,
  ) {
    late StreamController<List<int>> controller;
    var cancelled = false;
    controller = StreamController<List<int>>(
      onListen: () async {
        for (var i = 0; i < kib && !cancelled; i++) {
          controller.add(List<int>.filled(kb, 1));
          await Future<void>.delayed(Duration.zero);
        }
        if (!cancelled) await controller.close();
      },
      onCancel: () async {
        cancelled = true;
        entered.complete();
        await release.future;
      },
    );
    return controller.stream;
  }

  // The files called [name] anywhere under the root.
  List<File> filesNamed(String name) => [
    for (final e in world.root.listSync(recursive: true, followLinks: false))
      if (e is File && e.path.endsWith('/$name')) e,
  ];

  List<File> partials() => filesNamed('a.tmp');

  group('a refused copy keeps its room until its partial file is gone', () {
    test(
      'a_copy_started_while_the_cancel_is_held_cannot_use_the_room',
      () async {
        world.free = floor + room;
        await startRunning();
        final entered = Completer<void>(), release = Completer<void>();
        final refused = settle(
          world.area(ada, bounds: bounds(maxBytes: 3 * kb)).stageShare('b1', [
            custom('a', () => heldOnCancel(8, entered, release)),
          ]),
        );
        await entered.future;
        // The cap can be reached before the file is open.
        await until(() => partials().isNotEmpty);

        final other = await competing('b2', custom('b', () => stream(4)));

        expect(staged(other).staged, isEmpty);
        expect(staged(other).refused, {'b': StagingRefusal.noSpace});
        expect(partials(), isNotEmpty, reason: 'still on disk while held');

        release.complete();
        expect(staged(await refused).refused, {'a': StagingRefusal.cap});
        finishRunning.complete();
        await running;
      },
    );

    test('after_the_deletion_completes_the_room_is_free_again', () async {
      world.free = floor + room;
      await startRunning();
      final entered = Completer<void>(), release = Completer<void>();
      final refused = settle(
        world.area(ada, bounds: bounds(maxBytes: 3 * kb)).stageShare('b1', [
          custom('a', () => heldOnCancel(8, entered, release)),
        ]),
      );
      await entered.future;
      release.complete();
      await refused;
      expect(partials(), isEmpty);

      final other = await competing('b2', custom('b', () => stream(4)));

      expect(staged(other).refused, isEmpty);
      expect(staged(other).staged, hasLength(1));
      finishRunning.complete();
      await running;
    });
  });

  group('a failed cleanup keeps the charge', () {
    final root = Process.runSync('id', ['-u']).stdout.toString().trim() == '0';

    void lock(String path) => Process.runSync('chmod', ['555', path]);
    void unlock(String path) => Process.runSync('chmod', ['755', path]);

    Directory batchDirectory() => partials().single.parent;
    Directory finishedDirectory() => filesNamed('a').single.parent;

    test('a_partial_that_cannot_be_deleted_keeps_its_room_charged', () async {
      world.free = floor + room;
      await startRunning();
      Directory? locked;
      Stream<List<int>> stuck() async* {
        for (var i = 0; i < 3; i++) {
          yield List<int>.filled(kb, 1);
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
        locked = batchDirectory();
        lock(locked!.path);
        yield List<int>.filled(kb, 1);
      }

      final refused = await settle(
        world.area(ada, bounds: bounds(maxBytes: 3 * kb)).stageShare('b1', [
          custom('a', stuck),
        ]),
      );
      addTearDown(() => locked == null ? null : unlock(locked!.path));

      expect(refused, isA<FileSystemException>());
      expect(partials(), isNotEmpty, reason: 'the bytes are still there');
      // 2 KiB left of the 5: three are still charged to the stuck partial.
      final over = await competing(
        'b2',
        custom('b', () => stream(3), size: 3 * kb),
      );
      expect(staged(over).refused, {'b': StagingRefusal.noSpace});
      final fits = await competing(
        'b3',
        custom('c', () => stream(2), size: 2 * kb),
      );
      expect(staged(fits).staged, hasLength(1));

      finishRunning.complete();
      await running;
    }, skip: root);

    test('the_charge_ends_when_the_idle_reading_sees_the_bytes_gone', () async {
      world.free = floor + room;
      Directory? locked;
      Stream<List<int>> stuck() async* {
        for (var i = 0; i < 3; i++) {
          yield List<int>.filled(kb, 1);
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
        locked = batchDirectory();
        lock(locked!.path);
        yield List<int>.filled(kb, 1);
      }

      await settle(
        world.area(ada, bounds: bounds(maxBytes: 3 * kb)).stageShare('b1', [
          custom('a', stuck),
        ]),
      );
      unlock(locked!.path);
      // What the sweeper does later: the stuck bytes are removed.
      locked!.deleteSync(recursive: true);

      final all = await competing(
        'b2',
        custom('b', () => stream(5), size: 5 * kb),
      );

      expect(staged(all).staged, hasLength(1));
    }, skip: root);

    test(
      'a_directory_that_cannot_be_deleted_keeps_finished_items_charged',
      () async {
        world.free = floor + room;
        await startRunning();
        Directory? locked;
        Stream<List<int>> breaks() async* {
          locked = finishedDirectory();
          lock(locked!.path);
          throw StateError('the sender went away');
        }

        final failed = await settle(
          world.area(ada, bounds: bounds()).stageShare('b1', [
            custom('a', () => stream(3)),
            custom('b', breaks),
          ]),
        );
        addTearDown(() => locked == null ? null : unlock(locked!.path));

        expect(failed, isA<StateError>());
        expect(
          await competing('b2', custom('c', () => stream(3), size: 3 * kb)),
          isA<ShareStaged>().having((r) => r.refused, 'refused', {
            'c': StagingRefusal.noSpace,
          }),
        );
        finishRunning.complete();
        await running;
      },
      skip: root,
    );
  });

  group('a failure after the last byte releases the charge exactly once', () {
    // [damage] runs inside the stream once the partial file exists.
    for (final (name, damage) in <(String, void Function(File))>[
      (
        'rename',
        (File temp) =>
            Directory(temp.path.substring(0, temp.path.length - 4))
                .createSync(),
      ),
      (
        'lease',
        (File temp) {
          final lease = File('${temp.parent.path}/lease')..deleteSync();
          Directory(lease.path).createSync();
        },
      ),
    ]) {
      test('a_failed_${name}_releases_the_charge_once', () async {
        world.free = floor + room;
        await startRunning();
        Stream<List<int>> doomed() async* {
          for (var i = 0; i < 3; i++) {
            yield List<int>.filled(kb, 1);
            await Future<void>.delayed(const Duration(milliseconds: 10));
          }
          damage(partials().single);
        }

        final failed = await settle(
          world.area(ada, bounds: bounds()).stageShare('b1', [
            custom('a', doomed),
          ]),
        );

        expect(failed, isA<FileSystemException>());
        expect(partials(), isEmpty);
        // Not released: one byte of the room would be missing.
        // Released twice: one byte more than the room would fit.
        final over = await competing(
          'b2',
          custom('b', () => stream(5), size: room + 1),
        );
        expect(staged(over).refused, {'b': StagingRefusal.noSpace});
        final exact = await competing(
          'b3',
          custom('c', () => stream(5), size: room),
        );
        expect(staged(exact).staged, hasLength(1));
        expect(staged(exact).refused, isEmpty);

        finishRunning.complete();
        await running;
      });
    }
  });
}

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  setUp(() => world = World());
  tearDown(() => world.dispose());

  test('too_many_items_stage_the_first_n_and_report_the_rest', () async {
    final area = world.area(ada, bounds: const StagingBounds(maxItems: 3));
    final result = await stage(area, 'b1', ['a', 'b', 'c', 'd', 'e']);
    expect([for (final i in result.staged) i.id], ['a', 'b', 'c']);
    expect(result.leftOut, 2);
    final batch = await area.batch('b1');
    expect(batch!.manifest.items, hasLength(3));
    expect(batch.manifest.phase, StagingPhase.unconfirmed);
    expect(File('${batch.directory.path}/a').lengthSync(), 10);
    expect(File('${batch.directory.path}/d').existsSync(), isFalse);
  });

  test('low_free_space_refuses_the_item_only', () async {
    const floor = 1000;
    final area = world.area(
      ada,
      bounds: const StagingBounds(freeSpaceFloor: floor),
    );
    world.free = floor + 50;
    final result = await area.stageShare('b1', [
      incoming('small', size: 20),
      incoming('big', size: 100),
      incoming('after', size: 20),
    ]);
    result as ShareStaged;
    // The big item would leave less than the floor; the others still fit.
    expect([for (final i in result.staged) i.id], ['small', 'after']);
    expect(result.refused, {'big': StagingRefusal.noSpace});
    final dir = (await area.batch('b1'))!.directory;
    expect(File('${dir.path}/big').existsSync(), isFalse);

    // An item of unknown size is checked once it is copied.
    world.free = floor + 5;
    final unknown = await area.stageShare('b2', [
      incoming('late', size: 20, declaredSize: -1),
    ]);
    expect((unknown as ShareStaged).refused, {'late': StagingRefusal.noSpace});
    expect(
      File('${(await area.batch('b2'))!.directory.path}/late').existsSync(),
      isFalse,
    );
  });

  test('cap_reached_by_held_items_refuses_a_new_share', () async {
    final area = world.area(ada, bounds: const StagingBounds(maxBytes: 100));
    // Confirmed work that is waiting: its files stay and count.
    final first = await stage(area, 'b1', ['h1', 'h2'], size: 50);
    expect(first.staged, hasLength(2));
    await (await area.batch('b1'))!.confirm(householdId: 'h1');

    final result = await area.stageShare(
      'b2',
      [incoming('new')],
      waiting: ['IMG_h1.jpg', 'IMG_h2.jpg'],
    );
    expect(result, isA<ShareRefused>());
    expect((result as ShareRefused).waiting, ['IMG_h1.jpg', 'IMG_h2.jpg']);
    // Nothing is deleted to make room and nothing of the new share is staged.
    expect(await area.batch('b2'), isNull);
    expect(
      File('${(await area.batch('b1'))!.directory.path}/h1').existsSync(),
      isTrue,
    );
  });

  test('staging_counts_only_this_accounts_bytes', () async {
    final theirs = world.area(
      grace,
      bounds: const StagingBounds(maxBytes: 100),
    );
    await stage(theirs, 'b1', ['x', 'y'], size: 50);
    final mine = world.area(ada, bounds: const StagingBounds(maxBytes: 100));
    expect(await mine.stagedBytes(), 0);
    // Their 100 bytes would fill my cap if they counted.
    expect(await stage(mine, 'b2', ['a']), isA<ShareStaged>());
    expect(await mine.stagedBytes(), 10);
    expect(await stage(mine, 'b3', ['c']), isA<ShareStaged>());
  });

  test('ids_cannot_leave_the_staging_directory', () async {
    final area = world.area(ada);
    expect(
      () => area.stageShare('../escape', [incoming('a')]),
      throwsArgumentError,
    );
    expect(
      () => area.stageShare('b1', [incoming('../a')]),
      throwsArgumentError,
    );
  });
}

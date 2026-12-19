// What a sweep may delete from the staging directory, and the many things it must not:
// young copies, copies somebody holds, files it did not name, links and subdirectories.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/resource_staging.dart';
import 'package:photos/backup/staging_sweep.dart';

const _gib = 1 << 30;
final _now = DateTime.utc(2026, 3, 10, 12);
const _owned = '0123456789abcdef.part';
const _other = 'fedcba9876543210.part';

void main() {
  late Directory dir;
  late Directory outside;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('sweep_dir');
    outside = Directory.systemTemp.createTempSync('sweep_out');
  });
  tearDown(() {
    dir.deleteSync(recursive: true);
    outside.deleteSync(recursive: true);
  });

  File made(String name, {Duration age = const Duration(days: 3)}) {
    final f = File('${dir.path}/$name')..writeAsStringSync('bytes');
    f.setLastModifiedSync(_now.subtract(age));
    return f;
  }

  Future<StagingSweep> sweep({Set<String> inUse = const {}}) =>
      sweepStagingOrphans(dir, now: _now, inUse: inUse);

  test('an_owned_part_file_older_than_the_age_is_removed', () async {
    final old = made(_owned);

    final result = await sweep();

    expect(old.existsSync(), isFalse);
    expect(result.removed, 1);
    expect(result.failed, 0);
  });

  test(
    'the_age_boundary_keeps_a_younger_copy_and_takes_an_older_one',
    () async {
      final younger = made(
        _owned,
        age: stagingOrphanAge - const Duration(seconds: 1),
      );
      final exact = made(_other, age: stagingOrphanAge);

      final result = await sweep();

      expect(younger.existsSync(), isTrue);
      expect(exact.existsSync(), isFalse);
      expect(result.removed, 1);
    },
  );

  test('a_copy_dated_in_the_future_is_kept', () async {
    final future = made(_owned, age: const Duration(days: -2));

    await sweep();

    expect(future.existsSync(), isTrue);
  });

  test('files_it_did_not_name_are_left_alone', () async {
    final kept = [
      for (final name in [
        'IMG_1.jpg',
        'a.part',
        '0123456789abcdef.part.bak',
        '0123456789ABCDEF.part',
        '0123456789abcdef',
        '.0123456789abcdef.part',
        '0123456789abcdef0.part',
      ])
        made(name),
    ];

    final result = await sweep();

    expect(kept.every((f) => f.existsSync()), isTrue);
    expect(result.removed, 0);
  });

  test('subdirectories_are_not_entered_even_under_an_owned_name', () async {
    final sub = Directory('${dir.path}/$_owned')..createSync();
    final inner = File('${sub.path}/$_other')..writeAsStringSync('x');
    inner.setLastModifiedSync(_now.subtract(const Duration(days: 9)));

    final result = await sweep();

    expect(sub.existsSync(), isTrue);
    expect(inner.existsSync(), isTrue);
    expect(result.removed, 0);
  });

  test(
    'a_symlink_under_an_owned_name_is_neither_removed_nor_followed',
    () async {
      final target = File('${outside.path}/precious.jpg')
        ..writeAsStringSync('x');
      target.setLastModifiedSync(_now.subtract(const Duration(days: 9)));
      final link = Link('${dir.path}/$_owned')..createSync(target.path);
      final dirLink = Link('${dir.path}/$_other')..createSync(outside.path);

      final result = await sweep();

      expect(target.existsSync(), isTrue);
      expect(link.existsSync(), isTrue);
      expect(dirLink.existsSync(), isTrue);
      expect(File('${outside.path}/precious.jpg').readAsStringSync(), 'x');
      expect(result.removed, 0);
    },
  );

  test('a_staging_directory_that_is_a_symlink_is_not_entered', () async {
    final victim = File('${outside.path}/$_owned')..writeAsStringSync('x');
    victim.setLastModifiedSync(_now.subtract(const Duration(days: 9)));
    final linked = Link('${dir.path}/staging')..createSync(outside.path);

    final result = await sweepStagingOrphans(Directory(linked.path), now: _now);

    expect(victim.existsSync(), isTrue);
    expect(result.removed, 0);
  });

  for (final suffix in ['/', '//', '/.', '/./', '/././']) {
    test(
      'a_staging_directory_link_spelled_with_${suffix.replaceAll('/', 's').replaceAll('.', 'dot')}_is_not_entered',
      () async {
        final victim = File('${outside.path}/$_owned')..writeAsStringSync('x');
        victim.setLastModifiedSync(_now.subtract(const Duration(days: 9)));
        final linked = Link('${dir.path}/staging')..createSync(outside.path);

        final result = await sweepStagingOrphans(
          Directory('${linked.path}$suffix'),
          now: _now,
        );

        expect(victim.existsSync(), isTrue);
        expect(result.removed, 0);
        expect(result.failed, 0);
      },
    );

    test(
      'a_real_staging_directory_spelled_with_${suffix.replaceAll('/', 's').replaceAll('.', 'dot')}_is_still_swept',
      () async {
        final old = made(_owned);

        final result = await sweepStagingOrphans(
          Directory('${dir.path}$suffix'),
          now: _now,
        );

        expect(old.existsSync(), isFalse);
        expect(result.removed, 1);
      },
    );
  }

  test('a_missing_directory_is_nothing_to_do', () async {
    final result = await sweepStagingOrphans(
      Directory('${dir.path}/never'),
      now: _now,
    );

    expect(result.removed, 0);
    expect(result.failed, 0);
  });

  test('a_copy_the_receiver_still_holds_is_kept_by_path_or_by_name', () async {
    final byPath = made(_owned);
    final byName = made(_other);

    final result = await sweep(inUse: {byPath.path, _other});

    expect(byPath.existsSync(), isTrue);
    expect(byName.existsSync(), isTrue);
    expect(result.removed, 0);
  });

  test('a_copy_being_written_now_is_kept_however_old_it_looks', () async {
    final feed = StreamController<List<int>>();
    final copying = stageResource(
      open: () => feed.stream,
      directory: dir,
      freeBytes: () async => 100 * _gib,
    );
    feed.add([1, 2, 3]);
    File? live;
    for (var i = 0; i < 500 && live == null; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 1));
      final found = dir.listSync().whereType<File>().toList();
      if (found.isNotEmpty) live = found.single;
    }
    expect(live, isNotNull, reason: 'the copy started');
    live!.setLastModifiedSync(_now.subtract(const Duration(days: 30)));
    expect(stagingCopiesInProgress, contains(live.path));

    final result = await sweep();

    expect(live.existsSync(), isTrue);
    expect(result.removed, 0);

    await feed.close();
    final done = await copying;
    expect(done, isA<Staged>());
    expect(stagingCopiesInProgress, isEmpty);
    await (done as Staged).resource.discard();
  });

  test('a_copy_that_failed_or_finished_leaves_the_in_progress_set', () async {
    final failing = Stream<List<int>>.error(StateError('read'));
    await expectLater(
      stageResource(
        open: () => failing,
        directory: dir,
        freeBytes: () async => 100 * _gib,
      ),
      throwsStateError,
    );

    expect(stagingCopiesInProgress, isEmpty);
    expect(dir.listSync(), isEmpty);
  });
}

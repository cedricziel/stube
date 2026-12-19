import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

/// Every entry under [dir] with its type and bytes, for before/after
/// comparisons of a directory the staging area must never touch.
Map<String, String> snapshot(Directory dir) => {
  for (final e in dir.listSync(recursive: true, followLinks: false))
    e.path.substring(dir.path.length): e is File
        ? 'file:${e.readAsStringSync()}'
        : e is Link
        ? 'link:${e.targetSync()}'
        : 'dir',
};

void main() {
  late World world;
  late StagingArea area;
  late Directory outside;
  setUp(() {
    world = World();
    area = world.area(ada);
    outside = Directory('${world.root.path}-outside')..createSync();
  });
  tearDown(() {
    world.dispose();
    if (outside.existsSync()) outside.deleteSync(recursive: true);
  });

  // Stages a batch for real, then moves the directory [where] names out of the
  // root and leaves a link in its place: everything now exists "outside".
  Future<void> relink(String where) async {
    await stage(area, 'b1', ['a']);
    await (await area.batch('b1'))!.confirm(householdId: 'h1');
    final account = area.accountDirectory;
    final server = account.parent;
    final moved = Directory('${outside.path}/$where');
    if (where == 'server') {
      server.renameSync(moved.path);
      Link(server.path).createSync(moved.path);
    } else {
      account.renameSync(moved.path);
      Link(account.path).createSync(moved.path);
    }
    File('${outside.path}/sentinel').writeAsStringSync('keep me');
  }

  for (final where in ['server', 'account']) {
    group('a symlinked $where directory', () {
      test('is_never_created_through_or_read_through', () async {
        if (Platform.isWindows) return;
        await relink(where);
        final before = snapshot(outside);

        await expectLater(
          area.stageShare('b2', [incoming('x')]),
          throwsA(isA<StagingUnsafePath>()),
        );
        await expectLater(
          area.beginBatch('b3'),
          throwsA(isA<StagingUnsafePath>()),
        );
        await expectLater(area.batch('b1'), throwsA(isA<StagingUnsafePath>()));

        expect(snapshot(outside), before);
      });

      test('is_never_deleted_through_or_counted', () async {
        if (Platform.isWindows) return;
        await relink(where);
        final before = snapshot(outside);

        await expectLater(
          area.deleteBatch('b1'),
          throwsA(isA<StagingUnsafePath>()),
        );
        expect(await area.stagedBytes(), 0);

        expect(snapshot(outside), before);
        expect(File('${outside.path}/sentinel').readAsStringSync(), 'keep me');
      });
    });
  }

  group('a symlinked batch directory', () {
    test('is_read_as_missing_and_never_deleted_through', () async {
      if (Platform.isWindows) return;
      await stage(area, 'b1', ['a']);
      final real = (await area.batch('b1'))!.directory;
      final moved = Directory('${outside.path}/b1');
      real.renameSync(moved.path);
      Link(real.path).createSync(moved.path);
      final before = snapshot(outside);

      expect(await area.batch('b1'), isNull);
      await area.deleteBatch('b1');
      await expectLater(
        area.beginBatch('b1'),
        throwsA(isA<StagingBatchExists>()),
      );
      expect(await area.stagedBytes(), 0);

      expect(snapshot(outside), before);
    });
  });

  group('a symlinked staged file', () {
    test('is_not_counted_and_never_written_through', () async {
      if (Platform.isWindows) return;
      await stage(area, 'b1', ['a']);
      final dir = (await area.batch('b1'))!.directory;
      final target = File('${outside.path}/secret')
        ..writeAsStringSync('x' * 500);
      File('${dir.path}/a').deleteSync();
      Link('${dir.path}/a').createSync(target.path);
      final before = snapshot(outside);

      expect(await area.stagedBytes(), 0);
      await area.deleteBatch('b1');

      expect(snapshot(outside), before);
      expect(Directory(dir.path).existsSync(), isFalse);
    });
  });

  test('a_plain_file_where_the_account_directory_belongs_is_unsafe', () async {
    final server = area.accountDirectory.parent..createSync(recursive: true);
    File(area.accountDirectory.path).writeAsStringSync('not a directory');

    await expectLater(area.beginBatch('b1'), throwsA(isA<StagingUnsafePath>()));
    await expectLater(area.batch('b1'), throwsA(isA<StagingUnsafePath>()));
    expect(
      File(area.accountDirectory.path).readAsStringSync(),
      'not a directory',
    );
    expect(server.existsSync(), isTrue);
  });
}

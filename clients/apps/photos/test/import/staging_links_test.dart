import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

/// Every entry under [dir] with its type and bytes.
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
  late ImportQueue queue;
  late Directory outside;
  setUp(() async {
    world = World();
    area = world.area(ada);
    queue = await openQueue();
    outside = Directory('${world.root.path}-outside')..createSync();
  });
  tearDown(() async {
    await queue.close();
    world.dispose();
    if (outside.existsSync()) outside.deleteSync(recursive: true);
  });

  Future<void> confirmed(String id) async {
    await stage(area, id, ['a']);
    await (await area.batch(id))!.confirm(householdId: 'h1');
  }

  // Moves the directory [where] names out of the root and links it back.
  void relink(String where) {
    final target = where == 'server'
        ? area.accountDirectory.parent
        : area.accountDirectory;
    final moved = Directory('${outside.path}/$where');
    target.renameSync(moved.path);
    Link(target.path).createSync(moved.path);
    File('${outside.path}/sentinel').writeAsStringSync('keep me');
  }

  for (final where in ['server', 'account']) {
    test(
      'sweep_adopt_and_listing_never_go_through_a_symlinked_${where}_directory',
      () async {
        if (Platform.isWindows) return;
        await confirmed('b1');
        await stage(area, 'b2', ['b']);
        relink(where);
        world.advance(const Duration(days: 3));
        final before = snapshot(outside);

        final report = await area.sweep();
        expect(report.deleted, isEmpty);
        expect(report.pendingAdoption, isEmpty);
        expect(report.unreadable, isEmpty);
        expect(await area.pendingAdoption(), isEmpty);
        await expectLater(
          area.adopt('b1', queue),
          throwsA(isA<StagingUnsafePath>()),
        );
        await expectLater(area.batch('b1'), throwsA(isA<StagingUnsafePath>()));

        expect(snapshot(outside), before);
        expect(await queue.batch('b1'), isNull);
      },
    );
  }

  group('a symlinked staged file', () {
    Future<File> replaceWithLink() async {
      await confirmed('b1');
      final dir = (await area.batch('b1'))!.directory;
      final secret = File('${outside.path}/secret')
        ..writeAsStringSync('x' * 40);
      File('${dir.path}/a').deleteSync();
      Link('${dir.path}/a').createSync(secret.path);
      return secret;
    }

    test(
      'adopt_refuses_and_changes_neither_the_manifest_nor_the_queue',
      () async {
        if (Platform.isWindows) return;
        await replaceWithLink();
        final dir = (await area.batch('b1'))!.directory;
        final manifest = File('${dir.path}/manifest.json').readAsStringSync();
        final before = snapshot(outside);

        await expectLater(
          area.adopt('b1', queue),
          throwsA(isA<StagingUnsafePath>()),
        );

        expect(File('${dir.path}/manifest.json').readAsStringSync(), manifest);
        expect(
          (await area.batch('b1'))!.manifest.phase,
          StagingPhase.confirmed,
        );
        expect(await queue.batch('b1'), isNull);
        expect(await queue.items('b1'), isEmpty);
        expect(snapshot(outside), before);
        // It stays listed as waiting, for the person to discard.
        expect(
          [for (final w in await area.pendingAdoption()) w.batchId],
          ['b1'],
        );
      },
    );

    test('sweep_keeps_the_link_and_the_target_it_points_at', () async {
      if (Platform.isWindows) return;
      final secret = await replaceWithLink();
      world.advance(const Duration(days: 3));

      await area.sweep();
      final link = Link('${(await area.batch('b1'))!.directory.path}/a');

      expect(link.existsSync(), isTrue);
      expect(secret.readAsStringSync(), 'x' * 40);
    });

    test('discard_removes_the_link_not_the_target', () async {
      if (Platform.isWindows) return;
      final secret = await replaceWithLink();

      await area.discard('b1');

      expect(await area.batch('b1'), isNull);
      expect(secret.readAsStringSync(), 'x' * 40);
    });
  });
}

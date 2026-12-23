import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  late StagingArea area;
  setUp(() {
    world = World();
    area = world.area(ada);
  });
  tearDown(() => world.dispose());

  const day = Duration(hours: 24);

  Future<bool> exists(String batchId) async =>
      (await area.batch(batchId)) != null;

  test(
    'share_import_sweeper_deletes_an_unconfirmed_dir_older_than_the_ttl',
    () async {
      await stage(area, 'b1', ['a']);
      world.advance(day - const Duration(minutes: 1));
      expect((await area.sweep()).deleted, isEmpty);
      expect(await exists('b1'), isTrue);

      world.advance(const Duration(minutes: 2));
      expect((await area.sweep()).deleted, ['b1']);
      expect(await exists('b1'), isFalse);
    },
  );

  test(
    'share_import_sweeper_keeps_in_progress_staging_with_a_fresh_lease',
    () async {
      final batch = await area.beginBatch('b1');
      // Copying for 40 hours in all, with a heartbeat 20 hours ago.
      world.advance(const Duration(hours: 20));
      await batch.touchLease();
      world.advance(const Duration(hours: 20));
      expect((await area.sweep()).deleted, isEmpty);
      expect(await exists('b1'), isTrue);
      expect(batch.manifest.phase, StagingPhase.staging);
    },
  );

  test('share_import_sweeper_keeps_a_confirmed_manifest_older_than_24h_without_a_batch_row', () async {
    await stage(area, 'b1', ['a', 'b']);
    await (await area.batch('b1'))!.confirm(householdId: 'h1');
    world.advance(day * 30);
    final report = await area.sweep();
    expect(report.deleted, isEmpty);
    expect(report.pendingAdoption, ['b1']);
    final dir = (await area.batch('b1'))!.directory;
    expect(File('${dir.path}/a').existsSync(), isTrue);
    expect(File('${dir.path}/b').existsSync(), isTrue);
  });

  test('share_import_sweeper_deletes_an_abandoned_dir_when_the_caller_owns_the_account', () async {
    // A start of the app is the only copier of its account: what this isolate did not make and
    // the queue has no row for is the dead copy of an earlier engine, whatever its lease says (a
    // recreated activity opens its engine seconds after the old one died), and its bytes count
    // against the cap.
    await stage(area, 'unconfirmed', ['a']);
    final copying = await area.beginBatch('copying');
    File('${copying.directory.path}/half').writeAsStringSync('half a file');
    await stage(area, 'waiting', ['a']);
    await (await area.batch('waiting'))!.confirm(householdId: 'h1');
    await stage(area, 'owned', ['a']);
    expect(await area.stagedBytes(), greaterThan(0));
    // They are what an earlier engine of the app left: this isolate made none of them.
    StagingArea.forgetBatchesMadeHere();
    world.advance(const Duration(seconds: 5));

    expect((await area.sweep()).deleted, isEmpty, reason: 'not the owner');
    final report = await area.sweep(
      batchIdsWithRows: {'owned'},
      ownsAccount: true,
    );

    expect(report.deleted, unorderedEquals(['unconfirmed', 'copying']));
    expect(await exists('waiting'), isTrue, reason: 'confirmed: never swept');
    expect(await exists('owned'), isTrue, reason: 'the queue has a row');
    expect(report.pendingAdoption, ['waiting']);
  });

  group('for the owner of the account', () {
    tearDown(StagingArea.forgetBatchesMadeHere);

    test(
      'a batch this isolate made, a sheet that is open, is never taken',
      () async {
        await stage(area, 'sheet', ['a']);
        world.advance(const Duration(hours: 2));

        expect((await area.sweep(ownsAccount: true)).deleted, isEmpty);
        expect(await exists('sheet'), isTrue);

        StagingArea.forgetBatchesMadeHere();
        expect((await area.sweep(ownsAccount: true)).deleted, ['sheet']);
      },
    );

    test(
      'a confirm that ran while the sweep waited decides the batch',
      () async {
        await stage(area, 'b1', ['a']);
        StagingArea.forgetBatchesMadeHere();
        world.advance(const Duration(minutes: 30));
        final release = Completer<void>();
        final held = Completer<void>();
        // A decision holds the batch; the sweep has looked and waits its turn.
        final deciding = area.exclusive('b1', () async {
          held.complete();
          await release.future;
          await (await area.batch('b1'))!.confirm(householdId: 'h1');
        });
        await held.future;
        final sweeping = area.sweep(ownsAccount: true);
        await Future<void>.delayed(const Duration(milliseconds: 50));
        release.complete();
        await deciding;

        final report = await sweeping;

        expect(report.deleted, isEmpty);
        expect(
          await exists('b1'),
          isTrue,
          reason: 'confirmed: the person was told it was added',
        );
        expect(
          (await area.batch('b1'))!.manifest.phase,
          StagingPhase.confirmed,
        );
      },
    );

    test(
      'a batch that cannot be deleted is reported, and the others still go',
      () async {
        await stage(area, 'b1', ['a']);
        await stage(area, 'b2', ['a']);
        StagingArea.forgetBatchesMadeHere();
        world.advance(const Duration(minutes: 30));
        var calls = 0;
        area.onStep = (step) async {
          if (step == 'delete' && calls++ == 0) {
            throw const FileSystemException('busy');
          }
        };

        final report = await area.sweep(ownsAccount: true);

        expect(report.failed, ['b1']);
        expect(report.deleted, ['b2']);
        expect(await exists('b1'), isTrue);

        area.onStep = null;
        expect((await area.sweep(ownsAccount: true)).deleted, ['b1']);
      },
    );

    test('a share is refused for the cap until the start sweeps', () async {
      final small = world.area(ada, bounds: const StagingBounds(maxBytes: 100));
      await stage(small, 'dead', ['a', 'b'], size: 50);
      StagingArea.forgetBatchesMadeHere();
      world.advance(const Duration(seconds: 5));

      expect(
        await small.stageShare('fresh', [incoming('c', size: 30)]),
        isA<ShareRefused>(),
        reason: 'only the owner of the account decides a copy is dead',
      );
      expect((await small.sweep(ownsAccount: true)).deleted, ['dead']);
      expect(
        await small.stageShare('fresh', [incoming('c', size: 30)]),
        isA<ShareStaged>(),
      );
    });

    test('a batch whose directory stays when staging fails is forgotten, and a sweep takes it', () async {
      // The account directory cannot be written to while the copy fails, so the directory of
      // the failed batch cannot be removed.
      final failing = IncomingItem(
        id: 'a',
        displayName: 'IMG_a.jpg',
        mediaType: 'image/jpeg',
        part: 'single',
        size: 10,
        open: () {
          Process.runSync('chmod', ['555', area.accountDirectory.path]);
          return Stream.error(const FileSystemException('gone'));
        },
      );
      addTearDown(
        () => Process.runSync('chmod', ['755', area.accountDirectory.path]),
      );

      await expectLater(
        area.stageShare('b1', [failing]),
        throwsA(isA<Object>()),
      );
      Process.runSync('chmod', ['755', area.accountDirectory.path]);

      expect(await exists('b1'), isTrue, reason: 'it could not be removed');
      expect(area.madeHere('b1'), isFalse);
      expect((await area.sweep(ownsAccount: true)).deleted, ['b1']);
    });

    test(
      'a batch is forgotten when a delete fails, so a sweep may take it',
      () async {
        await stage(area, 'b1', ['a']);
        expect(area.madeHere('b1'), isTrue);
        area.onStep = (step) async {
          if (step == 'delete') throw const FileSystemException('busy');
        };

        await expectLater(area.deleteBatch('b1'), throwsA(isA<Object>()));
        expect(area.madeHere('b1'), isFalse);

        area.onStep = null;
        expect((await area.sweep(ownsAccount: true)).deleted, ['b1']);
      },
    );

    test('a batch is forgotten when the person confirms it', () async {
      await stage(area, 'b1', ['a']);
      await (await area.batch('b1'))!.confirm(householdId: 'h1');
      expect(area.madeHere('b1'), isFalse);
    });

    test(
      'a sheet of this isolate keeps holding the cap, and the share is refused',
      () async {
        final small = world.area(
          ada,
          bounds: const StagingBounds(maxBytes: 100),
        );
        await stage(small, 'sheet', ['a', 'b'], size: 50);
        world.advance(const Duration(minutes: 30));

        final result = await small.stageShare('fresh', [
          incoming('c', size: 30),
        ]);

        expect(result, isA<ShareRefused>());
        expect(await small.batch('sheet'), isNotNull);
      },
    );
  });

  test('without a grace only the 24 h rule applies, as before', () async {
    await stage(area, 'u1', ['a']);
    world.advance(const Duration(hours: 23));
    expect((await area.sweep()).deleted, isEmpty);
  });

  test('share_import_sweeper_never_touches_another_accounts_staging', () async {
    final theirs = world.area(grace);
    await stage(theirs, 'b1', ['a']);
    final theirDir = (await theirs.batch('b1'))!.directory;
    // Unreadable on purpose: this scope must not even open it.
    File('${theirDir.path}/manifest.json').writeAsStringSync('not json');
    world.advance(day * 10);

    final report = await area.sweep();
    expect(report.deleted, isEmpty);
    expect(report.unreadable, isEmpty);
    expect(theirDir.existsSync(), isTrue);
    expect(File('${theirDir.path}/a').existsSync(), isTrue);
    expect(await area.stagedBytes(), 0);
  });

  test('crash_after_copy_before_manifest_expires_only_after_24h', () async {
    // The copy finished and the process died before the manifest was written:
    // files and a lease, no manifest.
    await stage(area, 'b1', ['a']);
    final dir = (await area.batch('b1'))!.directory;
    File('${dir.path}/manifest.json').deleteSync();

    world.advance(day - const Duration(minutes: 1));
    expect((await area.sweep()).deleted, isEmpty);
    expect(File('${dir.path}/a').existsSync(), isTrue);

    world.advance(const Duration(minutes: 2));
    expect((await area.sweep()).deleted, ['b1']);
    expect(dir.existsSync(), isFalse);
  });

  test(
    'a_batch_with_a_row_and_a_stale_temp_file_are_handled_separately',
    () async {
      await stage(area, 'b1', ['a']);
      final dir = (await area.batch('b1'))!.directory;
      final stray = File('${dir.path}/b.tmp')
        ..writeAsStringSync('half')
        ..setLastModifiedSync(world.now);
      await (await area.batch('b1'))!.confirm(householdId: 'h1');
      world.advance(day * 3);
      final recent = File('${dir.path}/c.tmp')
        ..writeAsStringSync('still being written')
        ..setLastModifiedSync(world.now);
      // A batch the queue owns is never swept; a stale temp file inside it is
      // only removed once nothing holds a fresh lease on the directory, and a
      // recent one stays.
      expect((await area.sweep(batchIdsWithRows: {'b1'})).deleted, isEmpty);
      expect(dir.existsSync(), isTrue);
      expect(stray.existsSync(), isFalse);
      expect(recent.existsSync(), isTrue);
    },
  );

  test('a_batch_row_protects_its_staging_even_with_a_stale_lease', () async {
    await stage(area, 'b1', ['a']);
    await stage(area, 'b2', ['b']);
    world.advance(day * 3);
    // The queue holds a row for b1 only: b2 is an orphan, b1 is not.
    expect((await area.sweep(batchIdsWithRows: {'b1'})).deleted, ['b2']);
    expect(await exists('b1'), isTrue);
  });

  group('what the sweeper will not do', () {
    test(
      'a_symlink_is_never_followed_by_sweep_delete_or_temp_cleanup',
      () async {
        if (Platform.isWindows) return;
        await stage(area, 'b1', ['a']);
        final dir = (await area.batch('b1'))!.directory;
        final outside = Directory('${world.root.path}-outside')..createSync();
        addTearDown(() => outside.deleteSync(recursive: true));
        File('${outside.path}/secret').writeAsStringSync('keep me');
        final outsideTemp = File('${outside.path}/other.tmp')
          ..writeAsStringSync('keep me too')
          ..setLastModifiedSync(DateTime.utc(2000));
        // A link inside a stale batch, a stale-looking temp link, and a link
        // standing where a batch directory would be.
        Link('${dir.path}/dir-link').createSync(outside.path);
        Link('${dir.path}/x.tmp').createSync(outsideTemp.path);
        final evil = Link(dir.path.replaceFirst(RegExp(r'b1$'), 'evil'))
          ..createSync(outside.path);

        world.advance(day * 3);
        final report = await area.sweep();
        expect(report.deleted, ['b1']);
        expect(File('${outside.path}/secret').readAsStringSync(), 'keep me');
        expect(outsideTemp.readAsStringSync(), 'keep me too');
        expect(evil.existsSync(), isTrue);
        expect(outside.listSync(), hasLength(2));
      },
    );

    test('temp_cleanup_leaves_a_stale_looking_link_alone', () async {
      if (Platform.isWindows) return;
      await stage(area, 'b1', ['a']);
      final dir = (await area.batch('b1'))!.directory;
      final outside = Directory('${world.root.path}-outside2')..createSync();
      addTearDown(() => outside.deleteSync(recursive: true));
      final target = File('${outside.path}/other.tmp')
        ..writeAsStringSync('keep me')
        ..setLastModifiedSync(DateTime.utc(2000));
      final link = Link('${dir.path}/x.tmp')..createSync(target.path);
      await (await area.batch('b1'))!.confirm(householdId: 'h1');
      world.advance(day * 3);

      await area.sweep(batchIdsWithRows: {'b1'});
      expect(link.existsSync(), isTrue);
      expect(target.readAsStringSync(), 'keep me');
    });

    test(
      'a_directory_with_neither_manifest_nor_lease_ages_from_its_own_mtime',
      () async {
        final dir = Directory('${area.accountDirectory.path}/b9')
          ..createSync(recursive: true);
        File('${dir.path}/orphan').writeAsStringSync('bytes');
        final modified = dir.statSync().modified.toUtc();

        world.now = modified.add(const Duration(hours: 23));
        expect((await area.sweep()).deleted, isEmpty);
        expect(dir.existsSync(), isTrue);

        // A row for it keeps it however old it gets.
        world.now = modified.add(const Duration(hours: 25));
        expect((await area.sweep(batchIdsWithRows: {'b9'})).deleted, isEmpty);
        expect(dir.existsSync(), isTrue);

        expect((await area.sweep()).deleted, ['b9']);
        expect(dir.existsSync(), isFalse);
      },
    );

    test(
      'a_manifest_that_does_not_describe_its_directory_is_reported_and_kept',
      () async {
        await stage(area, 'b1', ['a']);
        await stage(area, 'b2', ['b']);
        final dir = (await area.batch('b1'))!.directory;
        final manifest = File('${dir.path}/manifest.json');
        manifest.writeAsStringSync(
          manifest.readAsStringSync().replaceFirst('"b1"', '"elsewhere"'),
        );
        world.advance(day * 30);
        final report = await area.sweep();
        expect(report.unreadable, ['b1']);
        expect(report.deleted, ['b2']);
        expect(File('${dir.path}/a').existsSync(), isTrue);
      },
    );
  });
}

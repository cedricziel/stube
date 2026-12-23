import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';

// A handle, a staging area and a cancellation each belong to one generation
// (epoch) of the account. Ids repeat across generations (a batch id is reused
// by the next session), so every write, adoption and cleanup is bound to the
// generation it was made for, not only to the path it resolves.
void main() {
  late Directory dir;
  late File file;
  late Rig a;
  final rigs = <Rig>[];

  Future<Rig> another() async {
    final r = await Rig.open(executor: NativeDatabase(file), restartOf: a);
    rigs.add(r);
    return r;
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-generation-');
    file = File('${dir.path}/queue.db');
    a = await Rig.open(executor: NativeDatabase(file));
    await a.shareBatch('b1');
    await a.openUpload('i1', 'b1');
  });
  tearDown(() async {
    await a.dispose();
    for (final r in rigs) {
      await r.dispose();
    }
    rigs.clear();
    a.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  bool staged(Rig r, String batch, String name) =>
      File('${r.area.accountDirectory.path}/$batch/$name').existsSync();

  group(
    'a handle from before the sign-out, with a batch id the new session reuses',
    () {
      late Rig fresh;
      late ImportBatchRow batch;
      late ImportItemRow item;
      late int abortsBefore;

      setUp(() async {
        expect((await a.cancellation.signOut()).clean, isTrue);
        abortsBefore = a.aborts.paths.length;
        fresh = await another();
        await fresh.shareBatch('b1');
        await fresh.openUpload('fi1', 'b1');
        batch = (await fresh.queue.batch('b1'))!;
        item = (await fresh.queue.item('fi1'))!;
        expect(item.uploadPath, isNotNull);
      });

      Future<void> expectFreshUntouched() async {
        expect(await fresh.queue.batch('b1'), batch);
        expect(await fresh.queue.item('fi1'), item);
        expect(staged(fresh, 'b1', 'b1-file'), isTrue);
        expect(a.aborts.paths, hasLength(abortsBefore));
        expect(fresh.aborts.paths, isEmpty);
      }

      test(
        'cancelling_it_through_the_cancellation_is_refused_and_aborts_nothing',
        () async {
          final report = await a.cancellation.cancelBatch('b1');

          expect(report.refused, TeardownRefusal.stale);
          expect(report.clean, isFalse);
          await expectFreshUntouched();
        },
      );

      test('cancelling_or_forgetting_it_on_the_queue_is_refused', () async {
        await expectLater(
          a.queue.cancelBatch('b1'),
          throwsA(isA<ImportStaleGeneration>()),
        );
        await fresh.queue.cancelBatch('b1');
        final cancelled = (await fresh.queue.batch('b1'))!;

        await expectLater(
          a.queue.forgetBatch('b1'),
          throwsA(isA<ImportStaleGeneration>()),
        );

        expect(await fresh.queue.batch('b1'), cancelled);
        expect(await fresh.queue.item('fi1'), isNotNull);
      });

      test('no_other_write_by_batch_or_item_id_reaches_the_new_rows', () async {
        await fresh.queue.database.customStatement(
          'UPDATE import_batch SET confirmed_at = 0',
        );
        batch = (await fresh.queue.batch('b1'))!;
        final writes = <String, Future<Object?> Function()>{
          'allowCellular': () => a.queue.allowCellular('b1', allowed: true),
          'retryPart': () => a.queue.retryPart('fi1', now: t0),
          'restage': () => a.queue.restage('fi1', size: 5),
          'renameKeyFor': () => a.queue.renameKeyFor('fi1'),
          'clearUploadState': () => a.queue.clearUploadState(item.createKey),
          'holdUnfinished': () => a.queue.holdUnfinished(DateTime.utc(2100)),
          'resumeAfterSignIn': a.queue.resumeAfterSignIn,
          'atomically': () => a.queue.atomically(() async => 1),
        };
        for (final entry in writes.entries) {
          await expectLater(
            entry.value(),
            throwsA(isA<ImportStaleGeneration>()),
            reason: entry.key,
          );
        }

        await expectFreshUntouched();
      });
    },
  );

  group('adoption across generations', () {
    late Rig fresh;

    setUp(() async {
      expect((await a.cancellation.signOut()).clean, isTrue);
      fresh = await another();
    });

    Future<void> confirmed(StagingArea area, String id) async {
      await staging.stage(area, id, ['$id-file']);
      await (await area.batch(id))!.confirm(householdId: 'h1');
    }

    test('a_batch_staged_in_an_older_generation_is_not_adopted', () async {
      await confirmed(a.area, 'c1');

      await expectLater(
        a.area.adopt('c1', fresh.queue),
        throwsA(isA<StagingGenerationMismatch>()),
      );

      expect(await fresh.queue.batch('c1'), isNull);
      expect(staged(a, 'c1', 'c1-file'), isTrue);
      expect(
        (await a.area.batch('c1'))!.manifest.phase,
        StagingPhase.confirmed,
      );
    });

    test('an_older_handle_does_not_adopt_a_newer_generations_batch', () async {
      await confirmed(fresh.area, 'c2');

      await expectLater(
        fresh.area.adopt('c2', a.queue),
        throwsA(isA<StagingGenerationMismatch>()),
      );

      expect(await a.queue.batch('c2'), isNull);
      expect(await fresh.queue.batch('c2'), isNull);
      expect(staged(fresh, 'c2', 'c2-file'), isTrue);
    });

    test('a_manifest_copied_from_an_older_generation_is_refused', () async {
      await confirmed(a.area, 'c3');
      final copy = Directory('${fresh.area.accountDirectory.path}/c3')
        ..createSync(recursive: true);
      for (final f in Directory(
        '${a.area.accountDirectory.path}/c3',
      ).listSync().whereType<File>()) {
        f.copySync('${copy.path}/${f.uri.pathSegments.last}');
      }

      await expectLater(
        fresh.area.adopt('c3', fresh.queue),
        throwsA(isA<StagingManifestInvalid>()),
      );

      expect(await fresh.queue.batch('c3'), isNull);
      expect(File('${copy.path}/c3-file').existsSync(), isTrue);
    });

    test('a_batch_of_the_same_generation_is_adopted', () async {
      await confirmed(fresh.area, 'c4');

      expect(await fresh.area.adopt('c4', fresh.queue), isTrue);

      expect((await fresh.queue.batch('c4'))!.state, isNot('cancelled'));
    });
  });

  // `recoverAfterSignIn` moves the handle's own epoch on, so a call that began
  // before it must carry the epoch it was bound to into its transaction.
  group('a call that crosses a recovery of the same handle', () {
    late Rig fresh;

    setUp(() async {
      expect((await a.cancellation.signOut()).clean, isTrue);
      fresh = await another();
      await fresh.shareBatch('n1');
      await fresh.openUpload('ni1', 'n1');
    });

    test('an_adoption_paused_after_its_entry_check_is_refused', () async {
      await staging.stage(a.area, 'c1', ['c1-file']);
      await (await a.area.batch('c1'))!.confirm(householdId: 'h1');
      final gate = Completer<void>();
      var reached = false;
      a.area.onStep = (step) {
        if (step != 'adopt') return Future<void>.value();
        reached = true;
        return gate.future;
      };
      final pending = a.area.adopt('c1', a.queue);
      final refused = expectLater(
        pending,
        throwsA(isA<ImportStaleGeneration>()),
      );
      for (var i = 0; i < 300 && !reached; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(reached, isTrue);

      await a.queue.recoverAfterSignIn();
      expect(a.queue.epoch, 1);
      gate.complete();
      await refused;

      expect(await a.queue.batch('c1'), isNull);
      expect(staged(a, 'c1', 'c1-file'), isTrue);
      expect(
        (await a.area.batch('c1'))!.manifest.phase,
        StagingPhase.confirmed,
      );
    });

    test(
      'a_cancel_queued_behind_the_recovery_is_refused_before_any_row',
      () async {
        final before = (await fresh.queue.batch('n1'))!;
        final abortsBefore = a.aborts.paths.length;

        final recovery = a.queue.recoverAfterSignIn();
        final report = await a.cancellation.cancelBatch('n1');
        await recovery;

        expect(report.refused, TeardownRefusal.stale);
        expect(await fresh.queue.batch('n1'), before);
        expect((await fresh.queue.item('ni1'))!.state, isNot('cancelled'));
        expect(a.aborts.paths, hasLength(abortsBefore));
        expect(staged(fresh, 'n1', 'n1-file'), isTrue);
      },
    );

    test('a_sign_out_queued_behind_the_recovery_takes_no_teardown', () async {
      final before = (await fresh.queue.batch('n1'))!;

      final recovery = a.queue.recoverAfterSignIn();
      final report = await a.cancellation.signOut();
      await recovery;

      expect(report.refused, TeardownRefusal.stale);
      expect(await fresh.queue.batch('n1'), before);
      expect(await fresh.queue.landingFolder('h1'), isNotNull);
      expect(staged(fresh, 'n1', 'n1-file'), isTrue);
      final row = await a.queue.database
          .customSelect('SELECT signing_out, teardown_owner FROM import_scope')
          .getSingle();
      expect(row.read<int>('signing_out'), 0);
      expect(row.read<String?>('teardown_owner'), isNull);
    });
  });

  group('a cancel held while the account signed out and in again', () {
    test(
      'deletes_nothing_once_its_handle_works_in_a_newer_generation',
      () async {
        final gate = Completer<void>();
        var held = false;
        a.aborts.after = (_) {
          held = true;
          return gate.future;
        };
        final pending = a.cancellation.cancelBatch('b1');
        for (var i = 0; i < 300 && !held; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
        }
        expect(held, isTrue);
        final c = await another();
        expect((await c.cancellation.signOut()).clean, isTrue);
        await a.queue.recoverAfterSignIn();
        final area = a.stagingWorld.area(ada, epoch: a.queue.epoch);
        await staging.stage(area, 'b1', ['b1-file']);

        gate.complete();
        final report = await pending;

        expect(
          report.batchesKept,
          1,
          reason: 'no deletion for a newer generation',
        );
        expect(
          File('${area.accountDirectory.path}/b1/b1-file').existsSync(),
          isTrue,
        );
      },
    );
  });

  group('a cancellation after the handle recovered', () {
    late StagingArea area;

    setUp(() async {
      expect((await a.cancellation.signOut()).clean, isTrue);
      await a.queue.recoverAfterSignIn();
      area = a.stagingWorld.area(ada, epoch: a.queue.epoch);
      await staging.stage(area, 'n1', ['n1-file']);
      await a.queue.createBatch(
        id: 'n1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
      );
    });

    bool bytes() =>
        File('${area.accountDirectory.path}/n1/n1-file').existsSync();

    test('an_older_instance_is_refused_before_any_row_or_file', () async {
      final signOut = await a.cancellation.signOut();
      final cancel = await a.cancellation.cancelBatch('n1');

      expect(signOut.refused, TeardownRefusal.stale);
      expect(signOut.clean, isFalse);
      expect(cancel.refused, TeardownRefusal.stale);
      expect((await a.queue.batch('n1'))!.state, isNot('cancelled'));
      expect(bytes(), isTrue);
      expect(a.queue.isClosing, isFalse);
      expect(
        (await a.queue.createBatch(
          id: 'n2',
          owner: ada,
          householdId: 'h1',
          createdAt: t0,
        )).id,
        'n2',
      );
    });

    test(
      'one bound to the new generations area cleans it and reports clean',
      () async {
        final bound = ImportCancellation(
          queue: a.queue,
          uploads: a.aborts,
          area: area,
        );

        final report = await bound.signOut();

        expect(report.clean, isTrue);
        expect(await a.queue.batches(), isEmpty);
        expect(bytes(), isFalse);
        expect(area.accountDirectory.listSync(), isEmpty);
      },
    );
  });
}

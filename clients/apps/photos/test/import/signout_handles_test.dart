import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_adoption.dart';

import 'cancel_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';

// The fence of a sign-out lives in the database, not in a handle: any handle on
// the same file, opened before or after it, takes no new work while it stands.
void main() {
  late Directory dir;
  late File file;
  late Rig a;
  final others = <ImportQueue>[];

  Future<ImportQueue> handle() async {
    var n = 0;
    final q = await openQueue(
      executor: NativeDatabase(file),
      newKey: () => 'h${others.length}x${n++}',
    );
    others.add(q);
    return q;
  }

  Future<void> raw(ImportQueue q, String sql) =>
      q.database.customStatement(sql);

  // A batch row written behind the queue's back (an older build, or a write
  // that raced the fence): the fence cannot stop it, the report must notice it.
  Future<void> rawBatch(ImportQueue q, String id) => raw(
    q,
    'INSERT INTO import_batch (id, created_at, server, account, household_id) '
    "VALUES ('$id', 0, 'https://home.example', 'ada', 'h1')",
  );

  Future<void> until(bool Function() done) async {
    for (var i = 0; i < 300 && !done(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(done(), isTrue, reason: 'the condition was never reached');
  }

  Future<ImportBatchRow> create(ImportQueue q, String id) =>
      q.createBatch(id: id, owner: ada, householdId: 'h1', createdAt: t0);

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-handles-');
    file = File('${dir.path}/queue.db');
    a = await Rig.open(executor: NativeDatabase(file));
    await a.shareBatch('b1');
    await a.openUpload('i1', 'b1');
  });
  tearDown(() async {
    await a.dispose();
    for (final q in others) {
      await q.close();
    }
    others.clear();
    a.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  // Signs [a] out and holds its first abort; returns what releases it.
  Future<(Future<CancelReport>, void Function())> holdTeardown() async {
    final release = Completer<void>();
    a.aborts.after = (_) => release.future;
    final pending = a.cancellation.signOut();
    await until(() => a.aborts.paths.isNotEmpty);
    return (pending, release.complete);
  }

  group('while the first abort is held', () {
    test('another_handle_takes_no_batch_item_or_landing_folder', () async {
      final b = await handle();
      await staging.stage(a.area, 'c1', ['c1-file']);
      await (await a.area.batch('c1'))!.confirm(householdId: 'h1');
      final (pending, release) = await holdTeardown();
      await rawBatch(b, 'raw');

      await expectLater(
        a.area.adopt('c1', b),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        create(b, 'late'),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        b.addItem(
          id: 'late-item',
          batchId: 'raw',
          part: 'single',
          stagedName: 'x.bin',
          displayName: 'IMG.jpg',
          mediaType: 'image/jpeg',
          size: 1,
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        b.recordLandingFolder(
          owner: ada,
          householdId: 'h1',
          folderId: 'stube:files:folder:late',
          name: 'late',
          now: t0,
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      expect(
        await b.recordCreatedLandingFolder(
          'raw',
          expectedPrior: null,
          folderId: 'stube:files:folder:late',
          name: 'late',
          now: t0,
        ),
        'signing_out',
      );
      await raw(b, "DELETE FROM import_batch WHERE id = 'raw'");
      release();
      final report = await pending;

      expect(report.clean, isTrue);
      expect(await b.batches(), isEmpty);
      expect(await b.landingFolder('h1'), isNull);
      expect(await b.item('late-item'), isNull);
      expect(a.area.accountDirectory.listSync(), isEmpty);
    });

    test('a_handle_opened_after_the_sign_out_began_takes_nothing', () async {
      final (pending, release) = await holdTeardown();

      final late = await handle();
      await expectLater(
        create(late, 'late'),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        late.recordLandingFolder(
          owner: ada,
          householdId: 'h1',
          folderId: 'stube:files:folder:late',
          name: 'late',
          now: t0,
        ),
        throwsA(isA<ImportAccountClosing>()),
      );
      release();
      await pending;

      expect(await late.batches(), isEmpty);
    });

    test('another_accounts_file_is_not_fenced', () async {
      final other = await Rig.open(
        scope: grace,
        restartOf: a,
        executor: NativeDatabase(File('${dir.path}/grace.db')),
      );
      addTearDown(other.dispose);
      final (pending, release) = await holdTeardown();

      await other.shareBatch('g1');
      release();
      await pending;

      expect((await other.queue.batch('g1'))!.state, isNot('cancelled'));
    });
  });

  group('after a clean sign-out', () {
    test(
      'no_handle_opened_before_the_fence_revives_and_a_new_one_works',
      () async {
        final b = await handle();
        final (pending, release) = await holdTeardown();
        release();
        final report = await pending;
        expect(report.clean, isTrue);

        await expectLater(create(b, 'x'), throwsA(isA<ImportAccountClosing>()));
        await expectLater(
          create(a.queue, 'x'),
          throwsA(isA<ImportAccountClosing>()),
        );
        final fresh = await handle();
        final made = await create(fresh, 'x');
        expect(made.id, 'x');
        expect([for (final r in await fresh.batches()) r.id], ['x']);
      },
    );

    test('no_row_is_left_without_staging_or_staging_without_a_row', () async {
      await a.shareBatch('b2');
      await staging.stage(a.area, 'orphan', ['o-file']);
      final report = await a.cancellation.signOut();

      expect(report.clean, isTrue);
      expect(await a.queue.batches(), isEmpty);
      expect(a.area.accountDirectory.listSync(), isEmpty);
    });
  });

  group('a sign-out that did not finish', () {
    test('keeps_the_fence_and_a_second_call_finishes_and_lifts_it', () async {
      final b = await handle();
      a.stagingDeleteFails = true;
      final first = await a.cancellation.signOut();

      expect(first.clean, isFalse);
      expect(first.batchesKept, 1);
      expect(first.batchesLeft, 1);
      await expectLater(create(b, 'x'), throwsA(isA<ImportAccountClosing>()));
      final other = await handle();
      await expectLater(
        create(other, 'x'),
        throwsA(isA<ImportAccountClosing>()),
      );

      a.stagingDeleteFails = false;
      final second = await a.cancellation.signOut();

      expect(second.clean, isTrue);
      expect(await a.queue.batches(), isEmpty);
      await expectLater(create(b, 'x'), throwsA(isA<ImportAccountClosing>()));
      final fresh = await handle();
      expect((await create(fresh, 'x')).id, 'x');
    });

    test('a_second_sign_out_from_a_new_handle_finishes_it_too', () async {
      a.stagingDeleteFails = true;
      await a.cancellation.signOut();
      final old = a;
      await old.queue.close();
      a = await Rig.open(executor: NativeDatabase(file), restartOf: old);

      await expectLater(
        create(a.queue, 'x'),
        throwsA(isA<ImportAccountClosing>()),
      );
      final report = await a.cancellation.signOut();

      expect(report.clean, isTrue);
      final fresh = await handle();
      expect((await create(fresh, 'x')).id, 'x');
    });

    test(
      'a_row_that_appeared_meanwhile_makes_it_not_clean_and_keeps_the_fence',
      () async {
        final b = await handle();
        final (pending, release) = await holdTeardown();
        await rawBatch(b, 'raw');
        release();
        final report = await pending;

        expect(report.clean, isFalse);
        expect(report.batchesLeft, 1);
        expect(report.batchesKept, 0);
        await expectLater(create(b, 'x'), throwsA(isA<ImportAccountClosing>()));
      },
    );

    test('a_sign_in_is_refused_until_the_cleanup_is_done', () async {
      a.stagingDeleteFails = true;
      await a.cancellation.signOut();
      final recovering = await handle();

      await expectLater(
        recovering.recoverAfterSignIn(),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        create(recovering, 'x'),
        throwsA(isA<ImportAccountClosing>()),
      );
      expect((await recovering.batch('b1'))!.state, 'cancelled');
    });

    test(
      'after_the_cleanup_the_explicit_sign_in_recovers_one_handle',
      () async {
        final older = await handle();
        a.stagingDeleteFails = true;
        await a.cancellation.signOut();
        final recovering = await handle();
        a.stagingDeleteFails = false;
        expect((await a.cancellation.signOut()).clean, isTrue);

        await expectLater(
          create(recovering, 'x'),
          throwsA(isA<ImportAccountClosing>()),
        );
        await recovering.recoverAfterSignIn();

        expect((await create(recovering, 'x')).id, 'x');
        await expectLater(
          create(older, 'y'),
          throwsA(isA<ImportAccountClosing>()),
        );
        await expectLater(
          create(a.queue, 'y'),
          throwsA(isA<ImportAccountClosing>()),
        );
        final next = await handle();
        expect((await create(next, 'z')).id, 'z');
      },
    );
  });
}

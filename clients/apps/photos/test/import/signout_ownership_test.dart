import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/import_queue.dart';

import 'cancel_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';

// One sign-out tears an account down at a time. The ownership lives in the
// database, so it holds across handles: a second sign-out, a sign-in and a
// handle from before the sign-out cannot undo or repeat what the first one does.
void main() {
  late Directory dir;
  late File file;
  late Rig a;
  final rigs = <Rig>[];
  const lease = Duration(minutes: 2);

  Future<Rig> another() async {
    final r = await Rig.open(executor: NativeDatabase(file), restartOf: a);
    rigs.add(r);
    return r;
  }

  Future<void> until(bool Function() done) async {
    for (var i = 0; i < 300 && !done(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(done(), isTrue, reason: 'the condition was never reached');
  }

  Future<ImportBatchRow> create(ImportQueue q, String id) =>
      q.createBatch(id: id, owner: ada, householdId: 'h1', createdAt: t0);

  Future<void> raw(ImportQueue q, String sql) =>
      q.database.customStatement(sql);

  Future<Map<String, Object?>> scopeRow(ImportQueue q) async {
    final row = await q.database
        .customSelect(
          'SELECT signing_out, epoch, teardown_owner FROM import_scope',
        )
        .getSingle();
    return row.data;
  }

  // Signs [r] out and holds its first abort; returns what releases it.
  Future<(Future<CancelReport>, void Function())> hold(Rig r) async {
    final release = Completer<void>();
    r.aborts.after = (_) => release.future;
    final pending = r.cancellation.signOut();
    await until(() => r.aborts.paths.isNotEmpty);
    return (pending, release.complete);
  }

  // A teardown whose owner died: taken, never released.
  Future<Teardown> crashed(Rig r) async {
    final start = await r.queue.beginTeardown(now: r.clock, lease: lease);
    return start.teardown!;
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-ownership-');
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

  group('a sign-in while a sign-out is held in an abort', () {
    test('is_refused_and_takes_no_work_until_the_sign_out_ended', () async {
      final b = await another();
      final (pending, release) = await hold(a);

      await expectLater(
        b.queue.recoverAfterSignIn(),
        throwsA(isA<ImportAccountClosing>()),
      );
      await expectLater(
        create(b.queue, 'fresh'),
        throwsA(isA<ImportAccountClosing>()),
      );
      release();
      final report = await pending;

      expect(report.clean, isTrue);
      expect(await b.queue.batches(), isEmpty);
      final reopened = await another();
      expect((await create(reopened.queue, 'fresh')).id, 'fresh');
    });

    test('is_refused_after_a_crash_too_until_the_cleanup_finished', () async {
      await crashed(a);
      final b = await another();
      b.clock = a.clock.add(lease * 2);

      await expectLater(
        b.queue.recoverAfterSignIn(),
        throwsA(isA<ImportAccountClosing>()),
      );
      expect((await b.cancellation.signOut()).clean, isTrue);
      await b.queue.recoverAfterSignIn();
      expect((await create(b.queue, 'fresh')).id, 'fresh');
    });
  });

  group('a second sign-out while the first one is live', () {
    test('deletes_and_clears_nothing_and_the_first_one_finishes', () async {
      final c = await another();
      final (pending, release) = await hold(a);

      final second = await c.cancellation.signOut();

      expect(second.clean, isFalse);
      expect(second.refused, TeardownRefusal.active);
      expect(a.area.accountDirectory.listSync(), isNotEmpty);
      expect(await a.queue.batch('b1'), isNotNull);
      expect(await a.queue.landingFolder('h1'), isNotNull);
      expect((await scopeRow(a.queue))['signing_out'], 1);
      await expectLater(
        create(c.queue, 'x'),
        throwsA(isA<ImportAccountClosing>()),
      );
      release();
      final first = await pending;

      expect(first.clean, isTrue);
      expect(first.refused, isNull);
      expect(await a.queue.batches(), isEmpty);
      expect(a.area.accountDirectory.listSync(), isEmpty);
      expect((await scopeRow(a.queue))['signing_out'], 0);
      expect((await scopeRow(a.queue))['teardown_owner'], isNull);
    });

    test('the_lease_is_renewed_before_every_step', () async {
      await a.shareBatch('b2');
      await a.openUpload('i2', 'b2');
      final c = await another();
      final gates = [Completer<void>(), Completer<void>()];
      var n = 0;
      a.aborts.after = (_) => gates[n++].future;
      final start = a.clock;
      final pending = a.cancellation.signOut();
      await until(() => a.aborts.paths.length == 1);
      a.clock = start.add(const Duration(seconds: 90));
      gates[0].complete();
      await until(() => a.aborts.paths.length == 2);
      // 3 minutes since the teardown began, 90 seconds since the last step.
      a.clock = start.add(const Duration(minutes: 3));
      c.clock = a.clock;

      final second = await c.cancellation.signOut();
      gates[1].complete();
      final first = await pending;

      expect(second.refused, TeardownRefusal.active);
      expect(first.clean, isTrue);
    });
  });

  group('a handle from before the sign-out, after a new sign-in', () {
    test('cannot sign out and so cannot stop or delete fresh work', () async {
      final first = await a.cancellation.signOut();
      expect(first.clean, isTrue);
      final fresh = await another();
      await fresh.shareBatch('fresh');
      await fresh.openUpload('fi1', 'fresh');

      final stale = await a.cancellation.signOut();

      expect(stale.clean, isFalse);
      expect(stale.refused, TeardownRefusal.stale);
      expect((await fresh.queue.batch('fresh'))!.state, isNot('cancelled'));
      expect((await fresh.queue.item('fi1'))!.state, isNot('cancelled'));
      expect(await fresh.queue.landingFolder('h1'), isNotNull);
      expect(fresh.area.accountDirectory.listSync(), isNotEmpty);
      expect(fresh.aborts.paths, isEmpty);
      expect((await scopeRow(fresh.queue))['signing_out'], 0);
      expect((await create(fresh.queue, 'more')).id, 'more');
    });

    test('has_no_destructive_call_that_reaches_the_new_session', () async {
      final old = await a.queue.beginTeardown(now: a.clock, lease: lease);
      final token = old.teardown!.token;
      await a.queue.endSignOut(token);
      final fresh = await another();
      await fresh.shareBatch('fresh');
      await fresh.queue.cancelBatch('fresh');

      expect(
        (await a.queue.beginTeardown(now: a.clock, lease: lease)).refusal,
        TeardownRefusal.stale,
      );
      expect(await a.queue.holdTeardown(token, now: a.clock), isFalse);
      await expectLater(
        a.queue.forgetBatch('fresh', teardown: token),
        throwsA(isA<ImportTeardownLost>()),
      );
      await expectLater(
        a.queue.forgetLandingFolders(token),
        throwsA(isA<ImportTeardownLost>()),
      );
      await expectLater(
        a.queue.endSignOut(token),
        throwsA(isA<ImportTeardownLost>()),
      );
      await a.queue.releaseTeardown(token);

      expect((await fresh.queue.batch('fresh'))!.state, 'cancelled');
      expect(await fresh.queue.landingFolder('h1'), isNotNull);
      expect((await scopeRow(fresh.queue))['epoch'], 1);
      expect((await create(fresh.queue, 'more')).id, 'more');
    });
  });

  group('a teardown on an older epoch', () {
    test('is_not_the_owners_whatever_its_token', () async {
      final start = await a.queue.beginTeardown(now: a.clock, lease: lease);
      final token = start.teardown!.token;
      // The epoch moves on some other way than the end of the sign-out.
      await raw(a.queue, 'UPDATE import_scope SET epoch = epoch + 1');

      expect(await a.queue.holdTeardown(token, now: a.clock), isFalse);
      await expectLater(
        a.queue.forgetLandingFolders(token),
        throwsA(isA<ImportTeardownLost>()),
      );
      await expectLater(
        a.queue.endSignOut(token),
        throwsA(isA<ImportTeardownLost>()),
      );
      await a.queue.releaseTeardown(token);

      expect(await a.queue.landingFolder('h1'), isNotNull);
      expect((await scopeRow(a.queue))['teardown_owner'], token);
      expect((await scopeRow(a.queue))['signing_out'], 1);
    });
  });

  group('a teardown that lost the account', () {
    test('stops_where_it_is_and_leaves_the_fresh_session_alone', () async {
      final c = await another();
      final (pending, release) = await hold(a);
      a.clock = a.clock.add(lease * 2);
      c.clock = a.clock;

      final taken = await c.cancellation.signOut();
      expect(taken.clean, isTrue);
      final fresh = await another();
      await fresh.shareBatch('fresh');
      await fresh.openUpload('fi1', 'fresh');
      release();
      final resumed = await pending;

      expect(resumed.clean, isFalse);
      expect(resumed.refused, TeardownRefusal.lost);
      expect((await fresh.queue.batch('fresh'))!.state, isNot('cancelled'));
      expect(await fresh.queue.landingFolder('h1'), isNotNull);
      expect(fresh.area.accountDirectory.listSync(), isNotEmpty);
      expect((await scopeRow(fresh.queue))['signing_out'], 0);
      expect((await scopeRow(fresh.queue))['epoch'], 1);
      expect((await create(fresh.queue, 'more')).id, 'more');
    });

    test('does_not_release_the_teardown_of_the_one_that_took_over', () async {
      final c = await another();
      final d = await another();
      final (pendingA, releaseA) = await hold(a);
      a.clock = a.clock.add(lease * 2);
      c.clock = a.clock;
      d.clock = a.clock;
      final releaseC = Completer<void>();
      var cReached = false;
      c.beforeUnadopted = () {
        cReached = true;
        return releaseC.future;
      };
      // c takes over what a left (its batch is stopped already) and is held in
      // its own sweep.
      final pendingC = c.cancellation.signOut();
      await until(() => cReached);
      releaseA();
      final resumed = await pendingA;

      final third = await d.cancellation.signOut();

      expect(resumed.refused, TeardownRefusal.lost);
      expect(third.refused, TeardownRefusal.active);
      releaseC.complete();
      expect((await pendingC).clean, isTrue);
    });

    test('is_reported_lost_when_it_loses_it_before_a_deletion', () async {
      final c = await another();
      a.beforeStagingDelete = (_) async {
        await raw(c.queue, "UPDATE import_scope SET teardown_owner = 'other'");
      };

      final report = await a.cancellation.signOut();

      expect(report.refused, TeardownRefusal.lost);
      expect(await a.queue.batch('b1'), isNotNull);
      expect((await scopeRow(a.queue))['signing_out'], 1);
      expect((await scopeRow(a.queue))['teardown_owner'], 'other');
    });

    test('deletes_no_staging_once_it_lost_the_teardown_in_an_abort', () async {
      a.aborts.after = (_) =>
          raw(a.queue, "UPDATE import_scope SET teardown_owner = 'other'");
      await staging.stage(a.area, 'orphan', ['o-file']);

      final report = await a.cancellation.signOut();

      expect(report.refused, TeardownRefusal.lost);
      expect(await a.queue.batch('b1'), isNotNull);
      expect(a.area.accountDirectory.listSync(), hasLength(2));
      expect(await a.queue.landingFolder('h1'), isNotNull);
    });

    test('sweeps_no_unadopted_staging_once_it_lost_the_teardown', () async {
      a.stagingDeleteFails = true;
      a.beforeStagingDelete = (_) =>
          raw(a.queue, "UPDATE import_scope SET teardown_owner = 'other'");
      await staging.stage(a.area, 'orphan', ['o-file']);

      final report = await a.cancellation.signOut();

      expect(report.refused, TeardownRefusal.lost);
      expect(a.area.accountDirectory.listSync(), hasLength(2));
      expect(await a.queue.landingFolder('h1'), isNotNull);
    });

    test('is_reported_lost_when_it_loses_it_before_the_landing', () async {
      final c = await another();
      a.beforeUnadopted = () async {
        await raw(c.queue, "UPDATE import_scope SET teardown_owner = 'other'");
      };

      final report = await a.cancellation.signOut();

      expect(report.refused, TeardownRefusal.lost);
      expect(await a.queue.landingFolder('h1'), isNotNull);
      expect((await scopeRow(a.queue))['signing_out'], 1);
    });
  });

  // The lease says nothing about a deletion already begun: a teardown paused
  // inside one can resume after another sign-out took over, finished, and the
  // account signed in again. What it deletes is its own epoch's staging, so the
  // new session's files stay, whatever the lease said.
  group('a file deletion held past the lease', () {
    // Holds a's deletion at the first [step] of [pausedStep], lets c take the
    // account over, finish and a new session stage and record work, and
    // resumes a. Returns the new session and a's report.
    Future<(Rig, CancelReport)> resumedAfterTakeover(
      String pausedStep, {
      String freshBatch = 'fresh',
    }) async {
      final gate = Completer<void>();
      var reached = false;
      a.area.onStep = (step) {
        if (step != pausedStep || reached) return Future<void>.value();
        reached = true;
        return gate.future;
      };
      await staging.stage(a.area, 'orphan', ['o-file']);
      final pending = a.cancellation.signOut();
      await until(() => reached);
      a.clock = a.clock.add(lease * 2);
      final c = await another();
      c.clock = a.clock;
      expect((await c.cancellation.signOut()).clean, isTrue);
      final fresh = await another();
      fresh.clock = a.clock;
      await fresh.shareBatch(freshBatch);
      await fresh.openUpload('fi1', freshBatch);
      await staging.stage(fresh.area, 'fresh-orphan', ['f-file']);
      gate.complete();
      return (fresh, await pending);
    }

    Future<void> expectFreshSessionIntact(Rig fresh, String batch) async {
      expect((await fresh.queue.batch(batch))!.state, isNot('cancelled'));
      expect((await fresh.queue.item('fi1'))!.state, isNot('cancelled'));
      expect(await fresh.queue.landingFolder('h1'), isNotNull);
      final names = [
        for (final e in fresh.area.accountDirectory.listSync())
          e.uri.pathSegments.where((s) => s.isNotEmpty).last,
      ]..sort();
      expect(names, [batch, 'fresh-orphan']);
      expect(
        File('${fresh.area.accountDirectory.path}/$batch/$batch-file')
            .existsSync(),
        isTrue,
      );
      expect((await scopeRow(fresh.queue))['signing_out'], 0);
      expect((await scopeRow(fresh.queue))['epoch'], 1);
    }

    test('paused_before_the_sweep_reads_the_directory', () async {
      final (fresh, report) = await resumedAfterTakeover('list');

      expect(report.refused, TeardownRefusal.lost);
      await expectFreshSessionIntact(fresh, 'fresh');
    });

    test('paused_inside_the_sweep_after_it_listed_the_entries', () async {
      final (fresh, report) = await resumedAfterTakeover('delete');

      expect(report.refused, isNotNull);
      await expectFreshSessionIntact(fresh, 'fresh');
    });

    test('paused_deleting_a_batch_that_the_new_session_reuses_by_id', () async {
      // a.area's first deletion step is the batch's own directory.
      final (fresh, report) = await resumedAfterTakeover(
        'delete',
        freshBatch: 'b1',
      );

      expect(report.refused, isNotNull);
      await expectFreshSessionIntact(fresh, 'b1');
    });

    test('the_new_session_recovered_on_an_older_handle_survives_too', () async {
      final gate = Completer<void>();
      var reached = false;
      a.area.onStep = (step) {
        if (step != 'list' || reached) return Future<void>.value();
        reached = true;
        return gate.future;
      };
      final pending = a.cancellation.signOut();
      await until(() => reached);
      a.clock = a.clock.add(lease * 2);
      final older = await another();
      final c = await another();
      c.clock = a.clock;
      expect((await c.cancellation.signOut()).clean, isTrue);

      await older.queue.recoverAfterSignIn();
      expect(older.queue.epoch, 1);
      final area = a.stagingWorld.area(ada, epoch: older.queue.epoch);
      await staging.stage(area, 'b1', ['b1-file']);
      await create(older.queue, 'b1');
      await older.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: 'stube:files:folder:fresh',
        name: 'fresh',
        now: t0,
      );
      gate.complete();
      final report = await pending;

      expect(report.refused, TeardownRefusal.lost);
      expect((await older.queue.batch('b1'))!.state, isNot('cancelled'));
      expect(await older.queue.landingFolder('h1'), isNotNull);
      expect(
        File('${area.accountDirectory.path}/b1/b1-file').existsSync(),
        isTrue,
      );
      expect(a.area.accountDirectory.existsSync(), isTrue);
      expect(a.area.accountDirectory.listSync(), isEmpty);
    });

    test('another_accounts_staging_survives_a_later_epochs_sign_out', () async {
      expect((await a.cancellation.signOut()).clean, isTrue);
      final theirs = a.stagingWorld.area(grace, epoch: 1);
      await staging.stage(theirs, 'g1', ['g-file']);
      final theirsOld = a.stagingWorld.area(grace);
      await staging.stage(theirsOld, 'g0', ['g-file']);
      final fresh = await another();
      await fresh.shareBatch('fresh');

      expect((await fresh.cancellation.signOut()).clean, isTrue);

      expect(
        File('${theirs.accountDirectory.path}/g1/g-file').existsSync(),
        isTrue,
      );
      expect(
        File('${theirsOld.accountDirectory.path}/g0/g-file').existsSync(),
        isTrue,
      );
    });

    test(
      'a_link_in_place_of_the_live_directory_is_refused_and_not_followed',
      () async {
        expect((await a.cancellation.signOut()).clean, isTrue);
        final fresh = await another();
        await fresh.shareBatch('fresh');
        final target = Directory('${dir.path}/elsewhere')..createSync();
        File('${target.path}/precious').writeAsStringSync('x');
        Directory(fresh.area.accountDirectory.path).deleteSync(recursive: true);
        Link(fresh.area.accountDirectory.path).createSync(target.path);

        final report = await fresh.cancellation.signOut();

        expect(report.clean, isFalse);
        expect(report.unadoptedKept, greaterThan(0));
        expect(File('${target.path}/precious').existsSync(), isTrue);
        expect((await scopeRow(fresh.queue))['signing_out'], 1);

        Link(fresh.area.accountDirectory.path).deleteSync();
        expect((await fresh.cancellation.signOut()).clean, isTrue);
        expect(File('${target.path}/precious').existsSync(), isTrue);
      },
    );

    test(
      'a_link_in_place_of_an_older_epochs_directory_is_removed_as_a_link',
      () async {
        expect((await a.cancellation.signOut()).clean, isTrue);
        final target = Directory('${dir.path}/elsewhere')..createSync();
        File('${target.path}/precious').writeAsStringSync('x');
        Directory(a.area.accountDirectory.path).deleteSync(recursive: true);
        Link(a.area.accountDirectory.path).createSync(target.path);
        final fresh = await another();
        await fresh.shareBatch('fresh');

        expect((await fresh.cancellation.signOut()).clean, isTrue);

        expect(
          FileSystemEntity.typeSync(
            a.area.accountDirectory.path,
            followLinks: false,
          ),
          FileSystemEntityType.notFound,
        );
        expect(File('${target.path}/precious').existsSync(), isTrue);
      },
    );

    test('a_later_sign_out_deletes_the_older_epochs_and_only_those', () async {
      expect((await a.cancellation.signOut()).clean, isTrue);
      final late = Directory('${a.area.accountDirectory.path}/late')
        ..createSync(recursive: true);
      final newer = Directory('${a.area.accountDirectory.path}-e2')
        ..createSync(recursive: true);
      final decoy = Directory('${a.area.accountDirectory.path}-x')
        ..createSync(recursive: true);
      final account = a.area.accountDirectory;
      final prefixed = Directory(
        '${account.parent.path}/zz${account.uri.pathSegments.where((s) => s.isNotEmpty).last}',
      )..createSync(recursive: true);
      final fresh = await another();
      await fresh.shareBatch('fresh');

      expect((await fresh.cancellation.signOut()).clean, isTrue);

      expect(late.existsSync(), isFalse);
      expect(a.area.accountDirectory.existsSync(), isFalse);
      expect(newer.existsSync(), isTrue);
      expect(decoy.existsSync(), isTrue);
      expect(prefixed.existsSync(), isTrue);
      expect(fresh.area.accountDirectory.listSync(), isEmpty);
    });
  });

  group('a teardown cut off by a crash', () {
    test('is_kept_until_its_lease_ran_out_and_then_taken_over', () async {
      final old = await crashed(a);
      final c = await another();

      final early = await c.cancellation.signOut();

      expect(early.refused, TeardownRefusal.active);
      expect(await c.queue.batch('b1'), isNotNull);
      expect(a.area.accountDirectory.listSync(), isNotEmpty);

      c.clock = a.clock.add(lease + const Duration(seconds: 1));
      final late = await c.cancellation.signOut();

      expect(late.clean, isTrue);
      expect(await c.queue.batches(), isEmpty);
      expect(a.area.accountDirectory.listSync(), isEmpty);
      expect((await scopeRow(c.queue))['signing_out'], 0);
      expect(await a.queue.holdTeardown(old.token, now: a.clock), isFalse);
      await expectLater(
        a.queue.endSignOut(old.token),
        throwsA(isA<ImportTeardownLost>()),
      );
    });

    test('is_taken_over_when_the_clock_went_back_past_the_lease', () async {
      await crashed(a);
      final c = await another();
      c.clock = a.clock.subtract(lease * 2);

      expect((await c.cancellation.signOut()).clean, isTrue);
    });

    test('is_not_taken_over_just_inside_the_lease', () async {
      await crashed(a);
      final c = await another();
      c.clock = a.clock.add(lease - const Duration(seconds: 1));

      expect((await c.cancellation.signOut()).refused, TeardownRefusal.active);
    });
  });

  group('a sign-out whose cleanup failed', () {
    test('releases_the_teardown_so_any_handle_retries_at_once', () async {
      final c = await another();
      a.stagingDeleteFails = true;
      final first = await a.cancellation.signOut();

      expect(first.clean, isFalse);
      expect(first.refused, isNull);
      expect((await scopeRow(a.queue))['teardown_owner'], isNull);
      final second = await c.cancellation.signOut();

      expect(second.clean, isTrue);
      expect((await scopeRow(c.queue))['signing_out'], 0);
    });
  });

  group('another account', () {
    test('signs_out_while_this_one_is_held', () async {
      final other = await Rig.open(
        scope: grace,
        restartOf: a,
        executor: NativeDatabase(File('${dir.path}/grace.db')),
      );
      addTearDown(other.dispose);
      await other.shareBatch('g1');
      final (pending, release) = await hold(a);

      final report = await other.cancellation.signOut();
      release();

      expect(report.clean, isTrue);
      expect((await pending).clean, isTrue);
    });
  });
}

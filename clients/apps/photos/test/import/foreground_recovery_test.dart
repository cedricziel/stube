// A restart of the app finds shares the engine had adopted and not finished:
// `resumePending` runs them again from the step each item persisted, inside the
// session's own scope only, and never twice.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  Future<Harness> boot({
    Harness? restartOf,
    Future<void> Function(String batchId)? beforeRecover,
    Future<void> Function(String batchId)? beforeJoin,
    Duration watchEvery = const Duration(milliseconds: 10),
  }) => Harness.open(
    executor: NativeDatabase(file),
    restartOf: restartOf,
    beforeRecover: beforeRecover,
    beforeJoin: beforeJoin,
    watchEvery: watchEvery,
  );

  // A share of [sizes.length] files, confirmed and adopted into the queue and
  // never started: the app stopped right after the adoption.
  void configure(Harness h, List<int> sizes) {
    h.bridge.items = sizes.length;
    for (var i = 0; i < sizes.length; i++) {
      h.bridge.declared[i] = sizes[i];
    }
  }

  Future<void> adopt(Harness h, List<int> sizes) async {
    configure(h, sizes);
    final decision = await h.intake.confirm(await h.stage());
    expect(decision.adoption, Adoption.adopted);
  }

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-recovery-');
    file = File('${dir.path}/queue.db');
    a = await boot(watchEvery: const Duration(hours: 1));
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  Future<List<ImportItemRow>> rows(Harness h, String batch) =>
      h.rig.queue.items(batch);

  // Where the staged copy of [item] lives.
  File staged(Harness h, ImportItemRow item) => File(
    '${h.rig.area.accountDirectory.path}/${item.batchId}/${item.stagedName}',
  );

  group('an adopted batch left unfinished by a restart', () {
    test('is picked up and finished', () async {
      await adopt(a, [40, 41]);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, {'b1': Submission.queued});
      expect((await rows(b, 'b1')).map((r) => r.state), ['done', 'done']);
      expect(b.server.uploadCount, 2);
      expect(b.rig.files.sent, hasLength(2));
      expect(b.events.last.phase, ImportPhase.done);
    });

    test('and a confirmed one nobody adopted are both taken', () async {
      await adopt(a, [40]);
      a.bridge.items = 1;
      a.bridge.declared[0] = 41;
      a.bridge.active = NativeShare(shareId: 2, itemCount: 1);
      await a.intake.gate.confirm(await a.stage());
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, {'b1': Submission.queued, 'b2': Submission.queued});
      expect((await rows(b, 'b1')).single.state, 'done');
      expect((await rows(b, 'b2')).single.state, 'done');
    });

    test('does not plan again what the first run decided', () async {
      configure(a, [40]);
      a.server.hold((s) => s.method == 'POST');
      await a.engine.submit(await a.stage());
      await a.server.held!.future;
      expect(a.rig.plannerServer.lookups, hasLength(1));
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(
        b.rig.plannerServer.lookups,
        isEmpty,
        reason: 'the decision is in the queue',
      );
      expect((await rows(b, 'b1')).single.state, 'done');
    });
  });

  group('the scope of the session', () {
    test(
      'a household the session is not bound to is parked, untouched',
      () async {
        await adopt(a, [40]);
        await a.crash();

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        b.rig.now = SendConditions(
          network: const NetworkState(link: NetworkLink.wifi),
          session: ada,
          household: 'h2',
        );
        final out = await b.engine.resumePending();
        await b.engine.whenIdle();

        expect(out, {'b1': Submission.parked});
        expect(b.engine.current('b1'), isNull);
        expect(b.server.seen, isEmpty);
        expect(b.rig.plannerServer.lookups, isEmpty);
        expect(b.rig.landingFiles.calls, 0);
        expect((await rows(b, 'b1')).single.state, 'staged');
      },
    );

    test('a batch row of another account is never touched', () async {
      await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final db = b.rig.queue.database;
      await db.customStatement(
        'INSERT INTO import_batch (id, created_at, confirmed_at, server, '
        "account, household_id, state) VALUES ('x1', 1, 1, 'https://other', "
        "'grace', 'h1', 'staged')",
      );
      await db.customStatement(
        'INSERT INTO import_item (id, batch_id, part, staged_name, '
        'display_name, media_type, size, state, create_key, add_key, blake3) '
        "VALUES ('x1:s0', 'x1', 'single', 's0', 'f.jpg', 'image/jpeg', 40, "
        "'uploading', 'ck-x', 'ak-x', '${'ab' * 32}')",
      );

      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(b.engine.current('x1'), isNull);
      final foreign = await db
          .customSelect("SELECT state FROM import_item WHERE id = 'x1:s0'")
          .getSingle();
      expect(foreign.read<String>('state'), 'uploading');
      expect(
        b.server.seen.where((r) => r.headers['upload-length'] == '40'),
        hasLength(1),
        reason: 'only this account\'s own file of 40 bytes went up',
      );
    });

    test(
      'a teardown between the listing and the batch stops the recovery',
      () async {
        await adopt(a, [40, 41]);
        await a.crash();
        late final Harness b;
        b = await boot(
          restartOf: a,
          beforeRecover: (_) async {
            final start = await b.rig.queue.beginTeardown(
              now: b.rig.clock,
              lease: const Duration(minutes: 5),
            );
            await b.rig.queue.endSignOut(start.teardown!.token);
            await b.rig.queue.recoverAfterSignIn();
          },
        );
        addTearDown(b.rig.dispose);

        final out = await b.engine.resumePending();
        await b.engine.whenIdle();

        expect(out, isEmpty);
        expect(b.engine.current('b1'), isNull);
        expect(b.server.seen, isEmpty);
        expect(b.rig.files.sent, isEmpty);
      },
    );

    // Another handle moved the account on to a new epoch (the rows stay as
    // they were, so only the generation says the batches are not ours).
    Future<void> moveOn(Harness h, {required bool recover}) async {
      await h.rig.queue.database.customStatement(
        'UPDATE import_scope SET epoch = epoch + 1',
      );
      if (recover) await h.rig.queue.recoverAfterSignIn();
    }

    test('an epoch that moved before the call resumes nothing', () async {
      await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      await moveOn(b, recover: false);

      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.engine.current('b1'), isNull);
      expect(b.server.seen, isEmpty);
    });

    for (final recover in [false, true]) {
      test(
        'an epoch that moved while the batches are looked at stops it '
        '(${recover ? 'the handle followed' : 'the handle did not'})',
        () async {
          await adopt(a, [40, 41]);
          await a.crash();
          late final Harness b;
          b = await boot(
            restartOf: a,
            beforeRecover: (_) => moveOn(b, recover: recover),
          );
          addTearDown(b.rig.dispose);

          final out = await b.engine.resumePending();
          await b.engine.whenIdle();

          expect(out, isEmpty);
          expect(b.engine.current('b1'), isNull);
          expect(b.server.seen, isEmpty);
          expect(b.rig.landingFiles.calls, 0);
          expect((await rows(b, 'b1')).map((r) => r.state), [
            'staged',
            'staged',
          ]);
        },
      );
    }

    test('a sign-out while the batches are read resumes nothing', () async {
      await adopt(a, [40]);
      await a.crash();
      late final Harness b;
      b = await boot(
        restartOf: a,
        beforeRecover: (_) async => b.engine.signOut(),
      );
      addTearDown(b.rig.dispose);

      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.server.seen, isEmpty);
      expect(b.rig.files.sent, isEmpty);
    });
  });

  group('holds, cancellation and terminal states', () {
    test('a held batch stays held and sends nothing', () async {
      await adopt(a, [40]);
      await a.rig.queue.holdBatch(
        'b1',
        reason: 'audience_unconfirmed',
        now: a.rig.clock,
      );
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.engine.current('b1'), isNull);
      expect(b.server.seen, isEmpty);
      expect(b.rig.landingFiles.calls, 0);
      final batch = (await b.rig.queue.batch('b1'))!;
      expect(batch.state, 'held');
      expect(batch.reason, 'audience_unconfirmed');
    });

    test('a hold that came after the batches were listed is kept', () async {
      await adopt(a, [40]);
      await a.crash();
      late final Harness b;
      b = await boot(
        restartOf: a,
        beforeRecover: (id) async {
          await b.rig.queue.holdBatch(
            id,
            reason: 'audience_unconfirmed',
            now: b.rig.clock,
          );
        },
      );
      addTearDown(b.rig.dispose);

      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.engine.current('b1'), isNull);
      expect(b.server.seen, isEmpty);
      expect((await b.rig.queue.batch('b1'))!.state, 'held');
    });

    test('a held item stays held while the others go on', () async {
      await adopt(a, [40, 41, 42]);
      final second = (await rows(a, 'b1'))[1];
      await a.rig.queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unfinished' "
        "WHERE id = '${second.id}'",
      );
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect((await rows(b, 'b1')).map((r) => r.state), [
        'done',
        'held',
        'done',
      ]);
      expect(b.server.uploadCount, 2);
      expect(
        b.rig.files.sent.map((s) => s.body['blob']),
        isNot(contains(blake3Of(shared(41)))),
      );
    });

    test('a cancelled batch is not resumed', () async {
      await adopt(a, [40]);
      await a.rig.cancellation.cancelBatch('b1');
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.engine.current('b1'), isNull);
      expect(b.server.seen, isEmpty);
      expect(b.rig.landingFiles.calls, 0);
      expect((await rows(b, 'b1')).single.state, 'cancelled');
    });

    test('a cancel during the recovery stops it', () async {
      await adopt(a, [40, 41]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final release = b.server.hold((s) => s.method == 'PATCH');
      await b.engine.resumePending();
      await b.server.held!.future;

      await b.engine.cancel('b1');
      final requests = b.server.seen.length;
      release();
      await b.engine.whenIdle();

      expect(b.server.seen.length, requests);
      expect(b.rig.files.sent, isEmpty);
      expect(b.engine.current('b1')!.phase, ImportPhase.cancelled);
      expect((await rows(b, 'b1')).map((r) => r.state), [
        'cancelled',
        'cancelled',
      ]);
    });

    test('a finished batch is never run again', () async {
      configure(a, [40]);
      await a.engine.submit(await a.stage());
      await a.engine.whenIdle();
      expect((await rows(a, 'b1')).single.state, 'done');
      final requests = a.server.seen.length;
      final sent = a.rig.files.sent.length;
      final folders = a.rig.landingFiles.calls;
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.server.seen.length, requests);
      expect(b.rig.files.sent.length, sent);
      expect(b.rig.landingFiles.calls, folders);
      expect(b.rig.plannerServer.lookups, isEmpty);
    });

    test(
      'a batch whose files all failed or were left out is not run',
      () async {
        await adopt(a, [40, 41]);
        await a.rig.queue.database.customStatement(
          "UPDATE import_item SET state = 'failed', reason = 'x' "
          "WHERE id = 'b1:s0'",
        );
        await a.rig.queue.database.customStatement(
          "UPDATE import_item SET state = 'skipped', reason = 'too_large' "
          "WHERE id = 'b1:s1'",
        );
        await a.crash();

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        final out = await b.engine.resumePending();
        await b.engine.whenIdle();

        expect(out, isEmpty);
        expect(b.server.seen, isEmpty);
        expect(b.rig.landingFiles.calls, 0);
        expect((await rows(b, 'b1')).map((r) => r.state), [
          'failed',
          'skipped',
        ]);
      },
    );
  });

  group('retry deadlines', () {
    Future<Harness> parked(Duration wait) async {
      await adopt(a, [40, 41]);
      await a.rig.queue.database.customStatement(
        'UPDATE import_item SET state = \'uploading\', reason = \'busy\', '
        'blake3 = CASE id WHEN \'b1:s0\' THEN \'${blake3Of(shared(40))}\' '
        'ELSE \'${blake3Of(shared(41))}\' END, '
        'next_attempt_at = ${a.rig.clock.add(wait).millisecondsSinceEpoch} '
        "WHERE batch_id = 'b1'",
      );
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      return b;
    }

    test('an item that is not due is not attempted, a due one is', () async {
      final b = await parked(const Duration(hours: 1));
      // The first item came due while the app was stopped.
      await b.rig.queue.database.customStatement(
        'UPDATE import_item SET next_attempt_at = '
        '${b.rig.clock.subtract(const Duration(minutes: 1)).millisecondsSinceEpoch} '
        "WHERE id = 'b1:s0'",
      );

      await b.engine.resumePending();
      await b.engine.whenIdle();

      final states = {for (final r in await rows(b, 'b1')) r.id: r.state};
      expect(states, {'b1:s0': 'done', 'b1:s1': 'uploading'});
      expect(b.server.uploadCount, 1);
      expect(b.rig.files.sent, hasLength(1));
      expect(b.events.last.phase, ImportPhase.paused);
      expect(b.events.last.pausedFor, 'busy');
    });

    test(
      'nothing is attempted early, and it is once the clock passes',
      () async {
        final b = await parked(const Duration(minutes: 10));

        await b.engine.resumePending();
        await b.engine.whenIdle();
        expect(b.server.seen, isEmpty);
        expect(b.rig.files.sent, isEmpty);

        b.rig.clock = b.rig.clock.add(const Duration(minutes: 11));
        await b.engine.resume('b1');
        await b.engine.whenIdle();

        expect((await rows(b, 'b1')).map((r) => r.state), ['done', 'done']);
        expect(b.server.uploadCount, 2);
      },
    );
  });

  group('one run per batch', () {
    test('repeated and concurrent calls start one run', () async {
      await adopt(a, [40, 41]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);

      // The run is held on the wire, so it is still going when the calls return.
      final release = b.server.hold((s) => s.method == 'PATCH');
      final outs = await Future.wait([
        b.engine.resumePending(),
        b.engine.resumePending(),
        b.engine.resumePending(),
      ]);
      await b.server.held!.future;
      release();
      await b.engine.whenIdle();
      final again = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(outs, everyElement({'b1': Submission.queued}));
      expect(
        again,
        isEmpty,
        reason: 'it finished, so there is nothing to join',
      );
      expect(
        b.events
            .where((e) => e.batchId == 'b1' && e.phase == ImportPhase.queued)
            .length,
        1,
        reason: 'one run was started',
      );
      expect(b.server.uploadCount, 2);
      expect(b.server.creationKeys.toSet(), hasLength(2));
      expect(b.server.creationKeys, hasLength(2));
      expect(b.rig.files.sent, hasLength(2));
    });

    test('a confirmed share taken by two calls at once runs once', () async {
      configure(a, [40]);
      await a.intake.gate.confirm(await a.stage());
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);

      await Future.wait([b.engine.resumePending(), b.engine.resumePending()]);
      await b.engine.whenIdle();

      expect(
        b.events
            .where((e) => e.batchId == 'b1' && e.phase == ImportPhase.queued)
            .length,
        1,
      );
      expect(b.server.uploadCount, 1);
      expect(b.rig.files.sent, hasLength(1));
    });

    group(
      'a call that is still taking a share when another one recovers it',
      () {
        // The first call adopts the confirmed share and is held right after it
        // read the items, the second finds the adopted batch and runs it.
        late Harness b;
        late Completer<void> entered;
        late Completer<void> letGo;

        Future<void> held() async {
          configure(a, [40, 41]);
          await a.intake.gate.confirm(await a.stage());
          await a.crash();
          entered = Completer<void>();
          letGo = Completer<void>();
          var first = true;
          b = await boot(
            restartOf: a,
            beforeJoin: (_) async {
              if (!first) return;
              first = false;
              entered.complete();
              await letGo.future;
            },
          );
          addTearDown(b.rig.dispose);
        }

        int count(ImportPhase phase) =>
            b.events.where((e) => e.batchId == 'b1' && e.phase == phase).length;

        test('joins the run the other started: one run, not two', () async {
          await held();
          final release = b.server.hold((s) => s.method == 'PATCH');

          final first = b.engine.resumePending();
          await entered.future;
          final second = await b.engine.resumePending();
          expect(second, {'b1': Submission.queued});
          await b.server.held!.future;
          letGo.complete();
          final out = await first;
          release();
          await b.engine.whenIdle();

          expect(out, {'b1': Submission.queued});
          expect(count(ImportPhase.queued), 1);
          expect(count(ImportPhase.preparing), 1);
          expect(b.server.uploadCount, 2);
          expect(b.rig.files.sent, hasLength(2));
        });

        test(
          'a run that already finished is joined, not started again',
          () async {
            await held();

            final first = b.engine.resumePending();
            await entered.future;
            await b.engine.resumePending();
            await b.engine.whenIdle();
            letGo.complete();
            final out = await first;
            await b.engine.whenIdle();

            expect(out, {'b1': Submission.queued});
            expect(count(ImportPhase.queued), 1);
            expect(count(ImportPhase.preparing), 1);
            expect(b.rig.files.sent, hasLength(2));
          },
        );

        test('a sign-out meanwhile enqueues nothing', () async {
          await held();

          final first = b.engine.resumePending();
          await entered.future;
          await b.engine.signOut();
          letGo.complete();
          final out = await first;
          await b.engine.whenIdle();

          expect(out, {'b1': Submission.refused});
          expect(count(ImportPhase.queued), 0);
          expect(b.engine.current('b1'), isNull);
          expect(b.server.seen, isEmpty);
        });

        test('an epoch that moved meanwhile enqueues nothing', () async {
          await held();

          final first = b.engine.resumePending();
          await entered.future;
          await b.rig.queue.database.customStatement(
            'UPDATE import_scope SET epoch = epoch + 1',
          );
          await b.rig.queue.recoverAfterSignIn();
          letGo.complete();
          final out = await first;
          await b.engine.whenIdle();

          expect(out, {'b1': Submission.refused});
          expect(count(ImportPhase.queued), 0);
          expect(b.engine.current('b1'), isNull);
          expect(b.server.seen, isEmpty);
        });

        test('with nobody else in between, the share is taken once', () async {
          await held();
          letGo.complete();

          final out = await b.engine.resumePending();
          await b.engine.whenIdle();

          expect(out, {'b1': Submission.queued});
          expect(count(ImportPhase.queued), 1);
          expect(b.rig.files.sent, hasLength(2));
        });
      },
    );

    test('a paused run is not started again by a call', () async {
      await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      b.server.loseResponse = (r) => r.method == 'PATCH';

      await b.engine.resumePending();
      await b.engine.whenIdle();
      expect(b.events.last.phase, ImportPhase.paused);
      final requests = b.server.seen.length;
      final again = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(again, isEmpty);
      expect(b.server.seen.length, requests);
    });
  });

  group('staged bytes that are missing or changed', () {
    test('before the plan, hold that item and carry on', () async {
      await adopt(a, [40, 41, 42]);
      final items = await rows(a, 'b1');
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      staged(b, items[1]).deleteSync();
      staged(b, items[2]).writeAsBytesSync(shared(7));

      await b.engine.resumePending();
      await b.engine.whenIdle();

      final after = await rows(b, 'b1');
      expect(after.map((r) => r.state), ['done', 'held', 'held']);
      expect(after[1].reason, 'content_changed');
      expect(after[2].reason, 'content_changed');
      expect(b.server.uploadCount, 1);
      expect(b.rig.files.sent.single.body['blob'], blake3Of(shared(40)));
    });

    test('after the plan, hold that item and upload nothing from it', () async {
      configure(a, [40, 41, 42]);
      a.server.hold((s) => s.method == 'POST');
      await a.engine.submit(await a.stage());
      await a.server.held!.future;
      final items = await rows(a, 'b1');
      expect(items.map((r) => r.state), [
        'uploading',
        'uploading',
        'uploading',
      ]);
      await a.crash();
      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      staged(b, items[1]).deleteSync();
      final other = staged(b, items[2]);
      other.writeAsBytesSync(shared(41));

      await b.engine.resumePending();
      await b.engine.whenIdle();

      final after = await rows(b, 'b1');
      expect(after[0].state, 'done');
      expect(after[1].state, 'held');
      expect(after[1].reason, 'unreadable');
      expect(after[2].state, 'held');
      expect(after[2].reason, 'content_changed');
      expect(b.server.present, {blake3Of(shared(40))});
      expect(b.rig.files.sent, hasLength(1));
    });
  });

  group('work interrupted by a crash', () {
    test(
      'mid-upload, only the rest is done and nothing is sent twice',
      () async {
        configure(a, [40, 41, 42]);
        var creations = 0;
        a.server.hold((s) {
          if (s.headers.containsKey('upload-length')) creations++;
          return s.method == 'PATCH' &&
              creations == 2 &&
              s.headers['upload-offset'] == '8';
        });
        await a.engine.submit(await a.stage());
        await a.server.held!.future;
        expect((await rows(a, 'b1')).map((r) => r.state), [
          'done',
          'uploading',
          'uploading',
        ]);
        final before = a.server.seen.length;
        final linked = a.rig.files.sent.length;
        expect(linked, 1);
        await a.crash();

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        await b.engine.resumePending();
        await b.engine.whenIdle();

        expect((await rows(b, 'b1')).map((r) => r.state), [
          'done',
          'done',
          'done',
        ]);
        expect(b.server.uploadCount, 3, reason: 'no upload is made twice');
        expect(b.rig.files.sent, hasLength(3));
        expect(
          b.rig.files.sent.map((s) => s.body['blob']).toSet(),
          hasLength(3),
          reason: 'the linked item is not linked again',
        );
        final keys = b.server.creationKeys;
        expect(
          keys.where((k) => k == keys.first),
          hasLength(1),
          reason: 'the first item is not created again',
        );
        final chunks = [
          for (final r in b.server.seen)
            if (r.method == 'PATCH') '${r.path} ${r.headers['upload-offset']}',
        ];
        expect(
          chunks.toSet(),
          hasLength(chunks.length),
          reason: 'no chunk twice',
        );
        expect(
          b.server.seen.skip(before).where((r) => r.method == 'PATCH'),
          isNotEmpty,
        );
        expect(b.rig.plannerServer.lookups, isEmpty);
      },
    );
  });
}

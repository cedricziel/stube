// A cold start takes up work the person already confirmed (photos-share-import 4.3): through
// `ImportSession.open` and nowhere else, never before the account's sign-out cleanup is done,
// never across an account, household or generation, never without eligibility, and never on
// mobile data the person did not allow. Real queue file, real staged copies, a fake server that
// counts what it is sent; the "previous run" is a real session that confirmed and stopped.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart' show ConfirmedChoices;
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'composition_support.dart' show CompositionWire, compSession;
import 'share_intake_support.dart' show FakeBridge;

void main() {
  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late AccountScope scope;
  late FakeBridge bridge;
  late CompositionWire wire;
  late ImportSessionStamp? stamp;
  late NetworkLink link;
  late bool moduleOn;
  late int writerOpens;
  late List<ImportSession> made;
  late List<ImportQueue> writers;
  void Function()? onEligibility;
  var batches = 0;

  ImportSessionStamp stampOf(String household, {int generation = 3}) =>
      ImportSessionStamp(
        scope: scope,
        household: household,
        tokenGeneration: generation,
        aclEpoch: 0,
      );

  ImportSession make({
    Future<void> Function()? onWriter,
    Duration stopWait = const Duration(milliseconds: 200),
    Directory? folder,
  }) {
    final s = ImportSession(
      session: session,
      durable: folder ?? durable,
      scope: scope,
      stamp: () => stamp,
      bridge: bridge,
      httpClient: wire,
      conditions: () async =>
          DeviceConditions(network: NetworkState(link: link)),
      freeSpace: (_) async => 1 << 40,
      onAuthenticationFailure: (_) async {},
      photosModuleOn: (_) {
        onEligibility?.call();
        return moduleOn;
      },
      openWriter: (executor, scope, {conditions}) async {
        writerOpens++;
        await onWriter?.call();
        final q = await ImportQueue.open(
          executor,
          scope,
          conditions: conditions,
        );
        writers.add(q);
        return q;
      },
      stopWait: stopWait,
      conditionsEvery: const Duration(milliseconds: 20),
      watchEvery: const Duration(milliseconds: 10),
      newBatchId: () => 'b${++batches}',
    );
    made.add(s);
    return s;
  }

  setUp(() async {
    final m = await compSession((_) async => throw StateError('no refresh'));
    session = m.$1;
    scratch = m.$2;
    durable = Directory('${scratch.path}/durable');
    scope = backupScopeFor(session.record.server, session.record.accountId);
    bridge = FakeBridge()
      ..items = 1
      ..declared[0] = 40
      ..active = NativeShare(shareId: 1, itemCount: 1);
    wire = CompositionWire();
    stamp = stampOf('h1');
    link = NetworkLink.wifi;
    moduleOn = true;
    writerOpens = 0;
    made = [];
    writers = [];
    onEligibility = null;
    batches = 0;
  });

  tearDown(() async {
    for (final s in made) {
      await s.end();
    }
    await bridge.dispose();
    await scratch.delete(recursive: true);
  });

  // The landing folder the fake server knows, as an earlier run of the app would have recorded it.
  Future<void> landing(ImportSession s, {String household = 'h1'}) =>
      s.queue!.recordLandingFolder(
        owner: scope,
        householdId: household,
        folderId: wire.folder,
        name: 'Shared to Stube',
        now: DateTime.now().toUtc(),
      );

  // A run of the app that staged a share and confirmed it, then stopped before anything ran.
  Future<void> confirmedThenStopped({
    String household = 'h1',
    bool confirm = true,
    bool cellular = false,
  }) async {
    final before = stamp;
    stamp = stampOf(household);
    bridge.active = NativeShare(shareId: 1, itemCount: 1);
    final previous = make();
    final comp = (await previous.open())!;
    await landing(previous, household: household);
    final out = await comp.intake.stage(
      bridge.active!,
      EligibleAccount(scope: scope, household: household),
      stamp!.tokenGeneration,
    );
    expect(out, isA<Staged>());
    if (confirm) {
      final share = (out as Staged).share;
      await comp.intake.confirm(
        share,
        choices: cellular
            ? ConfirmedChoices(
                scope: scope,
                batchId: share.batchId,
                householdId: household,
                epoch: previous.queue!.epoch,
                cellular: true,
              )
            : null,
      );
    }
    await previous.end();
    stamp = before;
  }

  // What the server was sent that carries bytes or makes a file.
  int sends() => [
    for (final r in wire.log)
      if (r.method != 'GET') r,
  ].length;

  // The queue file of the account, read apart from the session under test.
  Future<List<ImportItemRow>> itemsOf(String batch) async {
    final q = await ImportQueue.open(
      NativeDatabase(importQueueFileFor(durable)),
      scope,
    );
    try {
      return await q.items(batch);
    } finally {
      await q.close();
    }
  }

  int stagedFiles() => Directory('${durable.path}/import/staging').existsSync()
      ? Directory('${durable.path}/import/staging')
            .listSync(recursive: true)
            .whereType<File>()
            .length
      : 0;

  group('a cold start takes up what the person confirmed', () {
    test(
      'runs it once, and a later start finds nothing left to send',
      () async {
        await confirmedThenStopped();
        expect(sends(), 0, reason: 'the stopped run sent nothing');

        final start = make();
        final comp = (await start.open())!;
        await comp.engine.whenIdle();

        expect(comp.engine.current('b1')?.phase, ImportPhase.done);
        final once = sends();
        expect(once, greaterThan(0));
        expect(
          await start.open(),
          same(comp),
          reason: 'open again resumes nothing',
        );
        await comp.engine.whenIdle();
        expect(sends(), once);

        await start.end();
        final next = make();
        await (await next.open())!.engine.whenIdle();
        expect(sends(), once, reason: 'a finished batch is not sent again');
      },
    );

    test(
      'nothing is taken up before open: a session alone does nothing',
      () async {
        await confirmedThenStopped();

        final start = make();
        await start.read();

        expect(sends(), 0);
        expect(writerOpens, 1, reason: 'only the stopped run opened a writer');
        expect(start.composition, isNull);
      },
    );

    test('taking it up while it runs joins the run: it is sent once', () async {
      await confirmedThenStopped();
      final release = wire.upload.hold((r) => r.method == 'PATCH');

      final start = make();
      final comp = (await start.open())!;
      await wire.upload.held!.future;
      final again = await comp.engine.resumePending();
      release();
      await comp.engine.whenIdle();

      expect(again['b1'], Submission.queued);
      expect(wire.upload.uploadCount, 1);
      expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
    });

    test(
      'a share the person never confirmed is not run, and keeps its copies',
      () async {
        await confirmedThenStopped(confirm: false);
        final copies = stagedFiles();
        expect(copies, greaterThan(0));

        final start = make();
        final comp = (await start.open())!;
        await comp.engine.whenIdle();

        expect(sends(), 0);
        expect(stagedFiles(), copies);
      },
    );

    test(
      'work confirmed for another household is parked: nothing is sent',
      () async {
        await confirmedThenStopped(household: 'h2');

        final start = make();
        final comp = (await start.open())!;
        await comp.engine.whenIdle();

        expect(sends(), 0);
        expect(comp.engine.current('b1'), isNull);
        expect((await itemsOf('b1')).single.state, 'staged');
      },
    );

    test(
      'another account\'s queue file is not opened, run or changed',
      () async {
        final other = backupScopeFor(session.record.server, 'someone-else');
        final file = importQueueFileFor(durable)
          ..parent.createSync(recursive: true);
        final seeded = await ImportQueue.open(NativeDatabase(file), other);
        final at = DateTime.utc(2026, 1, 1);
        await seeded.createBatch(
          id: 'b1',
          owner: other,
          householdId: 'h1',
          createdAt: at,
          confirmedAt: at,
        );
        await seeded.close();
        final bytes = file.readAsBytesSync();

        final start = make();
        expect(await start.open(), isNull);

        expect(sends(), 0);
        expect(file.readAsBytesSync(), bytes);
      },
    );

    test('work of a generation that signed out is not brought back', () async {
      await confirmedThenStopped();
      await ImportSignOut(durable: durable, scope: scope).run();

      final start = make();
      final comp = await start.open();
      await comp?.engine.whenIdle();

      expect(sends(), 0);
    });

    test('a session with no binding, or one that loses it while the queue opens, resumes nothing', () async {
      await confirmedThenStopped();
      final writers = writerOpens;

      stamp = null;
      expect(await make().open(), isNull);
      expect(writerOpens, writers, reason: 'no writer for an unbound session');

      stamp = stampOf('h1');
      final losing = make(onWriter: () async => stamp = null);
      expect(await losing.open(), isNull);

      expect(sends(), 0);
      stamp = stampOf('h1');
      expect((await itemsOf('b1')).single.state, 'staged');
    });

    test('with the Photos module off nothing is taken up', () async {
      await confirmedThenStopped();
      moduleOn = false;

      final start = make();
      final comp = (await start.open())!;
      await comp.engine.whenIdle();

      expect(sends(), 0);
      expect(comp.engine.current('b1'), isNull);
    });

    test('a sign-out that is still owed and cannot finish blocks it', () async {
      await confirmedThenStopped();
      expect(await recordSignOutIntent(durable), isNotNull);
      // A staged entry that cannot be removed: the cleanup cannot finish.
      final batch = Directory('${durable.path}/import/staging')
          .listSync(recursive: true)
          .whereType<Directory>()
          .firstWhere((d) => d.path.endsWith('/b1'));
      final stuck = Directory('${batch.path}/stuck')..createSync();
      File('${stuck.path}/f').writeAsStringSync('x');
      await Process.run('chmod', ['555', stuck.path]);
      addTearDown(() => Process.run('chmod', ['755', stuck.path]));

      final start = make();
      expect(await start.open(), isNull);

      expect(sends(), 0);
      expect(importSignOutPending(durable), isTrue);
    });

    test('a sign-out begun while the queue opens stops the resume', () async {
      await confirmedThenStopped();

      final start = make(onWriter: () async => recordSignOutIntent(durable));
      final comp = await start.open();
      await comp?.engine.whenIdle();

      expect(sends(), 0);
      expect(importSignOutPending(durable), isTrue);
    });

    test('a sign-out that arrives while the eligibility answer is awaited stops every send', () async {
      await confirmedThenStopped();
      final s = make();
      // The marker lands on disk inside the eligibility answer, before the resume goes on.
      onEligibility = () =>
          File(importSignOutIntentFor(durable).path)
              .writeAsStringSync('{"version":1,"epoch":null,"id":"arrived"}');

      expect(await s.open(), isNull);

      expect(sends(), 0, reason: 'nothing was sent or submitted');
      expect(s.composition, isNull);
      expect((await itemsOf('b1')).every((i) => i.state != 'done'), isTrue);
      expect(importSignOutPending(durable), isTrue);
    });

    test(
      'on mobile data the person did not allow it waits and sends nothing',
      () async {
        await confirmedThenStopped();
        link = NetworkLink.cellular;

        final start = make();
        final comp = (await start.open())!;
        await comp.engine.whenIdle();

        expect(wire.log, isEmpty, reason: 'not one request was made');
        expect(comp.engine.current('b1')?.phase, isNot(ImportPhase.done));
        expect((await itemsOf('b1')).single.state, 'staged');
      },
    );

    test('the same work goes out on Wi-Fi, and on mobile data once the person allowed it', () async {
      await confirmedThenStopped();
      await (await make().open())!.engine.whenIdle();
      final onWifi = sends();
      expect(onWifi, greaterThan(0));

      // The person allowed mobile data when confirming: that choice, and only it, sends.
      wire = CompositionWire();
      await durable.delete(recursive: true);
      batches = 0;
      await confirmedThenStopped(cellular: true);
      link = NetworkLink.cellular;
      await (await make().open())!.engine.whenIdle();

      expect(sends(), onWifi);
    });
  });

  group('a second share', () {
    // The batches the engine works on at once, read from its own progress.
    Set<String> working(ForegroundImport engine, void Function(int) peak) {
      final active = <String>{};
      engine.progress.listen((e) {
        const live = {
          ImportPhase.preparing,
          ImportPhase.planning,
          ImportPhase.sending,
        };
        if (live.contains(e.phase)) {
          active.add(e.batchId);
        } else {
          active.remove(e.batchId);
        }
        peak(active.length);
      });
      return active;
    }

    Future<StagedShare> stageShare(ImportSession s, int shareId) async {
      bridge.active = NativeShare(shareId: shareId, itemCount: 1);
      final out = await s.composition!.intake.stage(
        bridge.active!,
        EligibleAccount(scope: scope, household: 'h1'),
        stamp!.tokenGeneration,
      );
      return (out as Staged).share;
    }

    test(
      'joins the queue behind the running one and runs after it finishes',
      () async {
        final s = make();
        final comp = (await s.open())!;
        await landing(s);
        var peak = 0;
        working(comp.engine, (n) => peak = n > peak ? n : peak);
        final release = wire.upload.hold((r) => r.method == 'PATCH');

        expect(
          await comp.engine.submit(await stageShare(s, 1)),
          Submission.queued,
        );
        await wire.upload.held!.future;
        expect(comp.engine.current('b1')?.phase, ImportPhase.sending);
        bridge.items = 1;
        expect(
          await comp.engine.submit(await stageShare(s, 2)),
          Submission.queued,
        );

        expect(comp.engine.current('b2')?.phase, ImportPhase.queued);
        expect(wire.log.where((r) => r.path.contains('b2')).isEmpty, isTrue);
        release();
        await comp.engine.whenIdle();

        expect(comp.engine.current('b1')?.phase, ImportPhase.done);
        expect(comp.engine.current('b2')?.phase, ImportPhase.done);
        expect(peak, 1, reason: 'never two batches at once');
      },
    );

    test('a share that is already running and is submitted again is not run twice: each file once, one batch at a time', () async {
      final s = make();
      final comp = (await s.open())!;
      await landing(s);
      var peak = 0;
      working(comp.engine, (n) => peak = n > peak ? n : peak);
      final release = wire.upload.hold((r) => r.method == 'PATCH');
      final share = await stageShare(s, 1);

      expect(await comp.engine.submit(share), Submission.queued);
      await wire.upload.held!.future;
      expect(
        await comp.engine.submit(share),
        Submission.refused,
        reason: 'a running share is not adopted a second time',
      );
      expect(await comp.engine.resumePending(), {'b1': Submission.queued});
      release();
      await comp.engine.whenIdle();

      expect(comp.engine.current('b1')?.phase, ImportPhase.done);
      expect(wire.upload.uploadCount, 1);
      expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
      expect(peak, 1);
    });

    test('runs after the first one was cancelled', () async {
      final s = make();
      final comp = (await s.open())!;
      await landing(s);
      var peak = 0;
      working(comp.engine, (n) => peak = n > peak ? n : peak);
      final release = wire.upload.hold((r) => r.method == 'PATCH');

      await comp.engine.submit(await stageShare(s, 1));
      await wire.upload.held!.future;
      await comp.engine.submit(await stageShare(s, 2));
      expect(comp.engine.current('b2')?.phase, ImportPhase.queued);

      await comp.engine.cancel('b1');
      release();
      await comp.engine.whenIdle();

      expect(comp.engine.current('b1')?.phase, ImportPhase.cancelled);
      expect(comp.engine.current('b2')?.phase, ImportPhase.done);
      expect(peak, 1);
    });

    test('a session that replaces an ending one waits for its teardown: one engine per account', () async {
      final first = make();
      final comp = (await first.open())!;
      await landing(first);
      final release = wire.upload.hold((r) => r.method == 'PATCH');
      await comp.engine.submit(await stageShare(first, 1));
      await wire.upload.held!.future;
      final order = <String>[];

      final ending = first.end().then((_) => order.add('first ended'));
      final second = make(onWriter: () async => order.add('second writer'));
      final opening = second.open();
      await pumpEventQueue();
      expect(
        order,
        isEmpty,
        reason: 'the second import waits for the first to end',
      );

      release();
      await ending;
      expect(await opening, isNotNull);
      expect(order, ['first ended', 'second writer']);
    });
  });

  group('a fence left by a sign-out whose marker could not be stored', () {
    tearDown(() {
      signOutIntentFault = null;
      forgetUnrecordedSignOutIntents();
    });

    test('a restart resumes and sends nothing until the cleanup is done, then works normally', () async {
      await confirmedThenStopped();
      // Only the marker's storage fails: the queue file still takes the fence.
      signOutIntentFault = (op) async {
        if (op == 'write') throw StateError(op);
      };
      final first = await ImportSignOut(durable: durable, scope: scope).run();
      expect(first.state, ImportSignOutState.owed);

      // The restart: memory is gone, storage works again, nothing is owed by a marker.
      forgetUnrecordedSignOutIntents();
      signOutIntentFault = null;
      expect(importSignOutPending(durable), isFalse);
      final restarted = make();
      expect(
        await restarted.open(),
        isNull,
        reason: 'the account is fenced: no writer, no resume',
      );
      expect(sends(), 0);
      expect(restarted.queue, isNull);

      // The cleanup completes: the fence is lifted with the generation, nothing is sent.
      final cleaned = await ImportSignOut(
        durable: durable,
        scope: scope,
      ).finishOwed();
      expect(cleaned.state, ImportSignOutState.clean);
      expect(sends(), 0);

      // New confirmed work of the next generation resumes normally, once.
      await confirmedThenStopped();
      final next = make();
      final comp = (await next.open())!;
      await comp.engine.whenIdle();
      expect(comp.engine.current('b2')?.phase, ImportPhase.done);
      expect(wire.upload.uploadCount, 1);
      expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
    });
  });

  group('the teardown lane of one account folder', () {
    // A first import whose teardown is held by a PATCH that does not return.
    Future<(ImportSession, Future<void>, void Function())>
    heldTeardown() async {
      final first = make(stopWait: const Duration(minutes: 5));
      final comp = (await first.open())!;
      await landing(first);
      final release = wire.upload.holdForTheTest((r) => r.method == 'PATCH');
      bridge.active = NativeShare(shareId: 1, itemCount: 1);
      final out = await comp.intake.stage(
        bridge.active!,
        EligibleAccount(scope: scope, household: 'h1'),
        stamp!.tokenGeneration,
      );
      await comp.engine.submit((out as Staged).share);
      await wire.upload.held!.future;
      return (first, first.end(), release);
    }

    test('one that ended unopened does not let a later import past a teardown still going', () async {
      final (_, ending, release) = await heldTeardown();
      final unopened = make();
      await unopened.end();
      final order = <String>[];
      final third = make(onWriter: () async => order.add('third writer'));
      final opening = third.open();
      await pumpEventQueue();
      expect(
        order,
        isEmpty,
        reason: 'the third import waits for the first one too',
      );
      final opensWhileHeld = writerOpens;

      release();
      await ending;
      expect(await opening, isNotNull);
      expect(order, ['third writer']);
      expect(opensWhileHeld, 1, reason: 'only the first import had a writer');
    });

    test(
      'a teardown that finishes first leaves the one still held in the way',
      () async {
        final (_, ending, release) = await heldTeardown();
        // The second import's teardown is going on when the third one opens, and is over first.
        final second = make(stopWait: const Duration(milliseconds: 20));
        final secondOpening = second.open();
        final secondEnding = second.end();
        final order = <String>[];
        final third = make(onWriter: () async => order.add('third writer'));
        final opening = third.open();
        await secondEnding;
        await pumpEventQueue();
        expect(order, isEmpty, reason: 'the first teardown is still held');

        release();
        await ending;
        expect(await secondOpening, isNull);
        expect(await opening, isNotNull);
        expect(order, ['third writer']);
      },
    );

    test('another folder does not wait for a teardown that is held', () async {
      final (_, ending, release) = await heldTeardown();
      final other = Directory('${scratch.path}/durable-other');
      final elsewhere = make(folder: other);

      expect(await elsewhere.open(), isNotNull);
      expect(writerOpens, 2);

      release();
      await ending;
    });

    test('each teardown leaves the lane when it is over', () async {
      expect(ImportSession.teardownsGoingOn, 0);
      final (_, ending, release) = await heldTeardown();
      final unopened = make();
      await unopened.end();
      expect(ImportSession.teardownsGoingOn, 1);

      release();
      await ending;
      expect(ImportSession.teardownsGoingOn, 0);
    });
  });

  group('a resume that fails or is overtaken leaves nothing behind', () {
    Future<bool> usable(ImportQueue q) async {
      try {
        await q.batches();
        return true;
      } on Object {
        return false;
      }
    }

    test('an eligibility answer that throws closes the queue and keeps no composition', () async {
      await confirmedThenStopped();
      final s = make();
      onEligibility = () => throw StateError('eligibility unavailable');

      await expectLater(s.open(), throwsA(isA<StateError>()));
      expect(writers, hasLength(2), reason: 'the earlier run and this one');
      expect(
        await usable(writers.last),
        isFalse,
        reason: 'the queue is closed',
      );
      expect(s.composition, isNull);
      expect(s.queue, isNull);

      onEligibility = null;
      final comp = await s.open();
      expect(comp, isNotNull);
      expect(writers, hasLength(3), reason: 'a fresh queue was opened');
      expect(await usable(s.queue!), isTrue);
      expect(identical(s.queue, writers[1]), isFalse);
      await comp!.engine.whenIdle();
      expect(comp.engine.current('b1')?.phase, ImportPhase.done);
    });

    test('the session ending while the resume looks leaves nothing', () async {
      await confirmedThenStopped();
      final s = make();
      onEligibility = () => unawaited(s.end());

      expect(await s.open(), isNull);
      expect(
        await usable(writers.last),
        isFalse,
        reason: 'the queue is closed',
      );
      expect(s.composition, isNull);
      expect(sends(), 0, reason: 'nothing was run');
      expect(await s.open(), isNull, reason: 'an ended import stays ended');
    });

    test(
      'a binding that changes while the resume looks leaves nothing',
      () async {
        await confirmedThenStopped();
        final s = make();
        onEligibility = () => stamp = stampOf('h2');

        expect(await s.open(), isNull);
        expect(
          await usable(writers.last),
          isFalse,
          reason: 'the queue is closed',
        );
        expect(s.composition, isNull);
        expect(s.queue, isNull);
        expect(sends(), 0, reason: 'nothing was run for the old binding');

        onEligibility = null;
        final comp = await s.open();
        expect(comp, isNotNull, reason: 'the new binding gets its own import');
        expect(await usable(s.queue!), isTrue);
      },
    );

    test('concurrent opens share one attempt: one resume, one send', () async {
      await confirmedThenStopped();
      final s = make();

      final results = await Future.wait([s.open(), s.open(), s.open()]);
      expect(results.every((c) => identical(c, results.first)), isTrue);
      expect(results.first, isNotNull);
      await results.first!.engine.whenIdle();

      expect(writerOpens, 2, reason: 'the earlier run and this one');
      expect(wire.upload.uploadCount, 1);
      expect(wire.where('POST', '/api/files/v1/files'), hasLength(1));
    });
  });
}

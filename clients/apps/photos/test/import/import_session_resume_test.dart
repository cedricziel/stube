// A cold start takes up work the person already confirmed (photos-share-import 4.3): through
// `ImportSession.open` and nowhere else, never before the account's sign-out cleanup is done,
// never across an account, household or generation, never without eligibility, and never on
// mobile data the person did not allow. Real queue file, real staged copies, a fake server that
// counts what it is sent; the "previous run" is a real session that confirmed and stopped.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_gate.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/import_sign_out.dart';
import 'package:photos/import/import_sign_out_intent.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart'
    show
        ConfirmedChoices,
        IncomingItem,
        ShareStaged,
        StagingArea,
        StagingBatch,
        StagingBounds;
import 'package:photos/sign_out_import_hook.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;

import 'composition_support.dart' show CompositionWire, compSession;
import 'other_engine_support.dart';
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
  late AccountSelection ledger;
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
    StagingBounds bounds = const StagingBounds(),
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
      ledger: ledger,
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
      bounds: bounds,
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
    ledger = AccountSelection(File('${scratch.path}/selection.json'));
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

  group('a start sweeps what an earlier run left behind', () {
    Directory stagingOf() => Directory(
      '${durable.path}/$importQueueFolderName/$importStagingFolderName',
    );

    // A leftover as a killed run makes it: a staged batch whose lease nobody renews.
    Future<StagingArea> area() async => StagingArea(
      root: stagingOf(),
      scope: scope,
      freeSpace: () async => 1 << 40,
    );

    Future<void> staleLease(StagingBatch batch, Duration age) =>
        File('${batch.directory.path}/lease').writeAsString(
          '${DateTime.now().subtract(age).toUtc().millisecondsSinceEpoch}',
        );

    test('a share that was copied or half copied when the app was killed is deleted, and no longer counts against the cap', () async {
      final leftovers = await area();
      final copied = await leftovers.beginBatch('killed-1');
      File('${copied.directory.path}/s0').writeAsStringSync('x' * 4096);
      final waiting = await leftovers.beginBatch('killed-2');
      File('${waiting.directory.path}/s0').writeAsStringSync('y' * 4096);
      await staleLease(copied, const Duration(minutes: 30));
      await staleLease(waiting, const Duration(minutes: 30));
      expect(await leftovers.stagedBytes(), 8192);
      // What an earlier engine left: this isolate made none of it.
      StagingArea.forgetBatchesMadeHere();

      final start = make();
      expect(await start.open(), isNotNull);

      expect(await leftovers.batch('killed-1'), isNull);
      expect(await leftovers.batch('killed-2'), isNull);
      expect(await leftovers.stagedBytes(), 0);
    });

    Future<void> stagedSheet(StagingArea leftovers) async {
      final staged = await leftovers.stageShare('sheet', [
        IncomingItem(
          id: 's0',
          displayName: 'a.jpg',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 4,
          open: () => Stream.value([1, 2, 3, 4]),
        ),
      ]);
      expect(staged, isA<ShareStaged>());
    }

    test(
      'a share that waited on its sheet when the app was killed is deleted too',
      () async {
        final leftovers = await area();
        await stagedSheet(leftovers);
        await staleLease(
          (await leftovers.batch('sheet'))!,
          const Duration(minutes: 30),
        );
        StagingArea.forgetBatchesMadeHere();

        expect(await make().open(), isNotNull);

        expect(await leftovers.batch('sheet'), isNull);
      },
    );

    test('a sheet that this engine shows is left alone when a second session opens', () async {
      final leftovers = await area();
      await stagedSheet(leftovers);
      await staleLease(
        (await leftovers.batch('sheet'))!,
        const Duration(hours: 2),
      );
      // Made by this isolate and not forgotten: the sheet is up.

      expect(await make().open(), isNotNull);

      expect(await leftovers.batch('sheet'), isNotNull);
      StagingArea.forgetBatchesMadeHere();
    });

    test(
      'when the queue cannot say which batches are its own, nothing is deleted',
      () async {
        final leftovers = await area();
        final copied = await leftovers.beginBatch('killed');
        await staleLease(copied, const Duration(hours: 2));
        StagingArea.forgetBatchesMadeHere();

        await sweepStagingAtStart(
          leftovers,
          () async => throw StateError('the queue is unreadable'),
        );

        expect(await leftovers.batch('killed'), isNotNull);
      },
    );

    test(
      'a copy this isolate is making is left alone, whatever its lease',
      () async {
        final leftovers = await area();
        final running = await leftovers.beginBatch('running');
        File('${running.directory.path}/s0').writeAsStringSync('z' * 100);

        final start = make();
        expect(await start.open(), isNotNull);

        expect(await leftovers.batch('running'), isNotNull);
      },
    );

    test('the copy of an engine that died seconds ago is deleted, so a new share fits the cap', () async {
      const bounds = StagingBounds(maxBytes: 100);
      final leftovers = StagingArea(
        root: stagingOf(),
        scope: scope,
        bounds: bounds,
        freeSpace: () async => 1 << 40,
      );
      // The activity was recreated: the old engine's copy is a few seconds old and holds most
      // of the room, which the new share would need.
      final dead = await leftovers.beginBatch('dead');
      File('${dead.directory.path}/s0').writeAsStringSync('x' * 80);
      await staleLease(dead, const Duration(seconds: 5));
      StagingArea.forgetBatchesMadeHere();
      expect(
        await leftovers.stageShare('first', [
          IncomingItem(
            id: 's0',
            displayName: 'a.jpg',
            mediaType: 'image/jpeg',
            part: 'single',
            size: 60,
            open: () => Stream.value(List<int>.filled(60, 1)),
          ),
        ]),
        isA<ShareStaged>().having((r) => r.staged, 'staged', isEmpty),
        reason:
            'before the start the dead copy still counts: the item is left out',
      );
      await leftovers.deleteBatch('first');

      expect(await make(bounds: bounds).open(), isNotNull);

      expect(await leftovers.batch('dead'), isNull);
      expect(await leftovers.stagedBytes(), 0);
      expect(
        await leftovers.stageShare('second', [
          IncomingItem(
            id: 's0',
            displayName: 'a.jpg',
            mediaType: 'image/jpeg',
            part: 'single',
            size: 60,
            open: () => Stream.value(List<int>.filled(60, 1)),
          ),
        ]),
        isA<ShareStaged>().having((r) => r.staged, 'staged', hasLength(1)),
      );
      StagingArea.forgetBatchesMadeHere();
    });

    test('a batch the queue has a row for is kept, and one without a row is deleted', () async {
      final file = importQueueFileFor(durable)
        ..parent.createSync(recursive: true);
      final seeded = await ImportQueue.open(NativeDatabase(file), scope);
      final at = DateTime.utc(2026, 1, 1);
      await seeded.createBatch(
        id: 'owned',
        owner: scope,
        householdId: 'h1',
        createdAt: at,
      );
      await seeded.close();
      final leftovers = await area();
      final owned = await leftovers.beginBatch('owned');
      final orphan = await leftovers.beginBatch('orphan');
      File('${owned.directory.path}/s0').writeAsStringSync('x' * 10);
      File('${orphan.directory.path}/s0').writeAsStringSync('y' * 10);
      await staleLease(owned, const Duration(minutes: 30));
      await staleLease(orphan, const Duration(minutes: 30));
      StagingArea.forgetBatchesMadeHere();

      expect(await make().open(), isNotNull);

      expect(await leftovers.batch('owned'), isNotNull);
      expect(await leftovers.batch('orphan'), isNull);
    });

    test('a batch the person confirmed is kept for the resume', () async {
      final leftovers = await area();
      final staged = await leftovers.stageShare('c1', [
        IncomingItem(
          id: 's0',
          displayName: 'a.jpg',
          mediaType: 'image/jpeg',
          part: 'single',
          size: 4,
          open: () => Stream.value([1, 2, 3, 4]),
        ),
      ]);
      expect(staged, isA<ShareStaged>());
      final batch = (await leftovers.batch('c1'))!;
      await batch.confirm(householdId: 'h1');
      await staleLease(batch, const Duration(days: 3));

      final start = make();
      expect(await start.open(), isNotNull);

      expect(await leftovers.batch('c1'), isNotNull);
    });
  });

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

    test('a run that outlives the bounded wait keeps the account owned until it is idle', () async {
      final first = make();
      final comp = (await first.open())!;
      await landing(first);
      final release = wire.upload.hold((r) => r.method == 'PATCH');
      await comp.engine.submit(await stageShare(first, 1));
      await wire.upload.held!.future;
      final other = await OtherEngine.start();

      await first.end();

      expect(
        await other.call('acquire', durable),
        'busy',
        reason: 'the run is still in flight: another engine must not take the account',
      );
      release();
      await comp.engine.whenIdle();
      var answer = 'busy';
      for (var i = 0; i < 100 && answer != 'acquired'; i++) {
        answer = await other.call('acquire', durable);
        if (answer != 'acquired') {
          await Future<void>.delayed(const Duration(milliseconds: 20));
        }
      }
      expect(answer, 'acquired');
      await other.kill();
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

  // --- the sign-out ledger gate -------------------------------------------------------------

  String key() => session.record.accountKey;
  String origin() => canonicalOrigin(session.record.server).toString();

  // An attempt of the account in the ledger, ended as [status] ([cleaned]: the import cleanup was
  // acknowledged with it). The marker the sign-out left is consumed by a later sign-in, as the
  // app does, so only the ledger remembers.
  Future<SignOutRecoveryAttempt> attempted(
    SignOutCause cause, {
    SignOutRecoveryStatus? status = SignOutRecoveryStatus.completed,
    bool cleaned = false,
  }) async {
    final a = await ledger.beginSignOut(key(), origin(), cause: cause);
    if (status != null) {
      await ledger.updateSignOutStatus(
        a,
        status,
        importCleaned: cleaned,
        covered: cleaned ? await ledger.openEntries(key()) : const {},
      );
    }
    return a;
  }

  Future<bool> acknowledged(String attemptId) async =>
      (await AccountSelection(
        File('${scratch.path}/selection.json'),
      ).load()).signOutAttempts[attemptId]?.acknowledged ??
      true;

  String queueBytes() => importQueueFileFor(durable).existsSync()
      ? importQueueFileFor(durable).readAsBytesSync().join(',')
      : '';

  group('the sign-out ledger gate', () {
    test('clean: no attempt, an acknowledged one, or an old file with fences and no import data', () async {
      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: key(),
          ledger: ledger,
        ),
        ImportGate.clean,
      );

      await attempted(SignOutCause.explicit, cleaned: true);
      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: key(),
          ledger: ledger,
        ),
        ImportGate.clean,
      );

      // An older file: historical fences, no ledger, and nothing of an import on disk.
      File('${scratch.path}/selection.json').writeAsStringSync(
        '{"account":"x","signOutFences":{"${key()}":"old-attempt"}}',
      );
      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: key(),
          ledger: ledger,
        ),
        ImportGate.clean,
        reason: 'nobody is locked out by history alone',
      );
      expect(
        Directory('${durable.path}/import').existsSync(),
        isFalse,
        reason: 'and nothing is created',
      );
      final comp = await make().open();
      expect(comp, isNotNull);
    });

    test('an old file with fences and import data is unknown history: nothing opens and nothing is deleted', () async {
      await confirmedThenStopped();
      File('${scratch.path}/selection.json').writeAsStringSync(
        '{"account":"x","signOutFences":{"${key()}":"old-attempt"}}',
      );
      final bytes = queueBytes();
      final staged = stagedFiles();
      final opens = writerOpens;

      expect(await make().open(), isNull);

      expect(writerOpens, opens, reason: 'no writer');
      expect(sends(), 0);
      expect(queueBytes(), bytes);
      expect(stagedFiles(), staged);
    });

    // Two entries of one attempt id that say different things have no winner, whichever comes
    // first in the file: with import data nothing opens, sends or is deleted; with none the
    // conflict is settled like other unknown history.
    String conflictingFile(bool completedFirst) {
      Map<String, Object?> entry(String outcome) => {
        'attemptId': 'X',
        'accountKey': key(),
        'server': 'https://home.example.org',
        'cause': 'explicit',
        'outcome': outcome,
      };
      final entries = [entry('completed'), entry('begun')];
      return jsonEncode({
        'account': 'x',
        'signOutAttempts': completedFirst ? entries : entries.reversed.toList(),
      });
    }

    for (final completedFirst in [true, false]) {
      test(
        'conflicting entries of one id and import data: nothing opens, sends or is deleted (${completedFirst ? 'the owed one first' : 'the owed one last'})',
        () async {
          await confirmedThenStopped();
          File('${scratch.path}/selection.json')
              .writeAsStringSync(conflictingFile(completedFirst));
          final bytes = queueBytes();
          final staged = stagedFiles();
          final opens = writerOpens;

          expect(await make().open(), isNull);

          expect(writerOpens, opens, reason: 'no writer');
          expect(sends(), 0);
          expect(queueBytes(), bytes);
          expect(stagedFiles(), staged);
        },
      );
    }

    test('conflicting entries of one id and no import data: settled, nobody is locked out and nothing is created', () async {
      File('${scratch.path}/selection.json')
          .writeAsStringSync(conflictingFile(true));

      expect(
        await settleImportGate(
          durable: durable,
          scope: scope,
          accountKey: key(),
          ledger: ledger,
        ),
        ImportGate.clean,
      );

      expect(Directory('${durable.path}/import').existsSync(), isFalse);
      expect((await ledger.read(key(), hasData: true)).gate, ImportGate.clean);
    });

    test('owedExplicit: the cleanup first, then the acknowledgement, then new work', () async {
      await confirmedThenStopped();
      final owed = await attempted(SignOutCause.explicit);
      expect(stagedFiles(), greaterThan(0));
      var stagedAtWriter = -1;
      var ackedAtWriter = false;

      final s = make(
        onWriter: () async {
          stagedAtWriter = stagedFiles();
          ackedAtWriter = await acknowledged(owed.attemptId);
        },
      );
      final comp = await s.open();

      expect(comp, isNotNull);
      expect(
        stagedAtWriter,
        0,
        reason: 'the old bytes were gone before a writer opened',
      );
      expect(
        ackedAtWriter,
        isTrue,
        reason: 'acknowledged before a writer opened',
      );
      expect(sends(), 0, reason: 'nothing of the old work was sent');
      expect(await comp!.engine.resumePending(), isEmpty);

      await s.end();
      await confirmedThenStopped();
      final next = make();
      final again = (await next.open())!;
      await again.engine.whenIdle();
      expect(wire.upload.uploadCount, 1, reason: 'new work goes out normally');
    });

    test('an acknowledgement that cannot be written keeps the gate shut; a retry cleans old-only data again and acknowledges', () async {
      await confirmedThenStopped();
      final owed = await attempted(SignOutCause.explicit);
      var failWrites = true;
      ledger = AccountSelection(
        File('${scratch.path}/selection.json'),
        log: (_) {},
        writeFile: (f, c) async {
          if (failWrites) throw StateError('disk');
          await writeSelectionFile(f, c);
        },
      );
      final opens = writerOpens;

      expect(await make().open(), isNull);
      expect(
        writerOpens,
        opens,
        reason: 'no writer while the acknowledgement is missing',
      );
      expect(sends(), 0);
      expect(await acknowledged(owed.attemptId), isFalse);

      // The crash between the cleanup and the acknowledgement: the next ask cleans (nothing is
      // left, no writer was open) and acknowledges.
      failWrites = false;
      final comp = await make().open();
      expect(comp, isNotNull);
      expect(await acknowledged(owed.attemptId), isTrue);
      expect(stagedFiles(), 0);
      expect(sends(), 0);
    });

    test('an authentication failure keeps the work and sends nothing until a genuine new sign-in', () async {
      await confirmedThenStopped();
      await attempted(SignOutCause.authFailure);
      final bytes = queueBytes();
      final staged = stagedFiles();
      final opens = writerOpens;

      expect(await make().open(), isNull);
      expect(
        await make().open(),
        isNull,
        reason: 'a restore of the same session is not a sign-in',
      );

      expect(writerOpens, opens);
      expect(sends(), 0);
      expect(
        queueBytes(),
        bytes,
        reason: 'no fence, no delete, no new generation',
      );
      expect(stagedFiles(), staged);
      expect(importSignOutPending(durable), isFalse);

      await ledger.selectAfterSignIn(key());
      final comp = (await make().open())!;
      await comp.engine.whenIdle();
      expect(comp.engine.current('b1')?.phase, ImportPhase.done);
      expect(wire.upload.uploadCount, 1);
    });

    test(
      "another account's sign-in, or a plain selection, does not release it",
      () async {
        await confirmedThenStopped();
        await attempted(SignOutCause.authFailure);

        await ledger.selectAfterSignIn('someone-else');
        await ledger.select(key());

        expect(await make().open(), isNull);
        expect(sends(), 0);
      },
    );

    test(
      'after the sign-in, work confirmed for another household stays parked',
      () async {
        await confirmedThenStopped(household: 'h2');
        await attempted(SignOutCause.authFailure);
        await ledger.selectAfterSignIn(key());

        final comp = (await make().open())!;
        await comp.engine.whenIdle();

        expect(sends(), 0);
        expect((await itemsOf('b1')).single.state, 'staged');
      },
    );

    test('after the sign-in, the Photos module off sends nothing and keeps the work', () async {
      await confirmedThenStopped();
      await attempted(SignOutCause.authFailure);
      await ledger.selectAfterSignIn(key());
      moduleOn = false;

      final comp = (await make().open())!;
      await comp.engine.whenIdle();

      expect(sends(), 0);
      expect(stagedFiles(), greaterThan(0));
    });

    test('ambiguous: no writer, no send, nothing fenced or deleted, nothing made', () async {
      await confirmedThenStopped();
      final cases = <String, Future<void> Function()>{
        'begun': () async => attempted(SignOutCause.explicit, status: null),
        'partial': () async => attempted(
          SignOutCause.explicit,
          status: SignOutRecoveryStatus.secret,
        ),
        'blocked': () async =>
            File('${scratch.path}/selection.json').writeAsStringSync(
              '{"signOutAttempts":[{"attemptId":"b","accountKey":"${key()}","server":"${origin()}","cause":"explicit","outcome":"blocked"}]}',
            ),
        'unknown cause': () async =>
            File('${scratch.path}/selection.json').writeAsStringSync(
              '{"signOutAttempts":[{"attemptId":"u","accountKey":"${key()}","server":"${origin()}","outcome":"completed"}]}',
            ),
        'damaged entry': () async =>
            File('${scratch.path}/selection.json')
                .writeAsStringSync('{"signOutAttempts":["garbage"]}'),
        'damaged file': () async =>
            File('${scratch.path}/selection.json').writeAsStringSync('{nope'),
      };
      final bytes = queueBytes();
      final staged = stagedFiles();
      final opens = writerOpens;

      for (final entry in cases.entries) {
        File('${scratch.path}/selection.json').writeAsStringSync('{}');
        await entry.value();
        expect(await make().open(), isNull, reason: entry.key);
        expect(writerOpens, opens, reason: '${entry.key}: no writer');
        expect(sends(), 0, reason: entry.key);
        expect(queueBytes(), bytes, reason: '${entry.key}: queue untouched');
        expect(stagedFiles(), staged, reason: '${entry.key}: bytes kept');
        expect(
          importSignOutPending(durable),
          isFalse,
          reason: '${entry.key}: no marker made',
        );
      }
    });

    test('a ledger that cannot be read fails closed even for an empty import folder, then runs the owed cleanup first', () async {
      await confirmedThenStopped();
      final owed = await attempted(SignOutCause.explicit);
      // The first look: an empty import folder (the earlier run's work is elsewhere) and a ledger
      // whose read fails.
      final other = Directory('${scratch.path}/other-durable');
      var readable = false;
      ledger = AccountSelection(
        File('${scratch.path}/selection.json'),
        log: (_) {},
        readFile: (f) async {
          if (!readable) throw const FileSystemException('transient');
          return f.readAsString();
        },
      );
      final empty = make(folder: other);

      expect(await empty.open(), isNull);

      expect(writerOpens, 1, reason: 'only the earlier run opened a writer');
      expect(
        other.existsSync(),
        isFalse,
        reason: 'no queue, no folder, nothing to stage a share into',
      );
      expect(empty.composition, isNull);
      expect(sends(), 0);

      // The ledger becomes readable and the explicit cleanup is outstanding: it runs first, then
      // the acknowledgement, and only then can new work start.
      readable = true;
      var ackedAtWriter = false;
      var stagedAtWriter = -1;
      final later = make(
        onWriter: () async {
          ackedAtWriter = await acknowledged(owed.attemptId);
          stagedAtWriter = stagedFiles();
        },
      );
      final comp = await later.open();
      expect(comp, isNotNull);
      expect(ackedAtWriter, isTrue);
      expect(stagedAtWriter, 0);
      expect(sends(), 0);
    });

    test('settling: no import data and an open entry acknowledges it, creates nothing and opens', () async {
      final a = await attempted(SignOutCause.explicit, status: null);
      expect(Directory('${durable.path}/import').existsSync(), isFalse);

      final gate = await settleImportGate(
        durable: durable,
        scope: scope,
        accountKey: key(),
        ledger: ledger,
      );

      expect(gate, ImportGate.clean);
      expect(await acknowledged(a.attemptId), isTrue);
      expect(Directory('${durable.path}/import').existsSync(), isFalse);
    });

    test('a fence left because its marker could not be stored is finished by the ledger: cleanup, acknowledgement, then new work', () async {
      await confirmedThenStopped();
      signOutIntentFault = (op) async {
        if (op == 'write') throw StateError(op);
      };
      final result = await ImportSignOut(durable: durable, scope: scope).run();
      expect(result.state, ImportSignOutState.owed);
      // The sign-out completed and recorded that its cleanup was not clean.
      final a = await attempted(SignOutCause.explicit);
      // The restart: memory is gone and storage works.
      forgetUnrecordedSignOutIntents();
      signOutIntentFault = null;

      final comp = await make().open();

      expect(comp, isNotNull);
      expect(await acknowledged(a.attemptId), isTrue);
      expect(sends(), 0);
      expect(stagedFiles(), 0);
      addTearDown(() {
        signOutIntentFault = null;
        forgetUnrecordedSignOutIntents();
      });
    });

    test('the way out of ambiguous: a later explicit sign-out that completes cleanly settles it, then work is allowed', () async {
      await confirmedThenStopped();
      await attempted(
        SignOutCause.explicit,
        status: null,
      ); // crashed mid-attempt
      expect(await make().open(), isNull);

      // The person signs out explicitly: its hook cleans the whole import folder.
      final runs = SignOutRuns();
      final hook = SignOutImportHook(runs: runs, selection: ledger);
      final attempt = await ledger.beginSignOut(key(), origin());
      final run = SignOutRun(session, attempt);
      runs.register(run);
      await hook.cleanup(
        account: session.record,
        durable: durable,
        scope: scope,
      );
      expect(run.importCleaned, isTrue);
      await ledger.updateSignOutStatus(
        attempt,
        SignOutRecoveryStatus.completed,
        importCleaned: run.importCleaned,
        covered: run.covered,
      );
      runs.finish(run);
      expect(stagedFiles(), 0);

      // Signing in again: the account is clean and works.
      await ledger.selectAfterSignIn(key());
      await confirmedThenStopped();
      final next = make();
      final comp = (await next.open())!;
      await comp.engine.whenIdle();
      expect(wire.upload.uploadCount, 1);
    });
  });

  group('the sign-out lock', () {
    // An explicit sign-out destroys the account's import; a server refusal keeps it. Either way a
    // run blocked on the account lock the hook holds neither holds the hook up nor sends anything.
    for (final cause in SignOutCause.values) {
      test(
        'a run blocked on the account lock the hook holds does not hold the hook up (${cause.name})',
        () async {
          final made = await compSession(
            (_) async => throw StateError('no refresh'),
            lockTimeout: const Duration(seconds: 3),
            expiresIn: const Duration(minutes: -5),
          );
          addTearDown(() => made.$2.delete(recursive: true));
          session = made.$1;
          await confirmedThenStopped();
          final explicitCause = cause == SignOutCause.explicit;
          final runs = SignOutRuns();
          final hook = SignOutImportHook(runs: runs, selection: ledger);
          moduleOn = false; // the import is open, and nothing runs yet
          final import = make();
          final comp = (await import.open())!;
          final attempt = await ledger.beginSignOut(
            key(),
            origin(),
            cause: cause,
          );
          final run = SignOutRun(session, attempt);
          runs.register(run);
          final watch = Stopwatch();
          var hookReturned = false;

          // The sign-out holds the account lock (as AccountSessions.signOut does) while the hook runs.
          await session.tokens.signOut(
            whileLocked: () async {
              moduleOn = true;
              final started = comp.engine.progress.firstWhere(
                (p) => p.batchId == 'b1',
              );
              await comp.engine.resumePending(); // its first request waits for the lock held here
              await started;
              for (var i = 0; i < 50; i++) {
                await Future<void>.delayed(Duration.zero);
              }
              watch.start();
              await hook
                  .cleanup(
                    account: session.record,
                    durable: durable,
                    scope: scope,
                    stopImport: import.end,
                  )
                  .timeout(const Duration(seconds: 2));
              watch.stop();
              hookReturned = true;
            },
          );

          expect(
            hookReturned,
            isTrue,
            reason: 'the hook finished inside the lock',
          );
          expect(
            watch.elapsed,
            lessThan(const Duration(milliseconds: 1500)),
            reason: 'it did not wait for the blocked request (the lock times out after 3 s)',
          );
          expect(import.isEnded, isTrue);
          await comp.engine.whenIdle();
          expect(
            sends(),
            0,
            reason: 'nothing is sent once the sign-out has begun',
          );
          expect(run.importCleaned, explicitCause);
          if (explicitCause) {
            expect(stagedFiles(), 0);
            expect(importSignOutPending(durable), isFalse);
          } else {
            expect(
              stagedFiles(),
              greaterThan(0),
              reason: 'a server refusal keeps the work',
            );
            final q = await ImportQueue.open(
              NativeDatabase(importQueueFileFor(durable)),
              scope,
            );
            try {
              expect(await q.isFenced(), isFalse);
              expect((await q.batches()).length, 1);
            } finally {
              await q.close();
            }
          }
        },
      );
    }
  });

  group('a restart after both import writes failed', () {
    tearDown(() {
      signOutIntentFault = null;
      forgetUnrecordedSignOutIntents();
    });

    test('the ledger alone remembers: re-login cleans first, then acknowledges, and nothing is sent before', () async {
      await confirmedThenStopped();
      final attempt = await ledger.beginSignOut(key(), origin());
      final runs = SignOutRuns();
      final run = SignOutRun(session, attempt);
      runs.register(run);
      // The marker cannot be stored and the queue file cannot be opened to fence it.
      signOutIntentFault = (op) async {
        if (op == 'write') throw StateError(op);
      };
      await Process.run('chmod', ['000', importQueueFileFor(durable).path]);
      addTearDown(
        () => Process.run('chmod', ['644', importQueueFileFor(durable).path]),
      );
      await SignOutImportHook(
        runs: runs,
        selection: ledger,
      ).cleanup(account: session.record, durable: durable, scope: scope);
      expect(run.importCleaned, isFalse, reason: 'nothing was cleaned');
      await ledger.updateSignOutStatus(
        attempt,
        SignOutRecoveryStatus.completed,
        importCleaned: run.importCleaned,
        covered: run.covered,
      );
      runs.finish(run);
      expect(stagedFiles(), greaterThan(0));

      // The restart: memory is gone, storage works again, the person signs in again.
      forgetUnrecordedSignOutIntents();
      signOutIntentFault = null;
      await Process.run('chmod', ['644', importQueueFileFor(durable).path]);
      expect(importSignOutPending(durable), isFalse);
      await ledger.selectAfterSignIn(key());
      var stagedAtWriter = -1;
      var ackedAtWriter = false;
      final comp = await make(
        onWriter: () async {
          stagedAtWriter = stagedFiles();
          ackedAtWriter = await acknowledged(attempt.attemptId);
        },
      ).open();

      expect(comp, isNotNull);
      expect(stagedAtWriter, 0, reason: 'cleaned before any writer opened');
      expect(
        ackedAtWriter,
        isTrue,
        reason: 'acknowledged before any writer opened',
      );
      expect(sends(), 0, reason: 'the old work was never sent');
      expect(await comp!.engine.resumePending(), isEmpty);
    });

    test(
      'a crash in the middle of an attempt is ambiguous: no send, no delete',
      () async {
        await confirmedThenStopped();
        await ledger.beginSignOut(
          key(),
          origin(),
        ); // begun, then the app was gone
        final bytes = queueBytes();
        final staged = stagedFiles();

        expect(await make().open(), isNull);
        expect(
          await make().open(),
          isNull,
          reason: 'asked again, still not clean',
        );

        expect(sends(), 0);
        expect(queueBytes(), bytes);
        expect(stagedFiles(), staged);
      },
    );
  });
}

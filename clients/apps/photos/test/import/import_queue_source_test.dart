// The concrete source of the queue screen (photos-share-import 4.4b): it lists
// the batches of ONE binding from the real queue file, including those an
// earlier process left, follows the engine without missing a change, derives
// what an earlier process left from the persisted rows, and only ever reads.
// Real file databases, real engine, synthetic servers; gates are made in the
// real zone and every wait is bounded.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_library_check.dart';
import 'package:photos/import/import_mobile_data.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/import/import_queue_source.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:stube_ui/stube_ui.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'row_source_support.dart' show cancel, resume;
import 'share_intake_support.dart';
import 'support.dart' show ada;

const _limit = Timeout(Duration(seconds: 45));

/// Counts every write to the file and can hold the answer of the next read of
/// the batch table after it was taken, so a test can change the queue between a
/// read's select and its answer.
final class Spy extends QueryInterceptor {
  int writes = 0;
  int selects = 0;
  int batchReads = 0;
  Completer<void>? holdAfterBatchRead;
  Completer<void>? holdAfterItemRead;
  Completer<void> gate = Completer<void>();
  Completer<void> hit = Completer<void>();
  Completer<void> itemGate = Completer<void>();
  Completer<void> itemHit = Completer<void>();
  Object? failBatchRead;

  void arm() {
    gate = Completer<void>();
    holdAfterBatchRead = gate;
    hit = Completer<void>();
  }

  void release() => gate.complete();

  /// Holds the answer of the next read of the item table, once it was taken.
  void armItems() {
    itemGate = Completer<void>();
    holdAfterItemRead = itemGate;
    itemHit = Completer<void>();
  }

  void releaseItems() => itemGate.complete();

  @override
  Future<List<Map<String, Object?>>> runSelect(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) async {
    selects++;
    final batchRead = statement.contains('FROM "import_batch"');
    if (batchRead) batchReads++;
    final itemRead = statement.contains('FROM "import_item"');
    if (batchRead && failBatchRead != null) throw failBatchRead!;
    final rows = await super.runSelect(executor, statement, args);
    final hold = holdAfterBatchRead;
    if (batchRead && hold != null) {
      holdAfterBatchRead = null;
      hit.complete();
      await hold.future;
    }
    final itemHold = holdAfterItemRead;
    if (itemRead && itemHold != null) {
      holdAfterItemRead = null;
      itemHit.complete();
      await itemHold.future;
    }
    return rows;
  }

  @override
  Future<int> runInsert(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    writes++;
    return super.runInsert(executor, statement, args);
  }

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    writes++;
    return super.runUpdate(executor, statement, args);
  }

  @override
  Future<int> runDelete(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    writes++;
    return super.runDelete(executor, statement, args);
  }

  @override
  Future<void> runCustom(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    writes++;
    return super.runCustom(executor, statement, args);
  }
}

final class _Moved {
  bool moved = false;
}

typedef _Seen = ({
  List<List<String>> lists,
  List<Object> errors,
  StreamSubscription<void> sub,
});

final class _InFlight {
  _InFlight(this.h, this.spy, this.source, this.seen, this.flag, this.file);

  final File file;
  final Harness h;
  final Spy spy;
  final QueueImportSource source;
  final _Seen seen;
  final _Moved flag;
}

ImportSessionStamp stampOf(
  Harness h, {
  String household = 'h1',
  int generation = 1,
  int epoch = 1,
}) => ImportSessionStamp(
  scope: h.rig.queue.scope,
  household: household,
  tokenGeneration: generation,
  aclEpoch: epoch,
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  final open = <Harness>[];
  final sources = <QueueImportSource>[];

  Future<Harness> boot({
    Harness? restartOf,
    Spy? spy,
    String name = 'queue.db',
    AccountScope? scope,
  }) async {
    final executor = NativeDatabase(File('${dir.path}/$name'));
    final h = await Harness.open(
      executor: spy == null ? executor : executor.interceptWith(spy),
      restartOf: restartOf,
      scope: scope ?? ada,
      watchEvery: const Duration(hours: 1),
    );
    open.add(h);
    return h;
  }

  QueueImportSource sourceOf(
    Harness h, {
    bool engine = true,
    ImportSessionStamp Function()? current,
    ImportSessionStamp? stamp,
  }) {
    final s = QueueImportSource(
      queue: h.rig.queue,
      stamp: stamp ?? stampOf(h),
      engine: engine ? h.engine : null,
      current: current,
    );
    sources.add(s);
    return s;
  }

  // The lists a source says, and the failures it reports.
  ({
    List<List<String>> lists,
    List<Object> errors,
    StreamSubscription<void> sub,
  })
  listen(QueueImportSource s) {
    final lists = <List<String>>[];
    final errors = <Object>[];
    final sub = s.changes.listen(lists.add, onError: errors.add);
    addTearDown(sub.cancel);
    return (lists: lists, errors: errors, sub: sub);
  }

  void configure(Harness h, List<int> sizes) {
    h.bridge.items = sizes.length;
    for (var i = 0; i < sizes.length; i++) {
      h.bridge.declared[i] = sizes[i];
    }
  }

  // A share confirmed and adopted, never started: the app stopped after it.
  Future<void> adopt(Harness h, List<int> sizes) async {
    configure(h, sizes);
    await h.intake.confirm(await h.stage());
  }

  setUp(() {
    dir = Directory.systemTemp.createTempSync('stube-queue-source-');
  });

  tearDown(() async {
    for (final s in sources) {
      await s.close();
    }
    sources.clear();
    for (final h in open) {
      try {
        await h.dispose();
      } on Object {
        // Already gone: a test crashed it on purpose.
      }
    }
    open.clear();
    dir.deleteSync(recursive: true);
  });

  group('what an earlier process left, from the file alone', () {
    test('both batches are listed, with the counts of their rows and no '
        'engine call', () async {
      final a = await boot();
      await adopt(a, [40, 41]);
      a.bridge.items = 1;
      a.bridge.declared[0] = 42;
      a.bridge.active = NativeShare(shareId: 2, itemCount: 1);
      a.rig.plannerServer.library[blake3Of(shared(42))] = 'asset-42';
      await a.engine.submit(await a.stage());
      await a.engine.whenIdle();
      final uploadsBefore = a.server.uploadCount;
      await a.crash();

      final spy = Spy();
      final b = await boot(restartOf: a, spy: spy);
      spy.writes = 0;
      final source = sourceOf(b);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);

      // Both were made at the harness's one fixed time: a tie, so by id.
      expect(seen.lists.last, ['b1', 'b2']);
      expect(source.batches, ['b1', 'b2']);
      final unfinished = source.rows.current('b1')!;
      expect(unfinished.phase, ImportPhase.paused);
      expect(unfinished.pausedFor, 'not_running');
      expect(
        [unfinished.total, unfinished.settled, unfinished.leftOut],
        [2, 0, 0],
      );
      final held = source.rows.current('b2')!;
      expect(held.phase, ImportPhase.done);
      expect([held.total, held.settled, held.leftOut], [1, 1, 1]);
      expect(
        b.events,
        isEmpty,
        reason: 'the engine was not asked for anything',
      );
      expect(b.server.uploadCount, uploadsBefore);
      expect(spy.writes, 0, reason: 'listing wrote nothing to the file');
    }, timeout: _limit);

    test('with no engine every row is read-only', () async {
      final a = await boot();
      await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      final source = sourceOf(b, engine: false);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);

      expect(source.batches, ['b1']);
      expect(source.rows.canCancel('b1'), isFalse);
      expect(source.rows.canResume('b1'), isFalse);
      expect(source.rows.cleanupOwed('b1'), isFalse);
      await expectLater(source.rows.cancel('b1'), throwsStateError);
    }, timeout: _limit);

    test('a finished share of an earlier process can be checked in the '
        'library, and with no engine nothing can', () async {
      final a = await boot();
      await adopt(a, [40]);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      await a.crash();
      final b = await boot(restartOf: a);
      b.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-40';
      final source = sourceOf(b);
      final readOnly = sourceOf(b, engine: false);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);

      expect(
        (source.rows as ImportLibrarySource).canCheckLibrary('b1'),
        isTrue,
      );
      expect(
        (readOnly.rows as ImportLibrarySource).canCheckLibrary('b1'),
        isFalse,
      );
      final result = await (source.rows as ImportLibrarySource).checkLibrary(
        'b1',
      );

      expect(result.outcome, LibraryCheckOutcome.checked);
      expect(result.found, 1);
      await expectLater(
        (source.rows as ImportLibrarySource).checkLibrary('not-listed'),
        throwsA(isA<ImportUnknownBatch>()),
      );
    }, timeout: _limit);

    test('mobile data is offered for no share that is not waiting for Wi-Fi, '
        'and a share that is not listed cannot be asked', () async {
      final a = await boot();
      await adopt(a, [40]);
      final source = sourceOf(a);
      final readOnly = sourceOf(a, engine: false);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      final rows = source.rows as ImportMobileDataSource;

      expect(rows.canUseMobileData('b1'), isFalse);
      expect(
        (readOnly.rows as ImportMobileDataSource).canUseMobileData('b1'),
        isFalse,
      );
      expect(rows.canUseMobileData('not-listed'), isFalse);
      await expectLater(
        rows.useMobileData('not-listed'),
        throwsA(isA<ImportUnknownBatch>()),
      );
    }, timeout: _limit);

    test('a batch of an earlier process keeps Cancel, which really cancels it, '
        'and never Resume', () async {
      final a = await boot();
      await adopt(a, [40, 41]);
      await a.crash();
      final b = await boot(restartOf: a);
      final source = sourceOf(b);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      final phases = <ImportPhase>[];
      source.rows.progress
          .where((p) => p.batchId == 'b1')
          .listen((p) => phases.add(p.phase));

      expect(source.rows.canCancel('b1'), isTrue);
      expect(source.rows.canResume('b1'), isFalse);
      await source.rows.cancel('b1');
      await until(() => phases.contains(ImportPhase.cancelled));

      expect((await b.rig.queue.batch('b1'))!.state, 'cancelled');
      expect(source.rows.current('b1')!.phase, ImportPhase.cancelled);
      expect(source.rows.canCancel('b1'), isFalse);
      expect(source.batches, ['b1'], reason: 'the cancelled batch stays shown');
    }, timeout: _limit);
  });

  group('the list follows the engine without missing a change', () {
    test('queued, sending, paused, resumed and done are all seen, with no '
        'reload from the test', () async {
      final h = await boot();
      configure(h, [40]);
      final source = sourceOf(h);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      expect(seen.lists.last, isEmpty);
      final phases = <ImportPhase>[];
      source.rows.progress
          .where((p) => p.batchId == 'b1')
          .listen((p) => phases.add(p.phase));

      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      await until(() => seen.lists.last.contains('b1'));
      expect(source.rows.current('b1')!.phase, ImportPhase.paused);
      expect(source.rows.canResume('b1'), isTrue);

      h.server.loseResponse = null;
      h.rig.clock = h.rig.clock.add(const Duration(hours: 1));
      await source.rows.resume('b1');
      await h.engine.whenIdle();

      expect(
        phases,
        containsAllInOrder([
          ImportPhase.paused,
          ImportPhase.queued,
          ImportPhase.sending,
          ImportPhase.done,
        ]),
      );
      expect(source.rows.current('b1')!.phase, ImportPhase.done);
      expect(source.batches, ['b1']);
    }, timeout: _limit);

    test('a batch added between a read\'s select and its answer is in the '
        'list', () async {
      final spy = Spy();
      final h = await boot(spy: spy);
      configure(h, [40]);
      final source = sourceOf(h);
      spy.arm();
      final seen = listen(source);
      await spy.hit.future;

      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      spy.release();
      await until(() => seen.lists.any((l) => l.contains('b1')));

      expect(source.batches, ['b1']);
      expect(seen.lists.last, ['b1']);
    }, timeout: _limit);
  });

  group('one binding, and nothing of another', () {
    var files = 0;

    // A source whose first read of the file has been taken and not answered.
    // [moved] says whether the app's stamp has moved on, and [stamps] what the
    // app then reads; the source reads it through `current`.
    Future<_InFlight> inFlight({
      ImportSessionStamp Function(Harness h)? movedTo,
    }) async {
      final name = 'f${files++}.db';
      final a = await boot(name: name);
      await adopt(a, [40]);
      await a.crash();
      final spy = Spy();
      final h = await boot(restartOf: a, spy: spy, name: name);
      final flag = _Moved();
      final source = sourceOf(
        h,
        current: () => flag.moved && movedTo != null ? movedTo(h) : stampOf(h),
      );
      spy.arm();
      final seen = listen(source);
      await spy.hit.future;
      return _InFlight(h, spy, source, seen, flag, File('${dir.path}/$name'));
    }

    Future<void> settle() =>
        Future<void>.delayed(const Duration(milliseconds: 100));

    for (final move in <(String, ImportSessionStamp Function(Harness))>[
      ('another household', (h) => stampOf(h, household: 'h2')),
      ('a new token generation', (h) => stampOf(h, generation: 2)),
      ('another ACL epoch', (h) => stampOf(h, epoch: 2)),
    ]) {
      test('${move.$1} while a read is out drops its answer', () async {
        final r = await inFlight(movedTo: move.$2);
        r.flag.moved = true;
        r.spy.release();
        await settle();

        expect(r.source.batches, isNull);
        expect(r.seen.lists, isEmpty);
        await expectLater(
          r.source.reload(),
          throwsA(isA<ImportAccountClosing>()),
        );
      }, timeout: _limit);
    }

    test('a close while a read is out drops its answer', () async {
      final r = await inFlight();
      await r.source.close();
      r.spy.release();
      await settle();

      expect(r.source.batches, isNull);
      expect(r.seen.lists, isEmpty);
    }, timeout: _limit);

    test(
      'a sign-out another handle of the file began drops its answer',
      () async {
        final r = await inFlight();
        final other = await ImportQueue.open(
          NativeDatabase(r.file),
          r.h.rig.queue.scope,
        );
        addTearDown(() => other.database.close());
        await other.beginTeardown(
          now: DateTime.utc(2026, 1, 1),
          lease: const Duration(minutes: 1),
        );
        expect(r.h.rig.queue.isClosing, isFalse, reason: 'only the file knows');
        r.spy.release();
        await settle();

        expect(r.source.batches, isNull);
        expect(r.seen.lists, isEmpty);
        await expectLater(
          r.source.reload(),
          throwsA(isA<ImportAccountClosing>()),
        );
      },
      timeout: _limit,
    );

    test(
      'a sign-out of the queue while a read is out drops its answer',
      () async {
        final r = await inFlight();
        r.h.rig.queue.closeForSignOut();
        r.spy.release();
        await settle();

        expect(r.source.batches, isNull);
        expect(r.seen.lists, isEmpty);
        await expectLater(
          r.source.reload(),
          throwsA(isA<ImportAccountClosing>()),
        );
      },
      timeout: _limit,
    );

    test('only this household\'s confirmed batches are listed, newest first, a tie by id', () async {
      final q = await ImportQueue.open(
        NativeDatabase.memory(),
        const AccountScope(server: 'https://home.example', account: 'ada'),
      );
      addTearDown(() => q.database.close());
      final scope = q.scope;
      final t = DateTime.utc(2026, 1, 1);
      Future<void> make(
        String id,
        String household,
        int day, {
        bool confirmed = true,
        bool files = true,
      }) async {
        await q.createBatch(
          id: id,
          owner: scope,
          householdId: household,
          createdAt: t.add(Duration(days: day)),
          confirmedAt: confirmed ? t.add(Duration(days: day)) : null,
        );
        if (!files) return;
        await q.addItem(
          id: '$id-i',
          batchId: id,
          part: 'single',
          stagedName: '$id.bin',
          displayName: '$id.jpg',
          mediaType: 'image/jpeg',
          size: 4,
        );
      }

      await make('late', 'h1', 3);
      await make('other-household', 'h2', 2);
      await make('unconfirmed', 'h1', 1, confirmed: false);
      await make('early', 'h1', 0);
      await make('tie-b', 'h1', 5);
      await make('tie-a', 'h1', 5);
      await make('hollow', 'h1', 4, files: false);
      final source = QueueImportSource(
        queue: q,
        stamp: ImportSessionStamp(
          scope: scope,
          household: 'h1',
          tokenGeneration: 1,
          aclEpoch: 1,
        ),
      );
      sources.add(source);

      expect(await source.reload(), ['tie-a', 'tie-b', 'late', 'early']);

      for (final blank in ['', '  ']) {
        expect(
          () => QueueImportSource(
            queue: q,
            stamp: ImportSessionStamp(
              scope: scope,
              household: blank,
              tokenGeneration: 1,
              aclEpoch: 1,
            ),
          ),
          throwsArgumentError,
          reason: 'no household is not every household',
        );
      }
    }, timeout: _limit);

    test(
      'two accounts, two files: each source lists its own batches only',
      () async {
        const grace = AccountScope(
          server: 'https://home.example',
          account: 'grace',
        );
        final a = await boot(name: 'a.db');
        await adopt(a, [40]);
        final g = await boot(name: 'g.db', scope: grace);
        g.reader.answer = view(
          accounts: const [EligibleAccount(scope: grace, household: 'h1')],
        );
        g.bridge.items = 2;
        g.bridge.declared
          ..[0] = 40
          ..[1] = 41;
        g.bridge.active = NativeShare(shareId: 1, itemCount: 2);
        await g.intake.confirm(
          await g.stage(
            account: const EligibleAccount(scope: grace, household: 'h1'),
          ),
        );
        final sa = sourceOf(a);
        final sg = sourceOf(g);

        expect(await sa.reload(), ['b1']);
        expect(await sg.reload(), ['b1']);
        expect(sa.rows.current('b1')!.total, 1);
        expect(sg.rows.current('b1')!.total, 2);
        expect(sa.stamp.scope, isNot(sg.stamp.scope));
      },
      timeout: _limit,
    );

    test(
      'a source cannot be made for another account than its queue',
      () async {
        final h = await boot();
        expect(
          () => QueueImportSource(
            queue: h.rig.queue,
            stamp: ImportSessionStamp(
              scope: const AccountScope(
                server: 'https://home.example',
                account: 'someone-else',
              ),
              household: 'h1',
              tokenGeneration: 1,
              aclEpoch: 1,
            ),
          ),
          throwsArgumentError,
        );
      },
      timeout: _limit,
    );
  });

  group('only what is listed, under the live binding', () {
    // A batch run by this process (held by a lost response), listed by a
    // source whose app stamp [moved] can move.
    Future<({Harness h, QueueImportSource source, _Moved flag, _Seen seen})>
    held({
      ImportSessionStamp Function(Harness h)? movedTo,
      String name = 'g.db',
    }) async {
      final h = await boot(name: name);
      configure(h, [40]);
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      final flag = _Moved();
      final source = sourceOf(
        h,
        current: () => flag.moved && movedTo != null ? movedTo(h) : stampOf(h),
      );
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      expect(source.batches, ['b1']);
      expect(source.rows.canResume('b1'), isTrue);
      return (h: h, source: source, flag: flag, seen: seen);
    }

    Future<void> refused(QueueImportSource s, String id, Object error) async {
      await expectLater(s.rows.cancel(id), throwsA(error));
      await expectLater(s.rows.resume(id), throwsA(error));
      await expectLater(s.rows.retryCleanup(id), throwsA(error));
    }

    test('the files of a listed batch are read without a write; an id nobody '
        'listed and an ended binding give nothing', () async {
      final spy = Spy();
      final h = await boot(spy: spy, name: 'items.db');
      configure(h, [40, 41]);
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      final flag = _Moved();
      final source = sourceOf(
        h,
        current: () => stampOf(h, generation: flag.moved ? 2 : 1),
      );
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      final rows = source.rows as ImportItemSource;
      spy.writes = 0;

      final lines = await rows.items('b1');

      expect([for (final l in lines) l.position], [1, 2]);
      expect(lines.every((l) => l.total == 2 && l.label.isNotEmpty), isTrue);
      expect(spy.writes, 0, reason: 'viewing the files wrote nothing');
      await expectLater(
        rows.items('nobody'),
        throwsA(isA<ImportUnknownBatch>()),
      );
      flag.moved = true;
      await expectLater(rows.items('b1'), throwsA(isA<ImportAccountClosing>()));
    }, timeout: _limit);

    test('an engine that runs on another queue is refused', () async {
      final a = await boot(name: 'a.db');
      final c = await boot(name: 'c.db');
      expect(
        () => QueueImportSource(
          queue: a.rig.queue,
          stamp: stampOf(a),
          engine: c.engine,
        ),
        throwsArgumentError,
      );
    }, timeout: _limit);

    test('a household that is not this binding\'s is never listed, shown or '
        'actionable by its id', () async {
      final h = await boot();
      configure(h, [40]);
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      final scope = h.rig.queue.scope;
      await h.rig.queue.createBatch(
        id: 'hidden',
        owner: scope,
        householdId: 'h2',
        createdAt: DateTime.utc(2026),
        confirmedAt: DateTime.utc(2026),
      );
      await h.rig.queue.addItem(
        id: 'hidden-i',
        batchId: 'hidden',
        part: 'single',
        stagedName: 'hidden.bin',
        displayName: 'hidden.jpg',
        mediaType: 'image/jpeg',
        size: 4,
      );
      final source = sourceOf(h);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);

      expect(source.batches, ['b1']);
      expect(source.rows.current('hidden'), isNull);
      expect(source.rows.canCancel('hidden'), isFalse);
      expect(source.rows.cleanupOwed('hidden'), isFalse);
      await refused(source, 'hidden', isA<ImportUnknownBatch>());
      expect((await h.rig.queue.batch('hidden'))!.state, isNot('cancelled'));
    }, timeout: _limit);

    test('a binding of another household sees nothing of this engine\'s '
        'batch, not even what it owes', () async {
      final h = await boot();
      configure(h, [40]);
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      h.rig.stagingDeleteFails = true;
      await h.engine.cancel('b1');
      expect(h.engine.cleanupOwed('b1'), isTrue);
      final other = sourceOf(h, stamp: stampOf(h, household: 'h2'));
      final seen = listen(other);
      await until(() => seen.lists.isNotEmpty);

      expect(other.batches, isEmpty);
      expect(other.rows.current('b1'), isNull);
      expect(other.rows.cleanupOwed('b1'), isFalse);
      expect(other.rows.canResume('b1'), isFalse);
      await refused(other, 'b1', isA<ImportUnknownBatch>());
    }, timeout: _limit);

    test(
      'an engine event for a batch that is not listed is not a row\'s',
      () async {
        final spy = Spy();
        final h = await boot(spy: spy);
        configure(h, [40]);
        final source = sourceOf(h);
        spy.arm();
        final seen = listen(source);
        await spy.hit.future;
        final phases = <ImportPhase>[];
        source.rows.progress.listen((p) => phases.add(p.phase));

        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        expect(phases, isEmpty, reason: 'b1 was not listed while it ran');
        expect(source.rows.current('b1'), isNull);

        spy.release();
        await until(() => seen.lists.any((l) => l.contains('b1')));
        expect(source.rows.current('b1')!.phase, ImportPhase.done);
      },
      timeout: _limit,
    );

    for (final move in <(String, ImportSessionStamp Function(Harness))>[
      ('a new token generation', (h) => stampOf(h, generation: 2)),
      ('another ACL epoch', (h) => stampOf(h, epoch: 2)),
    ]) {
      test(
        '${move.$1}: rows are cleared, actions refused before the engine',
        () async {
          final r = await held(movedTo: move.$2);
          final before = r.h.events.length;
          r.flag.moved = true;

          expect(r.source.rows.current('b1'), isNull);
          expect(r.source.rows.canCancel('b1'), isFalse);
          expect(r.source.rows.canResume('b1'), isFalse);
          await refused(r.source, 'b1', isA<ImportAccountClosing>());
          await Future<void>.delayed(const Duration(milliseconds: 50));

          expect(r.seen.errors.whereType<ImportAccountClosing>(), hasLength(1));
          expect(r.source.batches, isNull);
          expect(
            r.h.events,
            hasLength(before),
            reason: 'the engine heard nothing',
          );
          expect((await r.h.rig.queue.batch('b1'))!.state, isNot('cancelled'));
        },
        timeout: _limit,
      );
    }

    test('after a sign-out and a recovery on the same handle the old source '
        'cannot act on the id the new binding reuses', () async {
      final r = await held();
      final q = r.h.rig.queue;
      final owner = await q.beginTeardown(
        now: DateTime.utc(2026, 1, 1),
        lease: const Duration(minutes: 5),
      );
      await q.forgetBatch('b1', teardown: owner.teardown!.token);
      await q.endSignOut(owner.teardown!.token);
      await q.recoverAfterSignIn();
      await q.createBatch(
        id: 'b1',
        owner: q.scope,
        householdId: 'h1',
        createdAt: DateTime.utc(2026, 2, 1),
        confirmedAt: DateTime.utc(2026, 2, 1),
      );
      await q.addItem(
        id: 'new-i',
        batchId: 'b1',
        part: 'single',
        stagedName: 'new.bin',
        displayName: 'new.jpg',
        mediaType: 'image/jpeg',
        size: 4,
      );
      final events = r.h.events.length;

      expect(q.isClosing, isFalse, reason: 'the handle works again');
      expect(r.source.rows.current('b1'), isNull);
      await refused(r.source, 'b1', isA<ImportAccountClosing>());
      await expectLater(
        r.source.reload(),
        throwsA(isA<ImportAccountClosing>()),
      );

      expect((await q.batch('b1'))!.state, isNot('cancelled'));
      expect(r.h.events, hasLength(events));
      expect(r.seen.errors.whereType<ImportAccountClosing>(), hasLength(1));
    }, timeout: _limit);

    test('the fence of the file is read before the engine is called', () async {
      final r = await held();
      final other = await ImportQueue.open(
        NativeDatabase(File('${dir.path}/g.db')),
        r.h.rig.queue.scope,
      );
      addTearDown(() => other.database.close());
      await other.database.customStatement(
        'UPDATE import_scope SET signing_out = 1',
      );
      final events = r.h.events.length;

      await refused(r.source, 'b1', isA<ImportAccountClosing>());

      expect(r.h.events, hasLength(events));
      expect((await r.h.rig.queue.batch('b1'))!.state, isNot('cancelled'));
    }, timeout: _limit);
  });

  group('the files of a share and the fence of the file', () {
    test('a sign-out through another handle hands out no file name', () async {
      final h = await boot(name: 'fence.db');
      configure(h, [40]);
      h.server.loseResponse = (r) => r.method == 'PATCH';
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      final source = sourceOf(h);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);
      final rows = source.rows as ImportItemSource;
      final other = await ImportQueue.open(
        NativeDatabase(File('${dir.path}/fence.db')),
        h.rig.queue.scope,
      );
      addTearDown(() => other.database.close());
      await other.database.customStatement(
        'UPDATE import_scope SET signing_out = 1',
      );

      await expectLater(rows.items('b1'), throwsA(isA<ImportAccountClosing>()));
      await until(() => seen.errors.isNotEmpty);
      expect(seen.errors.whereType<ImportAccountClosing>(), hasLength(1));
    }, timeout: _limit);

    test(
      'a sign-out while the files are read hands out none of them',
      () async {
        final spy = Spy();
        final h = await boot(spy: spy, name: 'fence2.db');
        configure(h, [40]);
        h.server.loseResponse = (r) => r.method == 'PATCH';
        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        final source = sourceOf(h);
        final seen = listen(source);
        await until(() => seen.lists.isNotEmpty);
        final rows = source.rows as ImportItemSource;
        final other = await ImportQueue.open(
          NativeDatabase(File('${dir.path}/fence2.db')),
          h.rig.queue.scope,
        );
        addTearDown(() => other.database.close());
        spy.armItems();

        final read = rows.items('b1');
        await spy.itemHit.future;
        await other.database.customStatement(
          'UPDATE import_scope SET signing_out = 1',
        );
        spy.releaseItems();

        await expectLater(read, throwsA(isA<ImportAccountClosing>()));
      },
      timeout: _limit,
    );

    test(
      'every reading carries the time of its share, from the batch row',
      () async {
        final a = await boot();
        await adopt(a, [40]);
        a.bridge.items = 1;
        a.bridge.declared[0] = 41;
        a.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        await a.engine.submit(await a.stage());
        await a.engine.whenIdle();
        final made = DateTime.fromMillisecondsSinceEpoch(
          (await a.rig.queue.batch('b2'))!.createdAt,
        );
        expect(a.engine.current('b2')!.createdAt, made);
        await a.crash();

        final b = await boot(restartOf: a);
        final source = sourceOf(b);
        final seen = listen(source);
        await until(() => seen.lists.isNotEmpty);

        expect(source.rows.current('b1')!.createdAt, isNotNull);
        expect(
          source.rows.current('b2')!.createdAt,
          made,
          reason: 'the same time from the file alone',
        );
      },
      timeout: _limit,
    );

    test('a share of an earlier process waits with its own words and no '
        'percentage', () async {
      final a = await boot();
      await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      final source = sourceOf(b);
      final seen = listen(source);
      await until(() => seen.lists.isNotEmpty);

      final lines = await (source.rows as ImportItemSource).items('b1');

      expect(lines, hasLength(1));
      expect(lines.single.reading.status, 'Waiting');
      expect(lines.single.reading.detail, 'Not running right now.');
      expect(lines.single.reading.waits, isFalse);
    }, timeout: _limit);
  });

  group('what cannot be read is reported, not swallowed', () {
    test(
      'a failed first read is an error on the stream and a retry reads',
      () async {
        final spy = Spy();
        final h = await boot(spy: spy);
        final source = sourceOf(h);
        spy.failBatchRead = StateError('disk');
        final seen = listen(source);
        await until(() => seen.errors.isNotEmpty);
        expect(source.batches, isNull);

        spy.failBatchRead = null;
        expect(await source.reload(), isEmpty);
        expect(source.batches, isEmpty);
      },
      timeout: _limit,
    );

    test('reads publish in the order they began: an older list never follows '
        'a newer one, and the older ask is answered with the newer', () async {
      final spy = Spy();
      final h = await boot(spy: spy);
      configure(h, [40]);
      final source = sourceOf(h);
      expect(await source.reload(), isEmpty);
      final seen = listen(source);

      spy.arm();
      final first = source.reload();
      await spy.hit.future;
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      spy.release();
      final answer = await first;

      expect(answer, ['b1']);
      await Future<void>.delayed(Duration.zero);
      expect(seen.lists.last, ['b1']);
      final newest = seen.lists.indexWhere((l) => l.contains('b1'));
      expect(
        seen.lists.skip(newest).every((l) => l.contains('b1')),
        isTrue,
        reason: 'no older, empty list after the newer one',
      );
    }, timeout: _limit);

    // A source whose app stamp moves the moment a read has published a list: after
    // the read's own last look at the binding, before the reload hands the list out.
    ({QueueImportSource source}) movesOnPublish(Harness h) {
      QueueImportSource? self;
      final source = sourceOf(
        h,
        // Published already means this read's own last look at the binding is behind it.
        current: () =>
            self?.batches == null ? stampOf(h) : stampOf(h, generation: 2),
      );
      self = source;
      return (source: source);
    }

    test('a binding that ends as the last read publishes ends the reload too, '
        'not a stale list', () async {
      final h = await boot();
      final s = movesOnPublish(h).source;
      // The first read publishes the list the binding then moves on.
      await expectLater(s.reload(), throwsA(isA<ImportAccountClosing>()));
      expect(s.batches, isNull);
    }, timeout: _limit);

    test('the same with another ask waiting: both are answered with the end, '
        'not with the stale list', () async {
      final spy = Spy();
      final h = await boot(spy: spy);
      final s = movesOnPublish(h).source;

      spy.arm();
      final first = s.reload();
      await spy.hit.future;
      final second = s.reload();
      spy.release();

      await expectLater(first, throwsA(isA<ImportAccountClosing>()));
      await expectLater(second, throwsA(isA<ImportAccountClosing>()));
      expect(s.batches, isNull);
    }, timeout: _limit);

    test('a batch the engine takes while its rows are being read is shown '
        'with the engine\'s reading, never the older paused one', () async {
      final a = await boot();
      await adopt(a, [40]);
      await a.crash();
      final spy = Spy();
      final b = await boot(restartOf: a, spy: spy);
      final source = sourceOf(b);
      final published = <ImportProgress>[];
      source.rows.progress
          .where((p) => p.batchId == 'b1')
          .listen(published.add);

      // The source has read the batch and its items (paused, not running here)
      // and is about to answer.
      spy.armItems();
      final read = source.reload();
      await spy.itemHit.future;
      expect(b.engine.current('b1'), isNull);

      // The engine takes the batch and finishes it meanwhile.
      await b.engine.resumePending();
      await b.engine.whenIdle();
      final engineSays = b.engine.current('b1')!;
      expect(engineSays.phase, ImportPhase.done, reason: 'it did move on');
      published.clear();
      spy.releaseItems();
      expect(await read, ['b1']);
      await Future<void>.delayed(Duration.zero);

      expect(
        published.where((p) => p.phase == ImportPhase.paused),
        isEmpty,
        reason: 'the older paused reading was not published',
      );
      final now = source.rows.current('b1')!;
      expect(now.phase, engineSays.phase);
      expect(now.settled, engineSays.settled);
      expect(now.pausedFor, isNull);
      expect(source.rows.canCancel('b1'), isFalse, reason: 'done: no Cancel');
      expect(source.rows.canResume('b1'), isFalse);
    }, timeout: _limit);

    test('a reload asked for twice at once runs once more, and one alone '
        'runs once', () async {
      final spy = Spy();
      final h = await boot(spy: spy);
      final source = sourceOf(h);
      var before = spy.batchReads;
      await source.reload();
      expect(spy.batchReads - before, 1);

      spy.arm();
      before = spy.batchReads;
      final first = source.reload();
      await spy.hit.future;
      final second = source.reload();
      spy.release();
      await Future.wait([first, second]);

      expect(spy.batchReads - before, 2, reason: 'the second ask was not lost');
      expect(source.batches, isEmpty);
    }, timeout: _limit);
  });

  group('the screen over the real source', () {
    Future<void> frames(WidgetTester tester, [int n = 6]) async {
      for (var i = 0; i < n; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    // For what waits on the file and the database: how long they take is the
    // machine's, so a fixed number of frames is a guess. Gives up after [limit]
    // frames and leaves the failure to the caller's expectation.
    Future<void> framesUntil(
      WidgetTester tester,
      Finder finder, [
      int limit = 500,
    ]) async {
      for (var i = 0; i < limit && finder.evaluate().isEmpty; i++) {
        await frames(tester, 1);
      }
    }

    Future<void> show(WidgetTester tester, QueueImportSource source) async {
      tester.view
        ..physicalSize = const Size(420, 1000)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ImportQueueScreen(source: source),
        ),
      );
      await frames(tester);
    }

    testWidgets('rows of an earlier process say what they are and offer only '
        'what works; mounting writes nothing', (tester) async {
      final a = await tester.runAsync(() async {
        final h = await boot();
        await adopt(h, [40, 41]);
        h.bridge.items = 1;
        h.bridge.declared[0] = 42;
        h.bridge.active = NativeShare(shareId: 2, itemCount: 1);
        h.rig.plannerServer.library[blake3Of(shared(42))] = 'asset-42';
        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        await h.crash();
        return h;
      });
      final spy = Spy();
      final b = (await tester.runAsync(() => boot(restartOf: a, spy: spy)))!;
      spy.writes = 0;
      final source = sourceOf(b);

      await show(tester, source);

      expect(find.byType(ImportProgressRow), findsNWidgets(2));
      expect(find.text('Paused. Not running right now.'), findsOneWidget);
      expect(find.text('0 of 2 added'), findsOneWidget);
      expect(find.text('0 of 1 added · 1 left out'), findsOneWidget);
      expect(resume, findsNothing, reason: 'nothing can resume it');
      expect(cancel, findsOneWidget, reason: 'only the unfinished batch');
      expect(spy.writes, 0);
      expect(b.events, isEmpty);

      await tester.tap(cancel);
      await tester.pump();
      await frames(tester, 10);
      expect(find.text('Cancelled'), findsOneWidget);
      expect(cancel, findsNothing);
      expect(
        (await tester.runAsync(() => b.rig.queue.batch('b1')))!.state,
        'cancelled',
      );
    }, timeout: _limit);

    testWidgets('with no engine there is no Cancel and no Resume at all', (
      tester,
    ) async {
      final a = await tester.runAsync(() async {
        final h = await boot();
        await adopt(h, [40]);
        await h.crash();
        return h;
      });
      final b = (await tester.runAsync(() => boot(restartOf: a)))!;
      await show(tester, sourceOf(b, engine: false));

      expect(find.text('Paused. Not running right now.'), findsOneWidget);
      expect(cancel, findsNothing);
      expect(resume, findsNothing);
    }, timeout: _limit);

    testWidgets('show files lists the files of a batch over the real queue, '
        'and reading them writes nothing', (tester) async {
      final spy = Spy();
      final h = (await tester.runAsync(() async {
        final h = await boot(spy: spy);
        configure(h, [40, 41]);
        h.server.loseResponse = (r) => r.method == 'PATCH';
        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        return h;
      }))!;
      await show(tester, sourceOf(h));
      spy.writes = 0;

      expect(find.byKey(const ValueKey('import-items')), findsNothing);
      await tester.tap(find.byKey(const ValueKey('import-files')));
      await tester.pump();
      await frames(tester);

      expect(find.byKey(const ValueKey('import-items')), findsOneWidget);
      expect(find.textContaining('Photo '), findsNothing);
      expect(
        find.byWidgetPredicate(
          (w) =>
              w.key is ValueKey<String> &&
              (w.key! as ValueKey<String>).value.startsWith('import-item-'),
        ),
        findsNWidgets(2),
      );
      expect(spy.writes, 0);
    }, timeout: _limit);

    testWidgets('discarding a file that waits for the person ends the share, '
        'over the real queue and engine', (tester) async {
      final h = (await tester.runAsync(() async {
        final h = await boot();
        configure(h, [40, 41]);
        await h.intake.confirm(await h.stage());
        final first = (await h.rig.queue.items('b1')).first;
        await h.rig.queue.database.customStatement(
          "UPDATE import_item SET state = 'held', reason = 'unreadable' "
          "WHERE id = '${first.id}'",
        );
        await h.engine.resumePending();
        await h.engine.whenIdle();
        return h;
      }))!;
      final held = (await tester.runAsync(() => h.rig.queue.items('b1')))!
          .where((i) => i.state == 'held')
          .toList();
      await show(tester, sourceOf(h));
      await tester.tap(find.byKey(const ValueKey('import-files')));
      await tester.pump();
      await frames(tester);
      final discard = find.byKey(
        ValueKey('import-item-discard-${held.single.id}'),
      );
      expect(discard, findsOneWidget);

      await tester.tap(discard);
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text('Discard'),
        ),
      );
      await tester.pump();
      // The share's end is the last thing to reach the screen.
      await framesUntil(tester, find.text('Done'));

      final after = (await tester.runAsync(() => h.rig.queue.items('b1')))!;
      expect(after.map((i) => i.state), ['skipped', 'done']);
      expect(after.first.reason, 'discarded');
      expect(find.text('Left out · You discarded it.'), findsOneWidget);
      expect(find.text('Done'), findsOneWidget);
      expect(discard, findsNothing);
    }, timeout: _limit);

    testWidgets('a batch this process runs keeps Resume and Cancel', (
      tester,
    ) async {
      final h = (await tester.runAsync(() async {
        final h = await boot();
        configure(h, [40]);
        h.server.loseResponse = (r) => r.method == 'PATCH';
        await h.engine.submit(await h.stage());
        await h.engine.whenIdle();
        return h;
      }))!;
      await show(tester, sourceOf(h));

      expect(resume, findsOneWidget);
      expect(cancel, findsOneWidget);
    }, timeout: _limit);
  });

  test('closing ends the streams and takes the engine listener away', () async {
    final h = await boot();
    final source = sourceOf(h);
    final seen = listen(source);
    await until(() => seen.lists.isNotEmpty);
    var progressDone = false;
    source.rows.progress.listen((_) {}, onDone: () => progressDone = true);
    var changesDone = false;
    source.changes.listen((_) {}, onDone: () => changesDone = true);

    await source.close();
    await source.close();
    await Future<void>.delayed(Duration.zero);

    expect(progressDone, isTrue);
    expect(changesDone, isTrue);
    configure(h, [40]);
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
    expect(source.batches, isNull, reason: 'a closed source says nothing');
  }, timeout: _limit);
}

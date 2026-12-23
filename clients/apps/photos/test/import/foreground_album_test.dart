// The foreground import drives the album step of a batch that has an album:
// after the files are linked, in a live run and after a restart, from what the
// queue persisted (album, acknowledgement, add key, asset), never from what the
// engine remembers.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  Future<Harness> boot({
    Harness? restartOf,
    bool albums = true,
    File? at,
    Future<void> Function(String batchId)? beforeRecover,
    Future<void> Function(String batchId)? beforeJoin,
  }) => Harness.open(
    executor: NativeDatabase(at ?? file),
    restartOf: restartOf,
    albumStep: albums,
    beforeRecover: beforeRecover,
    beforeJoin: beforeJoin,
    watchEvery: const Duration(hours: 1),
  );

  setUp(() {
    dir = Directory.systemTemp.createTempSync('stube-album-step-');
    file = File('${dir.path}/queue.db');
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  Future<void> acknowledge(Harness h) => h.rig.queue.acknowledgeAudience(
    'b1',
    albumId: 'album-1',
    role: 'owner',
    shared: false,
    now: h.rig.clock,
  );

  Future<void> choose(Harness h, {bool ack = true}) async {
    await h.rig.queue.chooseAlbum('b1', albumId: 'album-1', role: 'owner');
    if (ack) await acknowledge(h);
  }

  // A share of [sizes.length] files, confirmed and adopted, never started; its
  // batch points at an album unless [album] is false.
  Future<void> adopt(
    Harness h,
    List<int> sizes, {
    bool album = true,
    bool ack = true,
  }) async {
    h.bridge.items = sizes.length;
    for (var i = 0; i < sizes.length; i++) {
      h.bridge.declared[i] = sizes[i];
    }
    final decision = await h.intake.confirm(await h.stage());
    expect(decision.adoption, Adoption.adopted);
    if (album) await choose(h, ack: ack);
  }

  // The library holds the asset of the file of [size].
  void inLibrary(Harness h, int size) =>
      h.rig.albums.library[blake3Of(shared(size))] = 'asset-$size';

  Future<List<ImportItemRow>> rows(Harness h) => h.rig.queue.items('b1');

  Future<List<String>> states(Harness h) async => [
    for (final r in await rows(h)) r.state,
  ];

  Iterable<ImportPhase> phases(Harness h) =>
      h.events.where((e) => e.batchId == 'b1').map((e) => e.phase);

  bool stagedLeft(Harness h, ImportItemRow r) =>
      File('${h.rig.area.accountDirectory.path}/${r.batchId}/${r.stagedName}')
          .existsSync();

  // The first run: files uploaded and linked, nothing in the library yet.
  Future<void> linkedOnly(Harness h) async {
    await h.engine.resumePending();
    await h.engine.whenIdle();
    expect(await states(h), everyElement('waiting_asset'));
  }

  void later(Harness h, Duration d) => h.rig.clock = h.rig.clock.add(d);

  group('a live run', () {
    test('adds each file under its persisted key, then finishes', () async {
      late final Harness c;
      c = await boot(beforeJoin: (_) => choose(c));
      a = c;
      c.bridge.items = 2;
      c.bridge.declared[0] = 40;
      c.bridge.declared[1] = 41;
      inLibrary(c, 40);
      inLibrary(c, 41);

      await c.engine.submit(await c.stage());
      await c.engine.whenIdle();

      final done = await rows(c);
      expect(done.map((r) => r.state), ['done', 'done']);
      expect(done.every((r) => r.albumAdded), isTrue);
      expect(c.rig.albums.adds.map((x) => x.album), everyElement('album-1'));
      expect(c.rig.albums.adds.map((x) => x.key), done.map((r) => r.addKey));
      expect(c.rig.albums.listReads, 1, reason: 'one list for the whole pass');
      expect(c.events.last.phase, ImportPhase.done);
      expect(c.events.last.settled, 2);
      expect(c.events.last.leftOut, 0, reason: 'new links, added to the album');
      expect(done.any((r) => stagedLeft(c, r)), isFalse);
    });

    test(
      'the_library_is_told_at_once_when_the_album_step_found_the_assets',
      () async {
        late final Harness c;
        c = await boot(beforeJoin: (_) => choose(c));
        a = c;
        c.bridge.items = 1;
        c.bridge.declared[0] = 40;
        inLibrary(c, 40);

        await c.engine.submit(await c.stage());
        await c.engine.whenIdle();
        await Future<void>.delayed(Duration.zero);

        expect(c.events.last.phase, ImportPhase.done);
        expect(c.libraryChanges, [
          'b1',
        ], reason: 'the assets are known: no look');
      },
    );

    test('a library hit whose album step completes stays left out, not '
        'added, though the step clears its reason', () async {
      late final Harness c;
      c = await boot(beforeJoin: (_) => choose(c));
      a = c;
      c.bridge.items = 1;
      c.bridge.declared[0] = 40;
      c.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-40';
      inLibrary(c, 40);

      await c.engine.submit(await c.stage());
      await c.engine.whenIdle();

      final row = (await rows(c)).single;
      expect(row.state, 'done');
      expect(row.albumAdded, isTrue);
      expect(row.reason, isNull, reason: 'the album step cleared it');
      expect([row.fileId, row.assetId], [null, 'asset-40']);
      expect(c.events.last.phase, ImportPhase.done);
      expect(c.events.last.settled, 1);
      expect(c.events.last.leftOut, 1);
    });

    test('album work that is still pending counts as neither added nor '
        'left out, and is left out once it settles', () async {
      late final Harness c;
      c = await boot(beforeJoin: (_) => choose(c));
      a = c;
      c.bridge.items = 1;
      c.bridge.declared[0] = 40;
      c.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-40';
      inLibrary(c, 40);
      c.rig.albums.loseNextAnswer = true;

      await c.engine.submit(await c.stage());
      await c.engine.whenIdle();

      expect(await states(c), ['adding_to_album']);
      expect(c.events.last.phase, ImportPhase.paused);
      expect([c.events.last.settled, c.events.last.leftOut], [0, 0]);

      later(c, const Duration(hours: 1));
      await c.engine.resume('b1');
      await c.engine.whenIdle();

      expect(await states(c), ['done']);
      expect(c.events.last.phase, ImportPhase.done);
      expect([c.events.last.settled, c.events.last.leftOut], [1, 1]);
    });

    test('a timely send answered late still counts', () async {
      a = await boot();
      await adopt(a, [40]);
      inLibrary(a, 40);
      final entered = Completer<void>();
      final letGo = Completer<void>();
      a.rig.albums.afterAdd = () async {
        entered.complete();
        await letGo.future;
      };

      final run = a.engine.resumePending();
      await entered.future.timeout(const Duration(seconds: 3));
      letGo.complete();
      await run;
      await a.engine.whenIdle();

      expect(await states(a), ['done']);
      expect(a.events.last.phase, ImportPhase.done);
    });
  });

  group('a batch without an album', () {
    test('finishes as it does with no album step, and asks nothing', () async {
      a = await boot();
      await adopt(a, [40, 41], album: false);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      final other = await boot(at: File('${dir.path}/plain.db'), albums: false);
      addTearDown(other.rig.dispose);
      await adopt(other, [40, 41], album: false);
      await other.engine.resumePending();
      await other.engine.whenIdle();

      expect(await states(a), ['done', 'done']);
      expect(a.rig.albums.calls, isEmpty);
      String shape(Harness h) =>
          h.events.map((e) => '${e.phase}${e.settled}/${e.total}').join(',');
      expect(shape(a), shape(other));
      expect(a.server.seen.length, other.server.seen.length);
    });
  });

  group('the wait for the asset', () {
    test(
      'is not looked at before it is due, and picked up when it is',
      () async {
        a = await boot();
        await adopt(a, [40, 41]);
        await linkedOnly(a);
        expect(a.rig.albums.lookups, 2);
        expect(a.events.last.phase, ImportPhase.paused);
        expect(a.events.last.pausedFor, 'waiting_asset');
        expect(a.events.last.settled, 0);

        inLibrary(a, 40);
        inLibrary(a, 41);
        await a.engine.resume('b1');
        await a.engine.whenIdle();
        expect(a.rig.albums.lookups, 2, reason: 'not due: nothing was asked');
        expect(a.rig.albums.adds, isEmpty);

        later(a, const Duration(seconds: 2));
        await a.engine.resume('b1');
        await a.engine.whenIdle();
        expect(await states(a), ['done', 'done']);
        expect(a.rig.albums.adds, hasLength(2));
        expect(a.events.last.phase, ImportPhase.done);
      },
    );

    test('a parked wait is looked at again by the next run', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      later(a, const Duration(minutes: 6));
      await a.engine.resume('b1');
      await a.engine.whenIdle();
      expect((await rows(a)).single.reason, ImportQueue.assetParked);

      inLibrary(a, 40);
      await a.engine.resume('b1');
      await a.engine.whenIdle();

      expect(await states(a), ['done']);
      expect(a.rig.albums.adds, hasLength(1));
    });

    test('is picked up after a restart, by the same asset step', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      later(b, const Duration(seconds: 2));
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, {'b1': Submission.queued});
      expect(await states(b), ['done']);
      expect(b.rig.albums.adds, hasLength(1));
    });

    test('a restart before it is due asks nothing', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      final asked = a.rig.albums.calls.length;
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(b.rig.albums.calls.length, asked);
      expect(await states(b), ['waiting_asset']);
      expect(b.events.last.phase, ImportPhase.paused);
    });
  });

  group('album-only recovery', () {
    test('sends no upload, no folder, no link: only the album add', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      await linkedOnly(a);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      inLibrary(b, 41);
      later(b, const Duration(seconds: 2));
      final before = b.server.seen.length;
      final folders = b.rig.landingFiles.calls;
      final links = b.rig.files.sent.length;
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(await states(b), ['done', 'done']);
      expect(b.server.seen.length, before, reason: 'no upload request');
      expect(b.rig.landingFiles.calls, folders, reason: 'no landing folder');
      expect(b.rig.files.sent.length, links, reason: 'no link');
      expect(b.rig.plannerServer.lookups, isEmpty, reason: 'no plan');
      expect(b.rig.albums.adds, hasLength(2));
      expect(b.events.last.phase, ImportPhase.done);
    });
  });

  group('the add key', () {
    test('is the persisted one on every attempt, across a restart', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      inLibrary(a, 40);
      inLibrary(a, 41);
      a.rig.albums.loseNextAnswer = true;
      await a.engine.resumePending();
      await a.engine.whenIdle();
      expect(await states(a), ['adding_to_album', 'done']);
      expect(a.rig.albums.adds, hasLength(2));
      await a.engine.resume('b1');
      await a.engine.whenIdle();
      expect(a.rig.albums.adds, hasLength(2), reason: 'the retry is not due');
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      later(b, const Duration(hours: 1));
      await b.engine.resumePending();
      await b.engine.whenIdle();

      final keys = {for (final r in await rows(b)) r.id: r.addKey};
      final sent = b.rig.albums.adds;
      expect(sent, hasLength(3));
      expect(sent[0].key, keys['b1:s0']);
      expect(sent[2].key, keys['b1:s0'], reason: 'the same key again');
      expect(sent[1].key, keys['b1:s1']);
      expect(await states(b), ['done', 'done']);
    });
  });

  group('the audience', () {
    test('an unacknowledged album is held, and never acknowledged', () async {
      a = await boot();
      await adopt(a, [40], ack: false);
      inLibrary(a, 40);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      await a.engine.resume('b1');
      await a.engine.whenIdle();

      final batch = await a.rig.queue.batch('b1');
      expect(await states(a), ['held']);
      expect((await rows(a)).single.reason, 'audience_unconfirmed');
      expect(batch!.albumAck, isNull);
      expect(a.rig.albums.adds, isEmpty);
      expect(a.events.last.phase, ImportPhase.paused);
      expect(a.events.last.pausedFor, 'audience_unconfirmed');
      expect(a.events.last.settled, 0, reason: 'a hold is not done');

      await acknowledge(a);
      await a.engine.resume('b1');
      await a.engine.whenIdle();
      expect(await states(a), ['done']);
      expect(a.rig.albums.adds, hasLength(1));
    });

    test('a hold survives a restart, and nothing is added', () async {
      a = await boot();
      await adopt(a, [40], ack: false);
      inLibrary(a, 40);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty, reason: 'a held item is not work');
      expect(await states(b), ['held']);
      expect(b.rig.albums.adds, isEmpty);
    });
  });

  group('the session', () {
    test('a household the session is not bound to: nothing is asked', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      later(b, const Duration(seconds: 2));
      final asked = b.rig.albums.calls.length;
      b.rig.now = SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: ada,
        household: 'h2',
      );
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, {'b1': Submission.parked});
      expect(b.rig.albums.calls.length, asked);
      expect(await states(b), ['waiting_asset']);
    });

    test('a household switch during the pass stops it with its name', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      inLibrary(a, 40);
      inLibrary(a, 41);
      a.rig.albums.afterLookup = () async {
        a.rig.albums.afterLookup = null;
        a.rig.now = SendConditions(
          network: const NetworkState(link: NetworkLink.wifi),
          session: ada,
          household: 'h2',
        );
      };

      await a.engine.resumePending();
      await a.engine.whenIdle();

      expect(a.rig.albums.adds, isEmpty);
      expect(a.events.last.phase, ImportPhase.paused);
      expect(a.events.last.pausedFor, 'household_mismatch');
    });

    test('an epoch that moved while the batches are read: nothing', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      await a.crash();

      late final Harness b;
      b = await boot(
        restartOf: a,
        beforeRecover: (_) async {
          await b.rig.queue.database.customStatement(
            'UPDATE import_scope SET epoch = epoch + 1',
          );
        },
      );
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      later(b, const Duration(seconds: 2));
      final asked = b.rig.albums.calls.length;
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.rig.albums.calls.length, asked);
    });

    test('a sign-out while the asset is looked up stops the pass', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      inLibrary(a, 40);
      inLibrary(a, 41);
      a.rig.albums.afterLookup = () async {
        a.rig.albums.afterLookup = null;
        await a.engine.signOut();
      };

      await a.engine.resumePending();
      await a.engine.whenIdle();

      expect(a.rig.albums.adds, isEmpty);
      expect(a.rig.albums.lookups, 1, reason: 'the second file is not asked');
      expect(phases(a), isNot(contains(ImportPhase.done)));
      expect(a.events.last.phase, ImportPhase.cancelled);
    });
  });

  group('cancellation', () {
    test('a cancelled batch is not driven after a restart', () async {
      a = await boot();
      await adopt(a, [40]);
      await linkedOnly(a);
      await a.engine.cancel('b1');
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      later(b, const Duration(seconds: 2));
      final asked = b.rig.albums.calls.length;
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(b.rig.albums.calls.length, asked);
    });

    test('a cancel while an add is in flight ends the run, once', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      inLibrary(a, 40);
      inLibrary(a, 41);
      final entered = Completer<void>();
      final letGo = Completer<void>();
      a.rig.albums.afterAdd = () async {
        a.rig.albums.afterAdd = null;
        entered.complete();
        await letGo.future;
      };

      await a.engine.resumePending();
      await entered.future.timeout(const Duration(seconds: 3));
      await a.engine.cancel('b1');
      letGo.complete();
      await a.engine.whenIdle();

      expect(a.rig.albums.adds, hasLength(1), reason: 'the second is not sent');
      expect(phases(a), isNot(contains(ImportPhase.done)));
      expect(a.events.last.phase, ImportPhase.cancelled);
      expect((await rows(a)).map((r) => r.state), isNot(contains('done')));
    });
  });

  group('an answer that comes when the run is no longer live', () {
    test('is not recorded after a sign-out', () async {
      a = await boot();
      await adopt(a, [40]);
      inLibrary(a, 40);
      final entered = Completer<void>();
      final letGo = Completer<void>();
      a.rig.albums.afterAdd = () async {
        entered.complete();
        await letGo.future;
      };

      await a.engine.resumePending();
      await entered.future.timeout(const Duration(seconds: 3));
      await a.engine.signOut();
      letGo.complete();
      await a.engine.whenIdle();

      expect(await rows(a), isEmpty);
      expect(phases(a), isNot(contains(ImportPhase.done)));
      expect(a.events.last.phase, ImportPhase.cancelled);
    });

    test(
      'is not recorded after the epoch moved on without this handle',
      () async {
        a = await boot();
        await adopt(a, [40]);
        inLibrary(a, 40);
        final entered = Completer<void>();
        final letGo = Completer<void>();
        a.rig.albums.afterAdd = () async {
          entered.complete();
          await letGo.future;
        };

        await a.engine.resumePending();
        await entered.future.timeout(const Duration(seconds: 3));
        await a.rig.queue.database.customStatement(
          'UPDATE import_scope SET epoch = epoch + 1',
        );
        letGo.complete();
        await a.engine.whenIdle();

        final row = (await rows(a)).single;
        expect(row.state, 'adding_to_album');
        expect(row.albumAdded, isFalse);
        expect(phases(a), isNot(contains(ImportPhase.done)));
        expect(a.events.last.phase, ImportPhase.cancelled);
      },
    );
  });

  group('one run per batch', () {
    test('concurrent and repeated calls add once, and never again', () async {
      a = await boot();
      await adopt(a, [40, 41]);
      await linkedOnly(a);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      inLibrary(b, 40);
      inLibrary(b, 41);
      later(b, const Duration(seconds: 2));
      await Future.wait([
        b.engine.resumePending(),
        b.engine.resumePending(),
        b.engine.resumePending(),
      ]);
      await b.engine.whenIdle();
      final again = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(again, isEmpty);
      expect(b.rig.albums.adds, hasLength(2));
      expect(
        b.events
            .where((e) => e.batchId == 'b1' && e.phase == ImportPhase.queued)
            .length,
        1,
      );
      await b.crash();

      final c = await boot(restartOf: b);
      addTearDown(c.rig.dispose);
      expect(await c.engine.resumePending(), isEmpty);
      await c.engine.whenIdle();
      expect(
        c.rig.albums.adds,
        hasLength(2),
        reason: 'a confirmed add is final',
      );
    });
  });

  group('progress and staging', () {
    test(
      'a pending album step keeps the staged bytes and is not done',
      () async {
        a = await boot();
        await adopt(a, [40, 41]);
        inLibrary(a, 40);
        await a.engine.resumePending();
        await a.engine.whenIdle();

        final all = await rows(a);
        expect(all.map((r) => r.state), ['done', 'waiting_asset']);
        expect(a.events.last.phase, ImportPhase.paused);
        expect(a.events.last.settled, 1);
        expect(a.events.last.total, 2);
        expect(
          all.every((r) => stagedLeft(a, r)),
          isTrue,
          reason: 'the batch is not finished, so its staging stays',
        );

        inLibrary(a, 41);
        later(a, const Duration(seconds: 2));
        await a.engine.resume('b1');
        await a.engine.whenIdle();
        expect(a.events.last.phase, ImportPhase.done);
        expect(a.events.last.settled, 2);
        expect(all.any((r) => stagedLeft(a, r)), isFalse);
      },
    );
  });
}

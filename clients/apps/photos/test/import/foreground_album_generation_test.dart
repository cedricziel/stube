// The album step is bound to the generation of the run that started it: once
// the account moved on (even on the same queue handle, which follows a new
// sign-in), the old run sends nothing more and its answers write nothing.

import 'dart:async';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:stube_core/upload.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  Future<Harness> boot({Harness? restartOf, File? at}) => Harness.open(
    executor: NativeDatabase(at ?? file),
    restartOf: restartOf,
    albumStep: true,
    watchEvery: const Duration(hours: 1),
  );

  setUp(() {
    dir = Directory.systemTemp.createTempSync('stube-album-generation-');
    file = File('${dir.path}/queue.db');
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  Future<void> adopt(Harness h, {bool inLibrary = true}) async {
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
    await h.intake.confirm(await h.stage());
    await h.rig.queue.chooseAlbum('b1', albumId: 'album-1', role: 'owner');
    await h.rig.queue.acknowledgeAudience(
      'b1',
      albumId: 'album-1',
      role: 'owner',
      shared: false,
      now: h.rig.clock,
    );
    if (inLibrary) h.rig.albums.library[blake3Of(shared(40))] = 'asset-40';
  }

  // The account moved on to a new generation, and this handle followed.
  Future<void> moveOn(Harness h) async {
    await h.rig.queue.database.customStatement(
      'UPDATE import_scope SET epoch = epoch + 1',
    );
    await h.rig.queue.recoverAfterSignIn();
  }

  // What a stale write could change of the item.
  Future<List<Object?>> shape(Harness h) async {
    final r = (await h.rig.queue.items('b1')).single;
    return [
      r.state,
      r.reason,
      r.assetId,
      r.attempts,
      r.nextAttemptAt,
      r.addKey,
      r.albumAdded,
      r.assetWaitSince,
    ];
  }

  // Holds the answer of a call of the fake album server until [release].
  ({
    Completer<void> entered,
    void Function() release,
    Future<void> Function() hold,
  })
  gate() {
    final entered = Completer<void>();
    final letGo = Completer<void>();
    return (
      entered: entered,
      release: letGo.complete,
      hold: () async {
        entered.complete();
        await letGo.future;
      },
    );
  }

  Future<void> reached(Completer<void> c) =>
      c.future.timeout(const Duration(seconds: 3));

  group('a run that lost its generation while a request was held', () {
    test('the lookup: nothing more is asked, nothing is written', () async {
      a = await boot();
      await adopt(a);
      final held = gate();
      a.rig.albums.afterLookup = held.hold;

      await a.engine.resumePending();
      await reached(held.entered);
      await moveOn(a);
      final before = await shape(a);
      held.release();
      await a.engine.whenIdle();

      expect(a.rig.albums.calls, ['lookup']);
      expect(await shape(a), before);
      expect(a.events.last.phase, ImportPhase.cancelled);
    });

    test('the album list: nothing more is asked or written', () async {
      a = await boot();
      await adopt(a);
      final held = gate();
      a.rig.albums.afterList = held.hold;

      await a.engine.resumePending();
      await reached(held.entered);
      await moveOn(a);
      final before = await shape(a);
      held.release();
      await a.engine.whenIdle();

      expect(a.rig.albums.calls, ['lookup', 'list']);
      expect(await shape(a), before);
      expect(a.events.last.phase, ImportPhase.cancelled);
    });

    test('the add: its answer is not recorded under the new epoch', () async {
      a = await boot();
      await adopt(a);
      final held = gate();
      a.rig.albums.afterAdd = held.hold;

      await a.engine.resumePending();
      await reached(held.entered);
      await moveOn(a);
      final before = await shape(a);
      held.release();
      await a.engine.whenIdle();

      expect(a.rig.albums.calls, ['lookup', 'list', 'add']);
      expect(before[0], 'adding_to_album');
      expect(await shape(a), before);
      expect(a.events.last.phase, ImportPhase.cancelled);
    });

    test(
      'the add, with a new run on the same ids: its outcome stands',
      () async {
        a = await boot();
        await adopt(a);
        final held = gate();
        a.rig.albums.afterAdd = held.hold;
        await a.engine.resumePending();
        await reached(held.entered);
        a.rig.albums.afterAdd = null;
        await a.rig.queue.database.customStatement(
          'UPDATE import_scope SET epoch = epoch + 1',
        );

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        b.rig.albums.script.add(
          AlbumAddRejected(
            UploadServerFailure(status: 403, problemType: 'about:blank'),
          ),
        );
        await b.engine.resumePending();
        await b.engine.whenIdle();
        final own = await shape(b);
        held.release();
        await a.engine.whenIdle();

        final row = (await b.rig.queue.items('b1')).single;
        expect(row.state, 'held');
        expect(row.reason, 'album_refused');
        expect(row.albumAdded, isFalse);
        expect(await shape(b), own, reason: 'the old answer wrote nothing');
      },
    );
  });

  group('a run that stopped being current', () {
    test('sends no list after the lookup', () async {
      a = await boot();
      await adopt(a);
      final held = gate();
      a.rig.albums.afterLookup = held.hold;

      await a.engine.resumePending();
      await reached(held.entered);
      a.rig.queue.closeForSignOut();
      held.release();
      await a.engine.whenIdle();

      expect(a.rig.albums.calls, ['lookup']);
    });

    test('sends no add after the list', () async {
      a = await boot();
      await adopt(a);
      final held = gate();
      a.rig.albums.afterList = held.hold;

      await a.engine.resumePending();
      await reached(held.entered);
      a.rig.queue.closeForSignOut();
      held.release();
      await a.engine.whenIdle();

      expect(a.rig.albums.calls, ['lookup', 'list']);
      expect(a.rig.albums.adds, isEmpty);
    });

    test('sends no lookup when it is asked right before it', () async {
      a = await boot();
      await adopt(a, inLibrary: false);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      a.rig.clock = a.rig.clock.add(const Duration(seconds: 2));
      final asked = a.rig.albums.calls.length;
      var checks = 0;

      final out = await a.rig.adder.step(
        'b1:s0',
        wake: true,
        isCurrent: () => ++checks <= 1,
      );

      expect(out.result, AlbumResult.stale);
      expect(a.rig.albums.calls.length, asked, reason: 'no lookup was sent');
    });
  });

  group('a step bound to an older epoch', () {
    test('writes nothing and sends nothing', () async {
      a = await boot();
      await adopt(a, inLibrary: false);
      await a.engine.resumePending();
      await a.engine.whenIdle();
      a.rig.clock = a.rig.clock.add(const Duration(seconds: 2));
      final old = a.rig.queue.epoch;
      await moveOn(a);
      final before = await shape(a);
      final asked = a.rig.albums.calls.length;

      await expectLater(
        a.rig.adder.step('b1:s0', wake: true, epoch: old),
        throwsA(isA<ImportStaleGeneration>()),
      );

      expect(a.rig.albums.calls.length, asked);
      expect(await shape(a), before);
    });
  });

  group('an adder over another queue', () {
    test('is refused before any request, and nothing is written', () async {
      a = await boot();
      await adopt(a);
      final other = await boot(at: File('${dir.path}/other.db'));
      addTearDown(other.rig.dispose);
      final before = await shape(a);

      expect(
        () => ForegroundImport(
          intake: a.intake,
          queue: a.rig.queue,
          area: a.rig.area,
          planner: a.planner,
          uploader: a.uploader,
          linker: a.rig.linker,
          landing: a.rig.landing,
          cancellation: a.rig.cancellation,
          albumAdder: other.rig.adder,
        ),
        throwsArgumentError,
      );

      expect(a.rig.albums.calls, isEmpty);
      expect(other.rig.albums.calls, isEmpty);
      expect(await shape(a), before);
    });
  });
}

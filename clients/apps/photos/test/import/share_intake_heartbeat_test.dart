// The lease heartbeat of a platform copy (task 4.2b, Dart side): the progress
// events of a long copy keep the batch's lease alive, with at most one lease
// write in flight and the rest coalesced into one follow-up, and the copy does
// not return, whether it succeeded, failed or was cancelled, until the last of
// them has ended: no heartbeat write races the completion of the copy, the
// cancellation or the deletion of the batch. The writes are held at the staging
// area's own 'lease' step.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'share_intake_support.dart';

void main() {
  late Rig rig;
  late Reader reader;
  late FakeBridge bridge;
  late ShareIntake intake;

  // What the lease writes did, as the staging area reports them.
  var starts = 0;
  var inFlight = 0;
  var maxInFlight = 0;
  var lateWrites = 0;
  var failNext = 0;
  Completer<void>? hold;
  String? batchDir;

  setUp(() async {
    starts = 0;
    inFlight = 0;
    maxInFlight = 0;
    lateWrites = 0;
    failNext = 0;
    hold = null;
    batchDir = null;
    rig = await Rig.open();
    reader = Reader();
    bridge = FakeBridge()..items = 1;
    intake = ShareIntake(
      gate: ShareGate(read: reader.call, area: rig.area, queue: rig.queue),
      bridge: bridge,
      newBatchId: () => 'b1',
    );
    rig.area.onStep = (step) async {
      if (step == 'lease') {
        starts++;
        inFlight++;
        if (inFlight > maxInFlight) maxInFlight = inFlight;
        await hold?.future;
        final dir = batchDir;
        if (dir != null && !Directory(dir).existsSync()) lateWrites++;
        if (failNext > 0) {
          failNext--;
          inFlight--;
          throw const FileSystemException('planted');
        }
      } else if (step == 'leased') {
        inFlight--;
      }
    };
  });
  tearDown(() async {
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
  });

  Future<StageOutcome> stage() => intake.stage(bridge.active!, h1, 1);

  // A copy that fires [events] progress events at once, holds the heartbeat
  // when [held], lets them arrive and answers [answer].
  void copy({
    required int events,
    bool held = false,
    NativeCopy? answer,
    Object? fail,
  }) {
    bridge.onCopy = (index, dir, name) async {
      batchDir = dir;
      if (held) hold = Completer<void>();
      for (var i = 0; i < events; i++) {
        bridge.controller.add(CopyProgress(1, index, i));
      }
      await Future<void>.delayed(const Duration(milliseconds: 30));
      if (fail != null) throw fail;
      return answer;
    };
  }

  Future<void> quiet([int ms = 150]) =>
      Future<void>.delayed(Duration(milliseconds: ms));

  group('a held heartbeat', () {
    late Completer<void> copyReturned;

    setUp(() {
      // ShareIntake stops listening to progress when the platform copy
      // returns or throws, before it waits for the held lease write.
      // Keep the quiet window after this point to catch a premature return.
      copyReturned = Completer<void>();
      bridge.controller.onCancel = () => copyReturned.complete();
    });

    test('keeps the copy from returning, coalesces the rapid events into one '
        'follow-up and leaves no write after the copy', () async {
      copy(events: 5, held: true);
      var done = false;
      final out = stage().then((o) {
        done = true;
        return o;
      });

      await copyReturned.future;
      await quiet();
      expect(starts, 2, reason: 'the batch, and one heartbeat in flight');
      expect(inFlight, 1);
      expect(done, isFalse, reason: 'the copy waits for its heartbeat');

      hold!.complete();
      expect(await out, isA<Staged>());

      expect(
        starts,
        4,
        reason: 'the batch, the heartbeat, one coalesced follow-up, the end',
      );
      expect(maxInFlight, 1, reason: 'never two lease writes at once');
      final before = starts;
      await quiet();
      expect(starts, before, reason: 'nothing writes after the copy');
      expect(lateWrites, 0);
      expect(File('$batchDir/lease.tmp').existsSync(), isFalse);
      expect(File('$batchDir/lease').existsSync(), isTrue);
    });

    test('a cancelled copy leaves the batch in place until the heartbeat has '
        'ended, and nothing writes into the deleted batch', () async {
      copy(events: 3, held: true, answer: const NativeCancelled());
      var done = false;
      final out = stage().then((o) {
        done = true;
        return o;
      });

      await copyReturned.future;
      await quiet();
      expect(done, isFalse);
      expect(Directory(batchDir!).existsSync(), isTrue);
      expect(starts, 2);

      hold!.complete();
      await out;

      expect(Directory(batchDir!).existsSync(), isFalse);
      expect(lateWrites, 0);
      final before = starts;
      await quiet();
      expect(starts, before);
      expect(maxInFlight, 1);
      expect(await rig.area.stagedBytes(), 0);
    });

    test('a copy that failed leaves the batch in place until the heartbeat has '
        'ended, and the failure is the copy\'s own', () async {
      copy(
        events: 3,
        held: true,
        fail: const PlatformCopyFailed('cleanup_failed'),
      );
      var done = false;
      final out = stage().then((o) {
        done = true;
        return o;
      });

      await copyReturned.future;
      await quiet();
      expect(done, isFalse);
      expect(Directory(batchDir!).existsSync(), isTrue);

      hold!.complete();
      expect(
        await out,
        isA<StageRefused>().having(
          (o) => o.reason,
          'reason',
          Ineligible.unavailable,
        ),
      );

      expect(Directory(batchDir!).existsSync(), isFalse);
      expect(lateWrites, 0);
      expect(maxInFlight, 1);
      final before = starts;
      await quiet();
      expect(starts, before);
    });

    test(
      'an event that arrives after the copy returned starts no write',
      () async {
        copy(events: 1, held: true);
        final out = stage();

        await copyReturned.future;
        expect(starts, 2);
        bridge.controller.add(CopyProgress(1, 0, 9));
        await quiet();
        hold!.complete();
        expect(await out, isA<Staged>());

        expect(starts, 3, reason: 'the batch, the heartbeat, the end');
        expect(maxInFlight, 1);
        final before = starts;
        await quiet();
        expect(starts, before);
      },
    );
  });

  group('the heartbeat without a hold', () {
    test('rapid events make at most one write and one follow-up, and a lease '
        'write does land while the copy runs', () async {
      copy(events: 20);
      final out = await stage();

      expect(out, isA<Staged>());
      final heartbeats = starts - 2;
      expect(heartbeats, inInclusiveRange(1, 2));
      expect(maxInFlight, 1);
      expect(lateWrites, 0);
      final before = starts;
      await quiet();
      expect(starts, before);
    });

    test('no event, no heartbeat', () async {
      copy(events: 0);
      expect(await stage(), isA<Staged>());
      expect(starts, 2, reason: 'the batch and the end of the copy only');
    });

    test('a heartbeat that fails neither masks the copy nor throws out of the '
        'drain', () async {
      bridge.onCopy = (index, dir, name) async {
        batchDir = dir;
        failNext = 2;
        for (var i = 0; i < 5; i++) {
          bridge.controller.add(CopyProgress(1, index, i));
        }
        await Future<void>.delayed(const Duration(milliseconds: 30));
        return null;
      };

      expect(await stage(), isA<Staged>());
      expect(failNext, 0, reason: 'both heartbeats were attempted and failed');
      expect(maxInFlight, 1);
    });
  });
}

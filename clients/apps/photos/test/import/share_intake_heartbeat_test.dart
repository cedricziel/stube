// The lease heartbeat of a platform copy (task 4.2b, Dart side): the progress
// events of a long copy keep the batch's lease alive, with at most one lease
// write in flight and the rest coalesced into one follow-up, and the copy does
// not return, whether it succeeded, failed or was cancelled, until the last of
// them has ended: no heartbeat write races the completion of the copy, the
// cancellation or the deletion of the batch. The writes are held at the staging
// area's own 'lease' step.
//
// No test waits for a fixed time to let something happen: a copy answers only
// once its heartbeat has entered its write (`entered`), the test reads the copy's
// answer (`answered`) and the intake's stop of listening (`copyReturned`) as
// boundaries and the end of the drain as the staging call's own return, and
// every held write is released and every staging call
// awaited in the tear-down, so nothing runs after the rig is disposed.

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

  // The boundaries: a lease write has started (`starts` reached a count), the
  // platform copy has answered, and the staging calls the test left running.
  final entered = <({int count, Completer<void> done})>[];
  var answered = Completer<void>();
  // The intake stopped listening to progress: the platform copy returned or
  // threw, and the intake is now waiting for the held lease write (main's
  // `onCancel` barrier). Completed at most once however often it fires.
  var copyReturned = Completer<void>();
  final running = <Future<Object?>>[];

  setUp(() async {
    starts = 0;
    inFlight = 0;
    maxInFlight = 0;
    lateWrites = 0;
    failNext = 0;
    hold = null;
    batchDir = null;
    entered.clear();
    answered = Completer<void>();
    copyReturned = Completer<void>();
    running.clear();
    rig = await Rig.open();
    reader = Reader();
    bridge = FakeBridge()..items = 1;
    // ShareIntake stops listening to progress when the platform copy returns or
    // throws, before it waits for the held lease write; the quiet checks that
    // follow start from this point, so a premature return is caught.
    bridge.controller.onCancel = () {
      if (!copyReturned.isCompleted) copyReturned.complete();
    };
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
        for (final waiter in entered) {
          if (starts >= waiter.count && !waiter.done.isCompleted) {
            waiter.done.complete();
          }
        }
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
    // Whatever an assertion left held or running ends before the rig goes: a
    // lease or manifest write never runs against a disposed rig.
    final held = hold;
    if (held != null && !held.isCompleted) held.complete();
    await Future.wait(
      running.map(
        (call) => call.then<Object?>((_) => null, onError: (_) => null),
      ),
    );
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
  });

  Future<StageOutcome> stage() {
    final call = intake.stage(bridge.active!, h1, 1);
    running.add(call);
    return call;
  }

  /// Completes when a lease write has started [count] times in all.
  Future<void> writeStarted(int count) {
    if (starts >= count) return Future<void>.value();
    final waiter = (count: count, done: Completer<void>());
    entered.add(waiter);
    return waiter.done.future;
  }

  // A copy that fires [events] progress events at once, holds the heartbeat
  // when [held], waits until every event was handled by the intake and the
  // heartbeat has entered its write (the first event started it, the rest were
  // coalesced behind it), marks its answer as a boundary and answers [answer].
  void copy({
    required int events,
    bool held = false,
    NativeCopy? answer,
    Object? fail,
  }) {
    bridge.onCopy = (index, dir, name) async {
      batchDir = dir;
      if (held) hold = Completer<void>();
      if (events > 0) {
        // This listener comes after the intake's own, so when it has seen the
        // last event the intake has handled every one of them.
        final delivered = Completer<void>();
        var seen = 0;
        final watch = bridge.controller.stream.listen((_) {
          if (++seen == events) delivered.complete();
        });
        for (var i = 0; i < events; i++) {
          bridge.controller.add(CopyProgress(1, index, i));
        }
        await delivered.future;
        await watch.cancel();
        await writeStarted(2);
      }
      answered.complete();
      if (fail != null) throw fail;
      return answer;
    };
  }

  /// The copy has answered and the intake has stopped listening (it returned,
  /// threw or was cancelled and now waits for its heartbeat); a bounded number of
  /// event-loop turns lets what is waiting for that run as far as it can. The
  /// checks that follow are about what must NOT have happened, so a slow machine
  /// cannot make them fail. A copy that never stops listening fails here instead
  /// of hanging the test.
  Future<void> afterAnswer() async {
    await answered.future;
    await copyReturned.future.timeout(
      const Duration(seconds: 20),
      onTimeout: () => fail('the intake never stopped listening to progress'),
    );
    await pumpEventQueue(times: 50);
  }

  /// Nothing may happen in this time; a negative check, never a readiness wait.
  Future<void> quiet([int ms = 150]) =>
      Future<void>.delayed(Duration(milliseconds: ms));

  group('a held heartbeat', () {
    test('keeps the copy from returning, coalesces the rapid events into one '
        'follow-up and leaves no write after the copy', () async {
      copy(events: 5, held: true);
      var done = false;
      final out = stage().then((o) {
        done = true;
        return o;
      });

      await afterAnswer();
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

      await afterAnswer();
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

      await afterAnswer();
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

        await afterAnswer();
        expect(starts, 2);
        bridge.controller.add(CopyProgress(1, 0, 9));
        await pumpEventQueue(times: 50);
        expect(starts, 2, reason: 'the late event started no write');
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
        final delivered = Completer<void>();
        var seen = 0;
        final watch = bridge.controller.stream.listen((_) {
          if (++seen == 5) delivered.complete();
        });
        for (var i = 0; i < 5; i++) {
          bridge.controller.add(CopyProgress(1, index, i));
        }
        await delivered.future;
        await watch.cancel();
        await writeStarted(2);
        return null;
      };

      expect(await stage(), isA<Staged>());
      expect(failNext, 0, reason: 'both heartbeats were attempted and failed');
      expect(maxInFlight, 1);
    });
  });
}

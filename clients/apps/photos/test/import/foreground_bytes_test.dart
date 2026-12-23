import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/share_eligibility.dart' show Adoption;

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

void main() {
  late Harness h;

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  });
  tearDown(() => h.dispose());

  Future<void> run() async {
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
  }

  List<int> bytes() => [for (final p in h.events) p.bytesDone];

  test('the_bar_follows_the_bytes_of_the_upload_that_runs', () async {
    await run();

    final sending = h.events.where((p) => p.phase == ImportPhase.sending);
    expect(
      sending.map((p) => p.bytesDone).where((b) => b > 0 && b < 40),
      isNotEmpty,
      reason: 'the bar moved while the file was still going up',
    );
    expect(h.events.map((p) => p.bytesTotal).toSet().last, 40);
    expect(h.events.last.phase, ImportPhase.done);
    expect(h.events.last.bytesDone, 40);
    expect(h.events.last.settled, 1);
  });

  test('the_bar_never_goes_back_and_a_finished_file_counts_whole', () async {
    h.bridge.items = 2;
    h.bridge.declared[1] = 24;
    h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';

    await run();

    final seen = bytes();
    expect(seen, orderedEquals([...seen]..sort()), reason: 'never down');
    expect(h.events.last.bytesTotal, 64);
    expect(h.events.last.bytesDone, 64);
    expect(
      h.events.where((p) => p.phase == ImportPhase.sending && p.settled == 1),
      isNotEmpty,
    );
  });

  test('a_file_that_is_already_up_counts_whole_when_a_run_starts', () async {
    // A restart finds an item whose bytes are up and whose link is not done: its bytes are in
    // the total and in what is done from the first reading, whatever state after the upload it is
    // in.
    for (final state in ['linking', 'waiting_asset', 'adding_to_album']) {
      final dir = Directory.systemTemp.createTempSync('stube-bytes-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await Harness.open(
        executor: NativeDatabase(file),
        watchEvery: const Duration(hours: 1),
        albumStep: true,
      );
      first.bridge.items = 1;
      first.bridge.declared[0] = 40;
      final decision = await first.intake.confirm(await first.stage());
      expect(decision.adoption, Adoption.adopted);
      await first.crash();
      final second = await Harness.open(
        executor: NativeDatabase(file),
        restartOf: first,
        albumStep: true,
      );
      addTearDown(second.dispose);
      await second.rig.queue.database.customStatement(
        "UPDATE import_item SET state = '$state', blake3 = '${'ab' * 32}'",
      );

      await second.engine.resumePending();
      await second.engine.whenIdle();

      final readings = second.events.where((p) => p.bytesTotal > 0).toList();
      expect(readings, isNotEmpty, reason: state);
      expect(readings.first.bytesDone, 40, reason: '$state: up from the start');
      expect(second.engine.itemBytes('b1').values, [
        40,
      ], reason: '$state: the engine says the bytes of each item');
      expect(second.engine.itemBytes('nobody'), isEmpty);
    }
  });
}

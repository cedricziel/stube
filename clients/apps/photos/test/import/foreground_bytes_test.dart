import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';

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
}

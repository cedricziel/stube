// A share that is done changes the Library (photos-share-import 4.14, design A20): the engine says
// so once Photos holds the assets of the files it added. Photos makes an asset from the file's
// event a moment after the link (design D6), so the engine looks for them by hash, with a bound,
// and tells the app when it finds some; nothing looks past the bound.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

const _looks = [
  Duration(milliseconds: 5),
  Duration(milliseconds: 10),
  Duration(milliseconds: 20),
];

void main() {
  late Harness h;

  setUp(() async {
    h = await Harness.open(libraryLooks: _looks);
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
  });
  tearDown(() => h.dispose());

  // The lookups the engine made after the plan's own (the plan asks once, before the upload).
  int looksAfterTheShare() => h.rig.plannerServer.lookups.length - 1;

  Future<void> share() async {
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
    expect(h.events.last.phase, ImportPhase.done);
  }

  test('the_library_is_told_when_the_asset_of_an_added_file_appears', () async {
    await share();
    expect(h.libraryChanges, isEmpty, reason: 'Photos has not made it yet');

    h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';
    await until(() => h.libraryChanges.isNotEmpty);
    await Future<void>.delayed(const Duration(milliseconds: 80));

    expect(h.libraryChanges, ['b1'], reason: 'once, and the look stopped');
    final asked = h.rig.plannerServer.lookups.length;
    await Future<void>.delayed(const Duration(milliseconds: 80));
    expect(h.rig.plannerServer.lookups.length, asked, reason: 'nothing more');
  });

  test('the_look_has_an_end_when_the_asset_never_appears', () async {
    await share();

    await Future<void>.delayed(const Duration(milliseconds: 200));

    expect(
      looksAfterTheShare(),
      _looks.length,
      reason: 'one per wait, no more',
    );
    expect(h.libraryChanges, isEmpty);
  });

  test('every_look_asks_only_for_the_assets_not_found_yet', () async {
    h.bridge.items = 2;
    h.bridge.declared[1] = 41;
    await share();
    h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-40';

    await Future<void>.delayed(const Duration(milliseconds: 200));

    final looks = h.rig.plannerServer.lookups.skip(1).toList();
    expect(looks.first, hasLength(2));
    expect(looks.skip(1), everyElement(hasLength(1)), reason: 'one is found');
    expect(h.libraryChanges, ['b1'], reason: 'told when the first was found');
  });

  test('a_share_of_files_the_library_already_held_changes_nothing', () async {
    h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-1';

    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
    await Future<void>.delayed(const Duration(milliseconds: 80));

    expect(h.events.last.phase, ImportPhase.done);
    expect(h.libraryChanges, isEmpty);
    expect(h.rig.plannerServer.lookups, hasLength(1), reason: 'only the plan');
  });

  test('a_share_that_does_not_end_done_looks_for_nothing', () async {
    h.server.failWith = (r) => r.method == 'POST' ? 403 : null;

    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
    await Future<void>.delayed(const Duration(milliseconds: 80));

    expect(h.events.last.phase, ImportPhase.paused);
    expect(h.rig.plannerServer.lookups, hasLength(1));
    expect(h.libraryChanges, isEmpty);
  });

  test('stopping_the_import_stops_the_look', () async {
    await share();

    h.engine.stopWatching();
    await Future<void>.delayed(const Duration(milliseconds: 100));

    expect(looksAfterTheShare(), lessThan(_looks.length));
  });
}

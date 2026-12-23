// "Check in the library" (design A28): the person asks, on a finished share, whether its files
// are found in the library by their hash. A found file has its asset recorded; one not found is
// only shown as not found, never changed; a look that failed says so and is never "not found".

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/remote_access.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

void main() {
  late Directory dir;
  late File file;
  late Harness h;

  Future<Harness> boot({Harness? restartOf, int? limit}) => Harness.open(
    executor: NativeDatabase(file),
    restartOf: restartOf,
    watchEvery: const Duration(hours: 1),
    libraryCheckLimit: limit,
  );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-library-check-');
    file = File('${dir.path}/queue.db');
    h = await boot();
  });
  tearDown(() async {
    h.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  final hashes = [
    for (final n in [40, 41, 42]) blake3Of(shared(n)),
  ];

  // A share of three files, all added.
  Future<void> finished(Harness x) async {
    x.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      x.bridge.declared[i] = 40 + i;
    }
    await x.engine.submit(await x.stage());
    await x.engine.whenIdle();
    expect(
      (await x.rig.queue.items('b1')).map((r) => r.state),
      everyElement('done'),
    );
    x.rig.plannerServer.lookups.clear();
  }

  Future<List<ImportItemLine>> lines(Harness x) =>
      (ImportRowSource.of(x.engine) as ImportItemSource).items('b1');

  test(
    'a_found_file_has_its_asset_recorded_and_the_others_stay_as_they_are',
    () async {
      await finished(h);
      h.rig.plannerServer.library[hashes[0]] = 'stube:photos:asset:1';

      final result = await h.engine.checkLibrary('b1');

      expect(result.outcome, LibraryCheckOutcome.checked);
      expect((result.found, result.notFound), (1, 2));
      final rows = await h.rig.queue.items('b1');
      expect(rows.map((r) => r.assetId), ['stube:photos:asset:1', null, null]);
      expect(rows.map((r) => r.state), everyElement('done'));
    },
  );

  test('a_file_not_found_is_only_shown_as_not_found', () async {
    await finished(h);
    h.rig.plannerServer.library[hashes[0]] = 'stube:photos:asset:1';
    final before = await h.rig.queue.items('b1');

    await h.engine.checkLibrary('b1');

    final after = await h.rig.queue.items('b1');
    expect(after[1].assetId, before[1].assetId);
    expect(after[1].state, before[1].state);
    final read = await lines(h);
    expect(read[0].reading.detail, isNot(contains('Not found')));
    expect(read[1].reading.detail, contains('Not found in your library'));
    expect(read[1].reading.detail, contains('processing'));
    expect(read[1].reading.detail, contains('trash'));
  });

  test('only_hashes_are_sent_each_once', () async {
    await finished(h);

    await h.engine.checkLibrary('b1');

    expect(h.rig.plannerServer.lookups, hasLength(1));
    expect(h.rig.plannerServer.lookups.single, unorderedEquals(hashes));
  });

  test('a_file_with_a_recorded_asset_is_looked_up_too', () async {
    await finished(h);
    await h.rig.queue.database.customStatement(
      "UPDATE import_item SET asset_id = 'stube:photos:asset:9' WHERE id = "
      '(SELECT id FROM import_item ORDER BY rowid LIMIT 1)',
    );

    await h.engine.checkLibrary('b1');

    expect(h.rig.plannerServer.lookups.single, hasLength(3));
  });

  test('the_hashes_go_in_requests_of_at_most_the_limit', () async {
    await h.dispose();
    h = await boot(limit: 2);
    await finished(h);

    await h.engine.checkLibrary('b1');

    expect(h.rig.plannerServer.lookups.map((l) => l.length), [2, 1]);
  });

  group('a look that gave no answer', () {
    Future<void> expectUntouched(
      LibraryCheck result,
      LibraryCheckOutcome outcome,
    ) async {
      expect(result.outcome, outcome);
      expect(
        (await h.rig.queue.items('b1')).map((r) => r.assetId),
        everyElement(isNull),
      );
      for (final line in await lines(h)) {
        expect(line.reading.detail, isNot(contains('Not found')));
      }
    }

    test('a_refused_look_says_so_and_marks_nothing', () async {
      await finished(h);
      h.rig.plannerServer.lookupForbidden = true;

      await expectUntouched(
        await h.engine.checkLibrary('b1'),
        LibraryCheckOutcome.denied,
      );
    });

    test('a_rate_limit_says_so_and_marks_nothing', () async {
      await finished(h);
      h.rig.plannerServer.lookupError = const RemoteFailure(
        kind: RemoteFailureKind.rateLimited,
      );

      await expectUntouched(
        await h.engine.checkLibrary('b1'),
        LibraryCheckOutcome.rateLimited,
      );
    });

    test('a_server_that_cannot_be_reached_says_so_and_marks_nothing', () async {
      await finished(h);
      h.rig.plannerServer.lookupDown = true;

      await expectUntouched(
        await h.engine.checkLibrary('b1'),
        LibraryCheckOutcome.couldNotCheck,
      );
    });

    test('a_second_chunk_that_fails_records_nothing_of_the_first', () async {
      await h.dispose();
      h = await boot(limit: 2);
      await finished(h);
      h.rig.plannerServer.library[hashes[0]] = 'stube:photos:asset:1';
      var calls = 0;
      h.rig.plannerServer.onLookup = () {
        if (++calls == 2) throw const RemoteFailure();
      };

      await expectUntouched(
        await h.engine.checkLibrary('b1'),
        LibraryCheckOutcome.couldNotCheck,
      );
    });
  });

  test('a_share_that_is_running_is_not_looked_up', () async {
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
    final release = h.server.hold((s) => s.method == 'POST');
    addTearDown(release);
    await h.engine.submit(await h.stage());
    await h.server.held!.future;

    final result = await h.engine.checkLibrary('b1');

    expect(result.outcome, LibraryCheckOutcome.notNow);
    expect(
      h.rig.plannerServer.lookups.length,
      1,
      reason: 'only the planner looked',
    );
  });

  test('a_finished_share_of_an_earlier_process_can_be_checked', () async {
    await finished(h);
    await h.crash();
    final b = await boot(restartOf: h);
    addTearDown(b.rig.dispose);
    await b.engine.resumePending();
    await b.engine.whenIdle();
    b.rig.plannerServer.library[hashes[2]] = 'stube:photos:asset:3';

    final result = await b.engine.checkLibrary('b1');

    expect((result.outcome, result.found), (LibraryCheckOutcome.checked, 1));
    expect(
      (await b.rig.queue.items('b1')).last.assetId,
      'stube:photos:asset:3',
    );
  });

  test('a_file_the_library_already_had_is_looked_up_too', () async {
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
    h.rig.plannerServer.library[hashes[0]] = 'stube:photos:asset:1';
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
    h.rig.plannerServer.lookups.clear();
    // The one file was left out (the library had it): done with an asset and no file.
    final rows = await h.rig.queue.items('b1');
    expect(rows.single.fileId, isNull);

    final result = await h.engine.checkLibrary('b1');

    // It still has a hash and is looked up: a file the library had is a done item with a hash.
    expect(result.outcome, LibraryCheckOutcome.checked);
    expect(result.found, 1);
  });

  test('a_later_check_replaces_what_an_earlier_one_showed', () async {
    await finished(h);
    await h.engine.checkLibrary('b1');
    expect(
      (await lines(h)).map((l) => l.reading.detail),
      everyElement(contains('Not found')),
    );
    h.rig.plannerServer.library.addAll({
      for (final x in hashes) x: 'stube:photos:asset:$x',
    });

    await h.engine.checkLibrary('b1');

    for (final line in await lines(h)) {
      expect(line.reading.detail, isNot(contains('Not found')));
    }
  });
}

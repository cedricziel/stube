// The person's two actions on one file of a share (design A24): Retry goes over the existing
// `retryPart` and the share's resume, Discard drops that file's copy and nothing else. Real
// queue, engine and staging; synthetic servers.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

void main() {
  late Harness h;

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      h.bridge.declared[i] = 40 + i;
    }
  });
  tearDown(() => h.dispose());

  // The share, adopted and with the items in [held] (by position) put on hold with their reason
  // before it runs, then run until it pauses.
  Future<List<ImportItemRow>> pausedWith(Map<int, String> held) async {
    final share = await h.stage();
    await h.intake.confirm(share);
    final items = await h.rig.queue.items('b1');
    for (final e in held.entries) {
      await h.rig.queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = '${e.value}' "
        "WHERE id = '${items[e.key].id}'",
      );
    }
    await h.engine.resumePending();
    await h.engine.whenIdle();
    expect(h.engine.current('b1')!.phase, ImportPhase.paused);
    return h.rig.queue.items('b1');
  }

  // The share, adopted, with its first file on its way as the upload step leaves it when the
  // server has no room (or the account has to sign in): still `uploading`, with its hash and the
  // reason, and a wait far ahead when the reason has one. The other files are held for the
  // person. The file is parked once the share has paused, or, with [beforeRun], before the share
  // runs for the first time, as a session that opens after a restart finds it.
  Future<List<ImportItemRow>> parkedWith(
    String reason, {
    required bool timed,
    bool beforeRun = false,
  }) async {
    final share = await h.stage();
    await h.intake.confirm(share);
    final items = await h.rig.queue.items('b1');
    final db = h.rig.queue.database;
    Future<void> park() => db.customStatement(
      "UPDATE import_item SET state = 'uploading', blake3 = '${blake3Of(shared(40))}', "
      "reason = '$reason', next_attempt_at = "
      "${timed ? DateTime.now().add(const Duration(hours: 6)).millisecondsSinceEpoch : 'NULL'} "
      "WHERE id = '${items[0].id}'",
    );
    // The share needs a file to run, or it is not run at all: the last one goes through.
    for (final i in beforeRun ? [1, 2] : [0, 1]) {
      await db.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = '${items[i].id}'",
      );
    }
    if (beforeRun) await park();
    await h.engine.resumePending();
    await h.engine.whenIdle();
    expect(h.engine.current('b1')!.phase, ImportPhase.paused);
    if (!beforeRun) await park();
    return h.rig.queue.items('b1');
  }

  File stagedFile(ImportItemRow item) =>
      File('${h.rig.area.accountDirectory.path}/b1/${item.stagedName}');

  test('the_lines_offer_what_works_for_each_file_of_a_paused_share', () async {
    final items = await pausedWith({0: 'unreadable', 1: 'blob_missing'});
    final source = ImportRowSource.of(h.engine) as ImportItemSource;
    // A file that was on its way when the share stopped for the person.
    await h.rig.queue.database.customStatement(
      "UPDATE import_item SET state = 'uploading', file_id = NULL, asset_id = NULL "
      "WHERE id = '${items[2].id}'",
    );

    final lines = {for (final l in await source.items('b1')) l.id: l};

    final unreadable = lines[items[0].id]!;
    expect([unreadable.canRetry, unreadable.canDiscard], [false, true]);
    final lost = lines[items[1].id]!;
    expect([lost.canRetry, lost.canDiscard], [true, true]);
    final waiting = lines[items[2].id]!;
    expect([waiting.canRetry, waiting.canDiscard], [false, false]);
    expect(waiting.reading.status, 'Waiting');
    expect(
      waiting.reading.waits,
      isFalse,
      reason: 'the share does not go on by itself',
    );
  });

  test('done_is_shown_only_for_confirmed_files', () async {
    final items = await pausedWith({0: 'unreadable'});
    final source = ImportRowSource.of(h.engine) as ImportItemSource;

    final share = h.engine.current('b1')!;
    expect(share.phase, ImportPhase.paused, reason: 'one file is not in');
    expect([share.settled, share.total], [2, 3]);
    final lines = {for (final l in await source.items('b1')) l.id: l};
    expect(lines[items[0].id]!.reading.status, 'Needs you');
    for (final item in items.skip(1)) {
      expect(item.fileId ?? item.assetId, isNotNull);
      expect(lines[item.id]!.reading.status, 'Added');
    }
  });

  test('a_share_that_is_not_paused_offers_no_action', () async {
    final items = await pausedWith({0: 'unreadable'});
    await h.rig.queue.database.customStatement(
      "UPDATE import_item SET state = 'cancelled' WHERE id = '${items[0].id}'",
    );
    final source = ImportRowSource.of(h.engine) as ImportItemSource;
    await h.engine.cancel('b1');

    final lines = await source.items('b1');

    expect(lines.where((l) => l.canRetry || l.canDiscard), isEmpty);
  });

  test('retry_moves_that_file_and_the_share_goes_on', () async {
    final items = await pausedWith({1: 'blob_missing'});

    expect(await h.engine.retryItem('b1', items[1].id), isTrue);
    await h.engine.whenIdle();

    final after = await h.rig.queue.items('b1');
    expect(after.map((i) => i.state), everyElement('done'));
    expect(h.engine.current('b1')!.phase, ImportPhase.done);
  });

  test(
    'retry_all_moves_every_file_that_can_be_retried_and_resumes_once',
    () async {
      final items = await pausedWith({0: 'blob_missing', 2: 'blob_missing'});
      final phases = <ImportPhase>[];
      final sub = h.engine.progress.listen((p) => phases.add(p.phase));
      addTearDown(sub.cancel);

      expect(await h.engine.retryAll('b1'), 2);
      await h.engine.whenIdle();

      expect(
        (await h.rig.queue.items('b1')).map((i) => i.state),
        everyElement('done'),
      );
      expect(phases.where((p) => p == ImportPhase.queued), hasLength(1));
      expect(items, hasLength(3));
    },
  );

  test('a_file_that_cannot_be_read_again_is_discarded_not_retried', () async {
    final items = await pausedWith({0: 'unreadable', 1: 'blob_missing'});

    expect(await h.engine.retryItem('b1', items[0].id), isFalse);
    expect(
      await h.engine.retryAll('b1'),
      1,
      reason: 'only the one a retry can mend',
    );
    await h.engine.whenIdle();

    final after = {for (final i in await h.rig.queue.items('b1')) i.id: i};
    expect(after[items[0].id]!.state, 'held');
    expect(after[items[1].id]!.state, 'done');
  });

  test('discard_deletes_only_that_files_copy_and_counts_it_left_out', () async {
    final items = await pausedWith({0: 'unreadable', 1: 'unreadable'});
    expect(stagedFile(items[0]).existsSync(), isTrue);
    expect(stagedFile(items[1]).existsSync(), isTrue);
    expect(
      stagedFile(items[2]).existsSync(),
      isTrue,
      reason: 'still going or done',
    );

    expect(await h.engine.discardItem('b1', items[0].id), isTrue);
    await h.engine.whenIdle();

    expect(stagedFile(items[0]).existsSync(), isFalse);
    expect(
      stagedFile(items[1]).existsSync(),
      isTrue,
      reason: 'another file is not touched',
    );
    final after = {for (final i in await h.rig.queue.items('b1')) i.id: i};
    expect(after[items[0].id]!.state, 'skipped');
    expect(after[items[0].id]!.reason, 'discarded');
    expect(after[items[1].id]!.state, 'held');
    final reading = h.engine.current('b1')!;
    expect(
      reading.phase,
      ImportPhase.paused,
      reason: 'the other held file still waits',
    );
    expect(reading.leftOut, 1);
  });

  test('discarding_the_last_open_file_ends_the_share', () async {
    final items = await pausedWith({0: 'unreadable'});

    expect(await h.engine.discardItem('b1', items[0].id), isTrue);
    await h.engine.whenIdle();

    final reading = h.engine.current('b1')!;
    expect(reading.phase, ImportPhase.done);
    expect([reading.total, reading.settled, reading.leftOut], [3, 3, 1]);
  });

  test(
    'only_a_file_that_waits_for_the_person_can_be_discarded_or_retried',
    () async {
      final items = await pausedWith({0: 'unreadable'});
      // A file that is done, a share the engine does not run, and an id nobody knows.
      expect(await h.engine.discardItem('b1', items[1].id), isFalse);
      expect(await h.engine.retryItem('b1', items[1].id), isFalse);
      expect(await h.engine.discardItem('b9', items[0].id), isFalse);
      expect(await h.engine.discardItem('b1', 'nobody'), isFalse);
      expect(await h.engine.retryItem('b1', 'nobody'), isFalse);
      expect(stagedFile(items[0]).existsSync(), isTrue);
      expect((await h.rig.queue.item(items[0].id))!.state, 'held');
    },
  );

  test('a_file_that_is_already_linked_is_not_discarded', () async {
    final items = await pausedWith({0: 'unconfirmed'});
    await h.rig.queue.database.customStatement(
      "UPDATE import_item SET file_id = 'stube:files:file:x' WHERE id = '${items[0].id}'",
    );

    expect(await h.engine.discardItem('b1', items[0].id), isFalse);
    expect(await h.engine.retryItem('b1', items[0].id), isFalse);
    expect(stagedFile(items[0]).existsSync(), isTrue);
  });

  test('a_file_that_waits_for_storage_is_retried_now_or_discarded', () async {
    final items = await parkedWith('insufficient_storage:account', timed: true);
    final source = ImportRowSource.of(h.engine) as ImportItemSource;
    final line = (await source.items('b1'))
        .firstWhere((l) => l.id == items[0].id);
    expect(line.reading.status, 'Needs you');
    expect([line.canRetry, line.canDiscard], [true, true]);

    expect(await h.engine.retryItem('b1', items[0].id), isTrue);
    final moved = await h.rig.queue.item(items[0].id);
    expect(moved!.reason, isNull, reason: 'the wait is over at once');
    expect(moved.nextAttemptAt, isNull);
    await h.engine.whenIdle();
    expect((await h.rig.queue.item(items[0].id))!.state, 'done');
  });

  test('a_file_that_waits_for_storage_can_be_discarded', () async {
    final items = await parkedWith('insufficient_storage', timed: true);

    expect(await h.engine.discardItem('b1', items[0].id), isTrue);
    final row = await h.rig.queue.item(items[0].id);
    expect([row!.state, row.reason], ['skipped', 'discarded']);
    expect(stagedFile(items[0]).existsSync(), isFalse);
  });

  test(
    'a_file_that_waits_for_a_sign_in_has_no_button_that_could_help',
    () async {
      final items = await parkedWith(ImportQueue.signInWait, timed: false);
      final source = ImportRowSource.of(h.engine) as ImportItemSource;
      final line = (await source.items('b1'))
          .firstWhere((l) => l.id == items[0].id);

      expect(line.reading.status, 'Needs you');
      expect([line.canRetry, line.canDiscard], [false, false]);
      expect(await h.engine.retryItem('b1', items[0].id), isFalse);
      expect(await h.engine.discardItem('b1', items[0].id), isFalse);
    },
  );

  test('a_sign_in_wait_ends_when_a_session_opens_on_the_account', () async {
    final items = await parkedWith(
      ImportQueue.signInWait,
      timed: false,
      beforeRun: true,
    );

    expect((await h.rig.queue.item(items[0].id))!.state, 'done');
  });

  test('a_sign_in_wait_ends_when_the_person_resumes_the_share', () async {
    final items = await parkedWith(ImportQueue.signInWait, timed: false);

    await h.engine.resume('b1');
    await h.engine.whenIdle();

    expect((await h.rig.queue.item(items[0].id))!.state, 'done');
  });

  test('a_share_that_the_watch_runs_again_is_left_alone', () async {
    final items = await pausedWith({0: 'blob_missing', 1: 'unreadable'});
    final release = h.server.holdForTheTest(
      (r) => r.method == 'POST' && r.path == '/api/v1/uploads',
    );
    // The retry resumes the share, and the upload of the one that goes on is held.
    expect(await h.engine.retryItem('b1', items[0].id), isTrue);
    await until(() => h.server.held?.isCompleted ?? false);
    expect(h.engine.current('b1')!.phase, ImportPhase.sending);

    final source = ImportRowSource.of(h.engine) as ImportItemSource;
    final lines = {for (final l in await source.items('b1')) l.id: l};
    expect(
      [lines[items[1].id]!.canRetry, lines[items[1].id]!.canDiscard],
      [false, false],
    );
    expect(await h.engine.discardItem('b1', items[1].id), isFalse);
    expect(await h.engine.retryAll('b1'), 0);
    expect((await h.rig.queue.item(items[1].id))!.state, 'held');
    expect(stagedFile(items[1]).existsSync(), isTrue);
    release();
    await h.engine.whenIdle();
  });

  test('a_file_of_another_share_is_not_touched', () async {
    final items = await pausedWith({0: 'unreadable', 1: 'unreadable'});
    h.bridge.items = 2;
    h.bridge.active = NativeShare(shareId: 2, itemCount: 2);
    final other = await h.stage();
    await h.intake.confirm(other);
    final theirs = await h.rig.queue.items('b2');
    await h.rig.queue.database.customStatement(
      "UPDATE import_item SET state = 'held', reason = 'unreadable' WHERE id = '${theirs[0].id}'",
    );

    expect(await h.engine.discardItem('b1', theirs[0].id), isFalse);
    expect(await h.engine.retryItem('b1', theirs[0].id), isFalse);
    expect((await h.rig.queue.item(theirs[0].id))!.state, 'held');
    expect(
      File('${h.rig.area.accountDirectory.path}/b2/${theirs[0].stagedName}')
          .existsSync(),
      isTrue,
    );
    expect(await h.engine.discardItem('b1', items[0].id), isTrue);
    expect(
      (await h.rig.queue.items('b2')).map((i) => i.state),
      isNot(contains('skipped')),
      reason: 'the other share has nothing left out',
    );
  });

  test('a_copy_that_cannot_be_deleted_does_not_undo_the_discard', () async {
    final items = await pausedWith({0: 'unreadable', 1: 'unreadable'});
    final folder = stagedFile(items[0]).parent;
    await Process.run('chmod', ['555', folder.path]);
    addTearDown(() => Process.run('chmod', ['755', folder.path]));

    expect(await h.engine.discardItem('b1', items[0].id), isTrue);

    final row = await h.rig.queue.item(items[0].id);
    expect([row!.state, row.reason], ['skipped', 'discarded']);
    expect(
      stagedFile(items[0]).existsSync(),
      isTrue,
      reason: 'it goes with the share, which cleans its staging when it ends',
    );
  });

  test('a_share_that_runs_is_left_alone', () async {
    final items = await pausedWith({0: 'unreadable'});
    // After the share ended (cancelled) nothing is retried or discarded.
    await h.engine.cancel('b1');
    expect(await h.engine.discardItem('b1', items[0].id), isFalse);
    expect(await h.engine.retryItem('b1', items[0].id), isFalse);
  });
}

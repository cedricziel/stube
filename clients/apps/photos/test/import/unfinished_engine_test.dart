// The 7-day prompt in the engine (design A27): a share a restart finds a week after its
// confirmation, or a paused one the hourly look finds so, has its unfinished files held for the
// person before anything is sent; a share that is running or that waits for its landing folder is
// left alone; and Retry starts the week afresh.

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_folder_decision.dart';
import 'package:photos/import/import_progress_row.dart';

import 'foreground_support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  Future<Harness> boot({
    Harness? restartOf,
    Duration staleEvery = const Duration(hours: 1),
  }) => Harness.open(
    executor: NativeDatabase(file),
    restartOf: restartOf,
    watchEvery: const Duration(hours: 1),
    staleEvery: staleEvery,
  );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-unfinished-');
    file = File('${dir.path}/queue.db');
    a = await boot();
  });
  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  const week = Duration(days: 7);

  // The time the share was confirmed, as the queue has it.
  Future<DateTime> confirmedTime(Harness h) async =>
      DateTime.fromMillisecondsSinceEpoch(
        (await h.rig.queue.batch('b1'))!.confirmedAt!,
        isUtc: true,
      );

  // A share of [sizes.length] files, confirmed and adopted, never started.
  Future<DateTime> adopt(Harness h, List<int> sizes) async {
    h.bridge.items = sizes.length;
    for (var i = 0; i < sizes.length; i++) {
      h.bridge.declared[i] = sizes[i];
    }
    await h.intake.confirm(await h.stage());
    return confirmedTime(h);
  }

  Future<List<(String, String?)>> states(Harness h) async => [
    for (final r in await h.rig.queue.items('b1')) (r.state, r.reason),
  ];

  test('a_restart_a_week_later_holds_the_files_before_it_sends_any', () async {
    final confirmed = await adopt(a, [40, 41]);
    await a.crash();

    final b = await boot(restartOf: a);
    addTearDown(b.rig.dispose);
    b.rig.clock = confirmed.add(week);
    await b.engine.resumePending();
    await b.engine.whenIdle();

    expect(b.server.uploadCount, 0, reason: 'nothing is sent');
    expect(await states(b), everyElement(('held', 'unfinished')));
    expect(b.engine.current('b1')?.phase, ImportPhase.paused);
    expect(b.engine.current('b1')?.pausedFor, 'unfinished');
  });

  test('a_restart_before_the_week_is_over_goes_on_as_before', () async {
    final confirmed = await adopt(a, [40]);
    await a.crash();

    final b = await boot(restartOf: a);
    addTearDown(b.rig.dispose);
    b.rig.clock = confirmed.add(week - const Duration(minutes: 1));
    await b.engine.resumePending();
    await b.engine.whenIdle();

    expect(await states(b), [('done', null)]);
  });

  test('retry_after_the_hold_sends_the_file_and_finishes_the_share', () async {
    final confirmed = await adopt(a, [40, 41]);
    await a.crash();
    final b = await boot(restartOf: a);
    addTearDown(b.rig.dispose);
    b.rig.clock = confirmed.add(week);
    await b.engine.resumePending();
    await b.engine.whenIdle();

    expect(await b.engine.retryAll('b1'), 2);
    await b.engine.whenIdle();

    expect(await states(b), everyElement(('done', null)));
    expect(b.server.uploadCount, 2);
  });

  test(
    'a_retry_on_day_eight_is_not_held_an_hour_later_or_after_a_restart',
    () async {
      final confirmed = await adopt(a, [40]);
      await a.crash();
      final b = await boot(restartOf: a);
      b.rig.clock = confirmed.add(week);
      await b.engine.resumePending();
      await b.engine.whenIdle();
      final retried = confirmed.add(const Duration(days: 8));
      b.rig.clock = retried;
      b.server.hold((s) => s.method == 'POST');
      expect(
        await b.engine.retryItem(
          'b1',
          (await b.rig.queue.items('b1')).single.id,
        ),
        isTrue,
      );
      await b.server.held!.future;

      b.rig.clock = retried.add(const Duration(hours: 1));
      expect(await b.engine.holdStale(), 0);
      await b.crash();

      final c = await boot(restartOf: b);
      addTearDown(c.rig.dispose);
      await c.engine.resumePending();
      await c.engine.whenIdle();

      expect(await states(c), [('done', null)]);
    },
  );

  test('a_share_with_a_request_in_flight_is_not_held_under_it', () async {
    a.bridge.items = 1;
    a.bridge.declared[0] = 40;
    final release = a.server.hold((s) => s.method == 'POST');
    addTearDown(release);
    await a.engine.submit(await a.stage());
    await a.server.held!.future;
    a.rig.clock = (await confirmedTime(a)).add(week + const Duration(days: 1));

    expect(await a.engine.holdStale(), 0);
    release();
    await a.engine.whenIdle();

    expect(await states(a), [
      ('done', null),
    ], reason: 'the answer was not lost');
  });

  test('a_paused_share_is_held_by_the_hourly_look', () async {
    await a.dispose();
    a = await boot(staleEvery: const Duration(milliseconds: 20));
    a.bridge.items = 1;
    a.bridge.declared[0] = 40;
    a.server.failWith = (r) => r.method == 'POST' ? 503 : null;
    await a.engine.submit(await a.stage());
    await a.engine.whenIdle();
    expect(a.engine.current('b1')?.phase, ImportPhase.paused);
    a.rig.clock = (await confirmedTime(a)).add(week + const Duration(days: 1));

    for (var i = 0; i < 100; i++) {
      if ((await states(a)).every((s) => s.$1 == 'held')) break;
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }

    expect(await states(a), everyElement(('held', 'unfinished')));
    expect(a.engine.current('b1')?.pausedFor, 'unfinished');
    expect(a.engine.current('b1')?.goesOnByItself, isFalse);
  });

  test(
    'a_create_that_may_have_been_sent_is_not_sent_again_by_itself',
    () async {
      final confirmed = await adopt(a, [40]);
      await a.rig.queue.database.customStatement(
        "UPDATE import_item SET state = 'linking', "
        "create_parent = 'stube:files:folder:0'",
      );
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      b.rig.clock = confirmed.add(week);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(await states(b), [('held', 'unconfirmed')]);
      expect(b.rig.files.sent, isEmpty);
    },
  );

  group('a share held for its landing folder', () {
    ImportFolderSource source(Harness x) =>
        ImportRowSource.of(x.engine) as ImportFolderSource;

    test('has_both_folder_buttons_after_a_week_and_a_restart', () async {
      a.bridge.items = 1;
      a.bridge.declared[0] = 40;
      a.rig.landingFiles.shares['stube:files:folder:0'] = 1;
      await a.engine.submit(await a.stage());
      await a.engine.whenIdle();
      final confirmed = await confirmedTime(a);
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      b.rig.clock = confirmed.add(week + const Duration(days: 1));
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(b.engine.current('b1')?.pausedFor, 'folder_shared');
      final hold = (await source(b).folderHold('b1'))!;
      expect(hold.importAnyway, isTrue);
      expect(await states(b), [('staged', null)]);
      expect(await source(b).importAnyway('b1', hold.seen!), FolderAnswer.done);
      await b.engine.whenIdle();
      expect(await states(b), [('done', null)]);
    });
  });
}

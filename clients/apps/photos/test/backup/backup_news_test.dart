import 'dart:isolate';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_news.dart';
import 'package:photos/backup/run_progress.dart';

RunProgress _progress(int done, {RunPhase phase = RunPhase.transferring}) =>
    RunProgress(
      runId: 1,
      phase: phase,
      itemsFound: done,
      itemsTotal: null,
      itemsDone: done,
      itemsSkipped: 0,
      itemsFailed: 0,
      itemsWaiting: 0,
      itemsActive: 0,
      alreadyBackedUp: 0,
      bytesDone: 0,
      bytesTotal: null,
      stopReason: null,
    );

void main() {
  testWidgets('a_run_tells_the_app_each_time_more_is_done_and_at_its_end', (
    tester,
  ) async {
    final heard = <String>[];
    await tester.runAsync(() async {
      final news = BackupNews(heard.add);
      final seen = <RunProgress>[];
      final observer = tellingBackupNews(seen.add, 'account-a');
      observer(_progress(0));
      observer(_progress(1));
      observer(_progress(1));
      observer(_progress(2));
      observer(_progress(2, phase: RunPhase.ended));
      await Future<void>.delayed(const Duration(milliseconds: 50));
      news.dispose();
      expect(seen, hasLength(5));
    });
    expect(heard, ['account-a', 'account-a', 'account-a']);
  });

  testWidgets('a_run_in_another_isolate_is_heard', (tester) async {
    final heard = <String>[];
    await tester.runAsync(() async {
      final news = BackupNews(heard.add);
      await Isolate.run(() {
        tellingBackupNews(null, 'account-b')(_progress(1));
      });
      await Future<void>.delayed(const Duration(milliseconds: 50));
      news.dispose();
    });
    expect(heard, ['account-b']);
  });

  testWidgets('a_run_that_adds_nothing_tells_nothing', (tester) async {
    final heard = <String>[];
    await tester.runAsync(() async {
      final news = BackupNews(heard.add);
      tellingBackupNews(null, 'account-a')(_progress(0, phase: RunPhase.ended));
      await Future<void>.delayed(const Duration(milliseconds: 50));
      news.dispose();
    });
    expect(heard, isEmpty);
  });

  testWidgets('a_long_run_looks_every_fifteen_seconds_and_twice_after', (
    tester,
  ) async {
    var looks = 0;
    final pacer = NewPhotosPacer(() => looks++);
    for (var second = 0; second < 40; second++) {
      pacer.added();
      await tester.pump(const Duration(seconds: 1));
    }
    expect(looks, 2, reason: 'at 15 and 30 seconds, not once per photo');

    await tester.pump(NewPhotosPacer.settle);
    expect(looks, 3);
    await tester.pump(NewPhotosPacer.late);
    expect(looks, 4);
    await tester.pump(const Duration(minutes: 5));
    expect(looks, 4);
  });
}

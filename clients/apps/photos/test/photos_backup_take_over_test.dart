// "Back up now" while an automatic run holds the account's backup lock: the press asks that run to
// stop, waits until it has let the lock go and then runs.

import 'dart:async';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/foreground_backup.dart' show backupLockFile;
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/photos_backup_composition.dart';

import 'support/backup_world.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  const channel = MethodChannel(BackgroundTasks.channelName);
  late BackupWorld w;
  late List<String> asked;

  void answer(Future<Object?> Function() yielding) {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          asked.add(call.method);
          return call.method == 'yield' ? yielding() : null;
        });
  }

  setUp(() async {
    w = await BackupWorld.create();
    asked = [];
  });
  tearDown(() async {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
    await w.close();
  });

  Future<BackupRun> automaticRun(PhotosBackup backup) async {
    final session = backup.session;
    final durable = backup.directories.durableFor(
      session.record.server,
      session.record.accountId,
    );
    return (await BackupRun.tryStart(backupLockFile(durable)))!;
  }

  test('a_press_stops_the_automatic_run_and_then_backs_up', () async {
    final backup = w.makeBackup(tasks: BackgroundTasks());
    await w.register(backup);
    final automatic = await automaticRun(backup);
    answer(() async {
      // The run lets go a little after it was asked, at its next file.
      unawaited(
        Future<void>.delayed(
          const Duration(milliseconds: 300),
          automatic.finish,
        ),
      );
      return true;
    });

    expect(await backup.backUpNow(), PhotosBackUpNow.started);
    await backup.launcher.settled;

    expect(asked, contains('yield'));
    final ended = backup.launcher.state.result! as RunEnded;
    expect((ended.uploaded, ended.stopReason), (2, null));
  });

  test('a_platform_that_cannot_answer_does_not_stop_the_press', () async {
    final backup = w.makeBackup(tasks: BackgroundTasks());
    await w.register(backup);
    answer(() async => throw PlatformException(code: 'gone'));

    expect(await backup.backUpNow(), PhotosBackUpNow.started);
    await backup.launcher.settled;

    expect((backup.launcher.state.result! as RunEnded).uploaded, 2);
  });
}

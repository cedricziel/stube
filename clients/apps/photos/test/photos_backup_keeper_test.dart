// A run on Android is held by the phone, so that leaving the app need not end it.

import 'dart:async';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/photos_backup_composition.dart';

import 'support/app_fixture.dart' show platform, settleOrFail;
import 'support/backup_world.dart';

final class _Keeper implements RunKeeper {
  var answer = true;
  Completer<bool>? later;
  var holds = 0;
  var releases = 0;
  final shown = <(int, int?)>[];
  final said = <String?>[];
  final bars = <int?>[];
  VoidCallback? lost;

  @override
  Future<bool> hold() async {
    holds++;
    return later?.future ?? answer;
  }

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) async {
    shown.add((done, total));
    said.add(words);
    bars.add(bar);
  }

  @override
  Future<void> release() async => releases++;

  @override
  set onLost(VoidCallback? callback) => lost = callback;
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupWorld w;
  late _Keeper keeper;
  setUp(() async {
    w = await BackupWorld.create();
    keeper = _Keeper();
  });

  /// A run that is under way, held at the read of its first item.
  Future<(PhotosBackup, Completer<void>)> running(WidgetTester tester) async {
    final backup = w.makeBackup(keeper: keeper);
    await tester.runAsync(() => w.register(backup));
    final read = w.source.hold = Completer<void>();
    unawaited(backup.backUpNow());
    await settleOrFail(
      tester,
      done: () => w.source.opened.isNotEmpty,
      what: 'the run to read',
    );
    return (backup, read);
  }

  Future<void> finish(WidgetTester tester, Completer<void> read) async {
    if (!read.isCompleted) read.complete();
    var closed = false;
    final closing = w.closeBackups().whenComplete(() => closed = true);
    await settleOrFail(tester, done: () => closed, what: 'the backup to close');
    await closing;
    await tester.runAsync(w.deleteFolder);
  }

  testWidgets('a run is held while it goes, and let go when it ends', (
    tester,
  ) async {
    final (backup, read) = await running(tester);

    expect((keeper.holds, keeper.releases, backup.keptAlive), (1, 0, true));
    // Nothing is sent yet and the first item is still being read.
    await tester.pump(const Duration(seconds: 1));
    expect(keeper.said.last, '2 left');
    expect((keeper.shown.last, keeper.bars.last), ((0, 2), 0));
    read.complete();
    await settleOrFail(
      tester,
      done: () => !backup.busy,
      what: 'the run to end',
    );
    await tester.pump();

    expect((keeper.releases, backup.keptAlive), (1, false));
    await finish(tester, read);
  });

  /// A press while the home server is away, waiting for it.
  Future<PhotosBackup> waiting(WidgetTester tester) async {
    final backup = w.makeBackup(keeper: keeper);
    await tester.runAsync(() => w.register(backup));
    w
      ..askHousehold = (() => Future.error(http.ClientException('away')))
      ..pace = 50
      ..sleepGate = Completer<void>();
    unawaited(backup.backUpNow().then<void>((_) {}, onError: (Object _) {}));
    await settleOrFail(
      tester,
      done: () => backup.startWait.value != null,
      what: 'the wait',
    );
    return backup;
  }

  testWidgets('a start that waits for the server is held up to and '
      'through its run', (tester) async {
    final backup = await waiting(tester);
    expect((keeper.holds, keeper.releases, backup.keptAlive), (1, 0, true));
    expect(keeper.said, ['Waiting for your home server']);
    final read = w.source.hold = Completer<void>();

    w.askHousehold = null;
    w.sleepGate!.complete();
    await settleOrFail(
      tester,
      done: () => w.source.opened.isNotEmpty,
      what: 'the run to read',
    );

    // Android lets an app that was left start no new hold, so there must be no gap.
    expect((keeper.holds, keeper.releases, backup.keptAlive), (1, 0, true));
    read.complete();
    await settleOrFail(
      tester,
      done: () => !backup.busy,
      what: 'the run to end',
    );
    expect((keeper.holds, keeper.releases), (1, 1));
    await finish(tester, read);
  });

  testWidgets('a start that waited in vain is let go', (tester) async {
    final backup = await waiting(tester);

    w.sleepGate!.complete();
    await settleOrFail(
      tester,
      done: () => !backup.busy,
      what: 'the wait to end',
    );

    expect(backup.startWait.value!.ended, isTrue);
    expect((keeper.holds, keeper.releases, backup.keptAlive), (1, 1, false));
    await finish(tester, Completer<void>());
  });

  testWidgets('a phone that will not hold it keeps nothing alive', (
    tester,
  ) async {
    keeper.answer = false;
    final (backup, read) = await running(tester);

    expect(backup.keptAlive, isFalse);
    expect(backup.endsWhenLeft.value, isTrue);
    await finish(tester, read);
  });

  testWidgets('an iPhone says a backup ends when it is left until the system '
      'has agreed to hold it', (tester) async {
    platform(TargetPlatform.iOS);
    final idle = w.makeBackup(keeper: keeper);
    expect(idle.endsWhenLeft.value, isTrue);

    final (backup, read) = await running(tester);

    expect(backup.keptAlive, isTrue);
    expect(backup.endsWhenLeft.value, isFalse);
    await finish(tester, read);
  });

  testWidgets('an iPhone promises a run goes on only once the system has '
      'started the task, not when it accepted the request', (tester) async {
    platform(TargetPlatform.iOS);
    keeper.later = Completer<bool>();
    final (backup, read) = await running(tester);

    expect(backup.keptAlive, isTrue);
    expect(backup.endsWhenLeft.value, isTrue, reason: 'asked, not started');

    keeper.later!.complete(true);
    await tester.pump();
    expect(backup.endsWhenLeft.value, isFalse);
    await finish(tester, read);
  });

  testWidgets('a hold taken back in front of the person goes on and stops '
      'promising', (tester) async {
    platform(TargetPlatform.iOS);
    final (backup, read) = await running(tester);
    await tester.pump();
    expect(backup.endsWhenLeft.value, isFalse);

    keeper.lost!();
    await tester.pump();

    expect(backup.stopCount, 0, reason: 'the run is in front of the person');
    expect(backup.endsWhenLeft.value, isTrue);
    expect(backup.busy, isTrue);
    expect(backup.keptAlive, isFalse);
    await finish(tester, read);
  });

  testWidgets('an iPhone whose system will not hold it keeps saying so', (
    tester,
  ) async {
    platform(TargetPlatform.iOS);
    keeper.answer = false;
    final (backup, read) = await running(tester);

    expect(backup.keptAlive, isFalse);
    expect(backup.endsWhenLeft.value, isTrue);
    await finish(tester, read);
  });

  testWidgets('a hold refused only after the app was left ends the run', (
    tester,
  ) async {
    keeper.later = Completer<bool>();
    final (backup, read) = await running(tester);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    keeper.later!.complete(false);
    await tester.pump();
    read.complete();
    await settleOrFail(
      tester,
      done: () => !backup.busy,
      what: 'the run to end',
    );

    expect(backup.stopCount, 1);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await finish(tester, read);
  });

  testWidgets('a hold taken back out of sight ends the run', (tester) async {
    final (backup, read) = await running(tester);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    keeper.lost!();
    read.complete();
    await settleOrFail(
      tester,
      done: () => !backup.busy,
      what: 'the run to end',
    );

    expect(backup.stopCount, 1);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await finish(tester, read);
  });

  testWidgets('the app\'s channel is asked on Android and on an iPhone only', (
    tester,
  ) async {
    final calls = <String>[];
    final shown = <Object?>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.stube.photos/run'),
      (call) async {
        calls.add(call.method);
        if (call.method == 'show') shown.add(call.arguments);
        return true;
      },
    );

    platform(TargetPlatform.macOS);
    expect(await MethodChannelRunKeeper().hold(), isFalse);
    expect(calls, isEmpty);

    platform(TargetPlatform.android);
    final android = MethodChannelRunKeeper();
    expect(await android.hold(), isTrue);
    await android.show(done: 1, total: 2);
    await android.release();
    expect(calls, ['hold', 'show', 'release']);

    calls.clear();
    platform(TargetPlatform.iOS);
    final iPhone = MethodChannelRunKeeper();
    expect(await iPhone.hold(), isTrue);
    await iPhone.show(done: 1, total: 4, words: '3 left', bar: 250000);
    await iPhone.release();
    expect(calls, ['hold', 'show', 'release']);
    expect(shown.last, {
      'owner': 'backup',
      'done': 1,
      'total': 4,
      'bytes': 0,
      'bytesTotal': null,
      'words': '3 left',
      'bar': 250000,
    });
  });
}

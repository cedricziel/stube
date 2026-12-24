import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/main.dart' show backgroundBackupMain;
import 'package:stube_core/stube_core.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel(BackgroundTasks.channelName);
  final calls = <MethodCall>[];

  setUp(() {
    calls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          calls.add(call);
          return null;
        });
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  /// What the platform does: a call from Swift into Dart.
  Future<void> fromPlatform(
    String method,
    String identifier, [
    int launch = 1,
    Map<String, Object?> more = const {},
  ]) async {
    final message = const StandardMethodCodec().encodeMethodCall(
      MethodCall(method, {'identifier': identifier, 'launch': launch, ...more}),
    );
    await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(channel.name, message, (_) {});
  }

  test('the_phones_that_have_a_schedule', () {
    bool has(TargetPlatform platform, {required bool androidOffered}) {
      debugDefaultTargetPlatformOverride = platform;
      return platformBackgroundTasks(androidOffered: androidOffered) != null;
    }

    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    expect(has(TargetPlatform.iOS, androidOffered: false), isTrue);
    expect(has(TargetPlatform.android, androidOffered: false), isFalse);
    expect(has(TargetPlatform.android, androidOffered: true), isTrue);
    expect(has(TargetPlatform.linux, androidOffered: true), isFalse);
  });

  test('schedule_sends_the_policys_choices_and_cancel_takes_it_back', () async {
    final tasks = BackgroundTasks();
    await tasks.schedule(requiresExternalPower: true, wifiOnly: false);
    await tasks.cancel();
    expect(calls.map((c) => c.method), ['schedule', 'cancel']);
    expect(calls.first.arguments, {
      'requiresExternalPower': true,
      'wifiOnly': false,
    });
  });

  test(
    'a_launch_reaches_the_listener_and_finish_answers_the_platform_once',
    () async {
      final tasks = BackgroundTasks();
      final seen = <BackgroundLaunch>[];
      final sub = tasks.launches.listen(seen.add);
      await fromPlatform('launch', 'dev.stube.photos.backup');
      expect(seen.single.kind, BackgroundTaskKind.backup);

      await seen.single.finish(true);
      await seen.single.finish(false);
      expect(calls.map((c) => c.method), ['finished']);
      expect(calls.single.arguments, {
        'identifier': 'dev.stube.photos.backup',
        'launch': 1,
        'success': true,
      });
      await sub.cancel();
    },
  );

  test('the_systems_expiry_completes_expired_of_that_task_only', () async {
    final tasks = BackgroundTasks();
    final seen = <BackgroundLaunch>[];
    final sub = tasks.launches.listen(seen.add);
    await fromPlatform('launch', 'dev.stube.photos.backup', 1);
    await fromPlatform('launch', 'dev.stube.photos.refresh', 2);
    var backupExpired = false;
    var refreshExpired = false;
    unawaited(seen[0].expired.then((_) => backupExpired = true));
    unawaited(seen[1].expired.then((_) => refreshExpired = true));

    await fromPlatform('expire', 'dev.stube.photos.backup', 1);
    await Future<void>.delayed(Duration.zero);
    expect(backupExpired, isTrue);
    expect(refreshExpired, isFalse);
    await sub.cancel();
  });

  test('an_identifier_the_app_does_not_know_is_ignored', () async {
    final tasks = BackgroundTasks();
    final seen = <BackgroundLaunch>[];
    final sub = tasks.launches.listen(seen.add);
    await fromPlatform('launch', 'dev.stube.photos.something-else');
    expect(seen, isEmpty);
    await sub.cancel();
  });

  group('serving_the_tasks', () {
    test(
      'a_task_is_run_and_handed_back_with_the_answer_and_ready_is_said',
      () async {
        final tasks = BackgroundTasks();
        final ran = <BackgroundTaskKind>[];
        final served = serveBackgroundTasks(
          tasks: tasks,
          run: (kind, {required cancel}) async {
            ran.add(kind);
            return true;
          },
        );
        await Future<void>.delayed(Duration.zero);
        expect(calls.map((c) => c.method), ['ready']);

        await fromPlatform('launch', 'dev.stube.photos.refresh');
        await Future<void>.delayed(Duration.zero);
        expect(ran, [BackgroundTaskKind.refresh]);
        expect(calls.last.method, 'finished');
        expect(calls.last.arguments, {
          'identifier': 'dev.stube.photos.refresh',
          'launch': 1,
          'success': true,
        });
        unawaited(served);
      },
    );

    test('a_run_that_throws_is_a_failed_task_and_not_a_crash', () async {
      final tasks = BackgroundTasks();
      unawaited(
        serveBackgroundTasks(
          tasks: tasks,
          run: (kind, {required cancel}) async => throw StateError('boom'),
        ),
      );
      await Future<void>.delayed(Duration.zero);
      await fromPlatform('launch', 'dev.stube.photos.backup');
      await Future<void>.delayed(Duration.zero);
      expect(calls.last.method, 'finished');
      expect((calls.last.arguments as Map)['success'], false);
    });

    test('a_run_is_told_to_stop_when_the_system_takes_the_task_back', () async {
      final tasks = BackgroundTasks();
      final stopped = Completer<void>();
      unawaited(
        serveBackgroundTasks(
          tasks: tasks,
          run: (kind, {required cancel}) async {
            await cancel;
            stopped.complete();
            return false;
          },
        ),
      );
      await Future<void>.delayed(Duration.zero);
      await fromPlatform('launch', 'dev.stube.photos.backup');
      await fromPlatform('expire', 'dev.stube.photos.backup');
      await stopped.future.timeout(const Duration(seconds: 1));
      await Future<void>.delayed(Duration.zero);
      expect((calls.last.arguments as Map)['success'], false);
    });

    test(
      'a_run_has_released_its_lock_before_the_task_is_handed_back',
      () async {
        // The host lets the headless engine go once the task is handed back: a lock still held then
        // would stay behind with this process's pid, and a run in the app would be refused for good.
        final dir = Directory.systemTemp.createTempSync('lock-order');
        addTearDown(() => dir.deleteSync(recursive: true));
        final lock = File('${dir.path}/backup.lock');
        final lockWhenHandedBack = <bool>[];
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, (call) async {
              calls.add(call);
              if (call.method == 'finished') {
                lockWhenHandedBack.add(lock.existsSync());
              }
              return null;
            });
        final tasks = BackgroundTasks();
        final held = Completer<void>();
        unawaited(
          serveBackgroundTasks(
            tasks: tasks,
            run: (kind, {required cancel}) async {
              final held0 = await LockFile.acquire(
                lock,
                timeout: Duration.zero,
              );
              held.complete();
              try {
                await cancel;
                return false;
              } finally {
                await held0.release();
              }
            },
          ),
        );
        await Future<void>.delayed(Duration.zero);
        await fromPlatform('launch', 'dev.stube.photos.backup');
        await held.future.timeout(const Duration(seconds: 1));
        expect(lock.existsSync(), isTrue);
        await fromPlatform('expire', 'dev.stube.photos.backup');
        for (var i = 0; i < 100 && lockWhenHandedBack.isEmpty; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
        }
        expect(lockWhenHandedBack, [false]);
      },
    );

    test('a_run_the_person_yielded_is_a_task_that_is_done', () async {
      final tasks = BackgroundTasks();
      final stopped = Completer<void>();
      unawaited(
        serveBackgroundTasks(
          tasks: tasks,
          run: (kind, {required cancel}) async {
            await cancel;
            stopped.complete();
            return false;
          },
        ),
      );
      await Future<void>.delayed(Duration.zero);
      await fromPlatform('launch', 'dev.stube.photos.backup');
      await fromPlatform('expire', 'dev.stube.photos.backup', 1, {
        'reason': 'yield',
      });
      await stopped.future.timeout(const Duration(seconds: 1));
      await Future<void>.delayed(Duration.zero);
      expect((calls.last.arguments as Map)['success'], true);
    });
  });

  test('a_second_start_of_the_same_task_expires_only_the_older_run_and_each_answers_with_its_number', () async {
    final tasks = BackgroundTasks();
    final seen = <BackgroundLaunch>[];
    final sub = tasks.launches.listen(seen.add);
    await fromPlatform('launch', 'dev.stube.photos.backup', 7);
    await fromPlatform('expire', 'dev.stube.photos.backup', 7);
    await fromPlatform('launch', 'dev.stube.photos.backup', 8);
    var olderExpired = false;
    var newerExpired = false;
    unawaited(seen[0].expired.then((_) => olderExpired = true));
    unawaited(seen[1].expired.then((_) => newerExpired = true));
    await Future<void>.delayed(Duration.zero);
    expect(olderExpired, isTrue);
    expect(newerExpired, isFalse);

    await seen[0].finish(true);
    expect((calls.single.arguments as Map)['launch'], 7);
    await sub.cancel();
  });

  test('a_call_without_a_launch_number_is_ignored', () async {
    final tasks = BackgroundTasks();
    final seen = <BackgroundLaunch>[];
    final sub = tasks.launches.listen(seen.add);
    final message = const StandardMethodCodec().encodeMethodCall(
      const MethodCall('launch', {'identifier': 'dev.stube.photos.backup'}),
    );
    await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(channel.name, message, (_) {});
    expect(seen, isEmpty);
    await sub.cancel();
  });

  test('the_engines_entry_says_ready_and_hands_back_a_task_whose_folder_it_cannot_open', () async {
    // No storage channel answers here: the run cannot start, and says so instead of throwing.
    unawaited(backgroundBackupMain());
    await Future<void>.delayed(Duration.zero);
    expect(calls.map((c) => c.method), ['ready']);

    await fromPlatform('launch', 'dev.stube.photos.backup', 3);
    for (var i = 0; i < 100 && calls.last.method != 'finished'; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    expect(calls.last.method, 'finished');
    expect(calls.last.arguments, {
      'identifier': 'dev.stube.photos.backup',
      'launch': 3,
      'success': false,
    });
  });

  test('an_upload_wake_carries_its_session_and_a_yield_is_told_apart_from_an_expiry', () async {
    final tasks = BackgroundTasks();
    final seen = <BackgroundLaunch>[];
    final sub = tasks.launches.listen(seen.add);
    await fromPlatform('launch', 'dev.stube.photos.upload-events', 4, {
      'session': 'dev.stube.photos.upload.wifi',
    });
    await fromPlatform('launch', 'dev.stube.photos.backup', 5);
    expect(seen[0].kind, BackgroundTaskKind.uploadEvents);
    expect(seen[0].session, 'dev.stube.photos.upload.wifi');
    expect(seen[1].session, isNull);

    await fromPlatform('expire', 'dev.stube.photos.backup', 5, {
      'reason': 'yield',
    });
    expect(seen[1].yielded, isTrue);
    await Future<void>.delayed(Duration.zero);
    await fromPlatform('expire', 'dev.stube.photos.upload-events', 4);
    expect(seen[0].yielded, isFalse, reason: 'the system took it back');
    await sub.cancel();
  });

  test(
    'asking_for_a_run_now_reports_whether_a_scheduled_run_was_stopped',
    () async {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            calls.add(call);
            return call.method == 'yield';
          });
      expect(await BackgroundTasks().yieldRuns(), isTrue);
      expect(calls.single.method, 'yield');
    },
  );
}

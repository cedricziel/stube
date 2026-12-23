import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

bool get _isRoot =>
    Platform.isLinux &&
    Process.runSync('id', ['-u']).stdout.toString().trim() == '0';

/// Starts a separate Dart process that holds the lock at [path].
Future<Process> _holdInAnotherProcess(String path) async {
  final holder = await Process.start(Platform.resolvedExecutable, [
    'test/support/lock_holder.dart',
    path,
  ]);
  await holder.stdout
      .transform(utf8.decoder)
      .firstWhere((text) => text.contains('held'));
  return holder;
}

/// Starts a separate Dart process that has created the lock at [path] but has
/// not written its owner yet.
Future<Process> _interruptInAnotherProcess(String path) async {
  final holder = await Process.start(Platform.resolvedExecutable, [
    'test/support/lock_interrupted.dart',
    path,
  ]);
  await holder.stdout
      .transform(utf8.decoder)
      .firstWhere((text) => text.contains('created'));
  return holder;
}

/// Holds the lock in another isolate of this process until told to stop.
Future<SendPort> _holdInAnotherIsolate(String path) async {
  final ready = ReceivePort();
  await Isolate.spawn((List<Object> args) async {
    final lock = await LockFile.acquire(
      File(args[0] as String),
      timeout: const Duration(seconds: 5),
    );
    final commands = ReceivePort();
    (args[1] as SendPort).send(commands.sendPort);
    await commands.first;
    await lock.release();
    (args[1] as SendPort).send('released');
  }, [path, ready.sendPort]);
  return await ready.first as SendPort;
}

void main() {
  late Directory temp;
  late File lock;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('stube-lockfile-test');
    lock = File('${temp.path}/a.lock');
  });

  tearDown(() async {
    await Process.run('chmod', ['-R', 'u+rwx', temp.path]);
    await temp.delete(recursive: true);
  });

  List<String> names() =>
      temp.listSync().map((e) => e.path.split('/').last).toList()..sort();

  test('lock_file_excludes_until_released', () async {
    final first = await LockFile.acquire(
      lock,
      timeout: const Duration(seconds: 1),
    );

    await expectLater(
      LockFile.acquire(lock, timeout: const Duration(milliseconds: 100)),
      throwsA(isA<LockFileTimeout>()),
    );

    await first.release();
    expect(names(), isEmpty, reason: 'neither the lock nor its witness stays');
    await (await LockFile.acquire(
      lock,
      timeout: const Duration(seconds: 1),
    )).release();
  });

  test('lock_contention_reports_the_age_of_the_holder', () async {
    final held = await LockFile.acquire(
      lock,
      timeout: const Duration(seconds: 1),
    );
    addTearDown(held.release);
    await Future<void>.delayed(const Duration(milliseconds: 200));

    final error = await LockFile.acquire(
      lock,
      timeout: const Duration(milliseconds: 50),
    ).then<Object?>((_) => null, onError: (Object e) => e);

    expect(error, isA<LockFileTimeout>());
    expect(
      (error! as LockFileTimeout).age,
      greaterThanOrEqualTo(const Duration(milliseconds: 150)),
    );
  });

  test('lock_write_failure_leaves_no_lock_and_is_an_io_error', () async {
    final stopwatch = Stopwatch()..start();

    await expectLater(
      LockFile.acquire(
        lock,
        timeout: const Duration(seconds: 10),
        writeContent: (file, content) =>
            throw const FileSystemException('No space left on device'),
      ),
      throwsA(isA<LockFileIOError>()),
    );

    expect(stopwatch.elapsed, lessThan(const Duration(seconds: 2)));
    expect(names(), isEmpty, reason: 'no empty lock or witness is left');
    await (await LockFile.acquire(
      lock,
      timeout: const Duration(seconds: 1),
    )).release();
  });

  test('lock_create_failure_other_than_exists_is_not_contention', () async {
    Process.runSync('chmod', ['555', temp.path]);
    final stopwatch = Stopwatch()..start();

    await expectLater(
      LockFile.acquire(lock, timeout: const Duration(seconds: 10)),
      throwsA(isA<LockFileIOError>()),
    );

    expect(stopwatch.elapsed, lessThan(const Duration(seconds: 2)));
  }, skip: _isRoot ? 'root can write to a read-only directory' : false);

  group('recovery', () {
    test('recover_never_clears_the_lock_of_a_live_other_process', () async {
      final holder = await _holdInAnotherProcess(lock.path);
      addTearDown(() => holder.kill(ProcessSignal.sigkill));
      final before = lock.readAsStringSync();

      expect(await LockFile.recover(lock), LockRecovery.ownerAlive);

      expect(lock.readAsStringSync(), before);
      await expectLater(
        LockFile.acquire(lock, timeout: const Duration(milliseconds: 100)),
        throwsA(isA<LockFileTimeout>()),
      );
    });

    test('recover_clears_the_lock_of_a_killed_process', () async {
      final holder = await _holdInAnotherProcess(lock.path);
      holder.kill(ProcessSignal.sigkill);
      await holder.exitCode;
      expect(lock.existsSync(), isTrue);

      expect(await LockFile.recover(lock), LockRecovery.recovered);

      expect(names(), isEmpty);
      await (await LockFile.acquire(
        lock,
        timeout: const Duration(seconds: 1),
      )).release();
    });

    test('recover_never_clears_the_lock_of_a_live_other_isolate', () async {
      final control = await _holdInAnotherIsolate(lock.path);
      final before = lock.readAsStringSync();

      expect(await LockFile.recover(lock), LockRecovery.unprovable);
      expect(lock.readAsStringSync(), before);

      // The isolate's lock still excludes: recovery did not touch it.
      await expectLater(
        LockFile.acquire(lock, timeout: const Duration(milliseconds: 100)),
        throwsA(isA<LockFileTimeout>()),
      );
      control.send('release');
    });

    test(
      'recover_clears_the_lock_of_an_isolate_that_died_in_this_process',
      () async {
        final held = ReceivePort();
        final exited = ReceivePort();
        final isolate = await Isolate.spawnUri(
          File('test/support/lock_isolate.dart').absolute.uri,
          [lock.path],
          held.sendPort,
          onExit: exited.sendPort,
          packageConfig: await Isolate.packageConfig,
        );
        await held.first;
        expect(await LockFile.recover(lock), LockRecovery.unprovable);

        isolate.kill(priority: Isolate.immediate);
        await exited.first;

        // The files of a dead isolate are closed as its group is torn down.
        var outcome = await LockFile.recover(lock);
        for (var i = 0; i < 200 && outcome == LockRecovery.unprovable; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 25));
          outcome = await LockFile.recover(lock);
        }
        expect(outcome, LockRecovery.recovered);
        expect(names(), isEmpty);
      },
      skip: Platform.isLinux ? false : 'needs the open files under /proc',
    );

    test(
      'recover_clears_the_lock_of_a_process_killed_before_it_wrote_its_owner',
      () async {
        final holder = await _interruptInAnotherProcess(lock.path);
        expect(lock.readAsStringSync(), isEmpty);
        expect(await LockFile.recover(lock), LockRecovery.ownerAlive);
        expect(lock.existsSync(), isTrue);

        holder.kill(ProcessSignal.sigkill);
        await holder.exitCode;

        expect(await LockFile.recover(lock), LockRecovery.recovered);
        expect(names(), isEmpty);
        await (await LockFile.acquire(
          lock,
          timeout: const Duration(seconds: 1),
        )).release();
      },
    );

    test('recover_clears_an_empty_lock_an_older_version_left', () async {
      for (final witness in ['a.lock.live-0123456789abcdef', null]) {
        lock.writeAsStringSync('');
        if (witness != null) File('${temp.path}/$witness').createSync();

        expect(
          await LockFile.recover(lock),
          LockRecovery.recovered,
          reason: '$witness',
        );
        expect(names(), isEmpty, reason: '$witness');
      }
    });

    test('recover_keeps_an_empty_lock_this_process_is_still_writing', () async {
      final write = Completer<void>();
      final created = Completer<void>();
      final acquiring = LockFile.acquire(
        lock,
        timeout: const Duration(seconds: 1),
        writeContent: (file, content) async {
          created.complete();
          await write.future;
          await file.writeAsString(content, flush: true);
        },
      );
      await created.future;

      expect(await LockFile.recover(lock), LockRecovery.unprovable);

      write.complete();
      final held = await acquiring;
      expect(lock.readAsStringSync(), isNotEmpty);
      await held.release();
      expect(names(), isEmpty);
    });

    test('a_waiting_attempt_leaves_no_witness_behind', () async {
      final held = await LockFile.acquire(
        lock,
        timeout: const Duration(seconds: 1),
      );
      await expectLater(
        LockFile.acquire(lock, timeout: const Duration(milliseconds: 100)),
        throwsA(isA<LockFileTimeout>()),
      );
      await held.release();
      expect(names(), isEmpty);
    });

    test('recover_leaves_a_lock_it_cannot_prove_dead', () async {
      final unprovable = <String, String>{
        'garbage': 'dead-owner',
        'no witness': jsonEncode({'token': 't', 'pid': 1, 'witness': null}),
        'witness gone': jsonEncode({
          'token': 't',
          'pid': 1,
          'witness': 'a.lock.live-t',
        }),
        'escaping witness': jsonEncode({
          'token': 't',
          'pid': 1,
          'witness': '../outside',
        }),
        'own pid': jsonEncode({
          'token': 't',
          'pid': pid,
          'witness': 'a.lock.live-t',
        }),
      };
      for (final entry in unprovable.entries) {
        lock.writeAsStringSync(entry.value);

        expect(
          await LockFile.recover(lock),
          LockRecovery.unprovable,
          reason: entry.key,
        );
        expect(lock.readAsStringSync(), entry.value, reason: entry.key);
        lock.deleteSync();
      }
    });

    test('recover_reports_an_absent_lock', () async {
      expect(await LockFile.recover(lock), LockRecovery.absent);
    });
  });
}

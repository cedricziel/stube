// The run lock between real isolates: only one `ForegroundRun` owns it, every other one exits
// before it reads the library, asks Files, sends a request or writes a ledger row, and the
// lock is free again after the owner ended normally, failed or was cancelled. The isolates
// start together and are ordered by messages, never by sleeping.

import 'dart:async';
import 'dart:io';
import 'dart:isolate';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/foreground_run.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/staged_copies.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_core/stube_core.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');

enum _Mode {
  /// Holds the run open from its first look at the conditions until it is released.
  hold,

  /// The folder check throws.
  fail,

  /// Runs through an empty library and ends.
  complete,
}

final class _Job {
  const _Job(this.out, this.id, this.mode, this.lock, this.db, this.log);

  final SendPort out;
  final int id;
  final _Mode mode;
  final String lock;
  final String db;
  final String log;
}

/// Everything a run could touch outside the lock is written here, with the worker's id.
final class _Source implements LibrarySource {
  _Source(this.touch);

  final void Function(String what) touch;

  @override
  Future<LibraryAccess> access() async {
    touch('library');
    return LibraryAccess.full;
  }

  @override
  Stream<LibraryAsset> assets() {
    touch('library');
    return const Stream.empty();
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    touch('library');
    return const Stream.empty();
  }
}

final class _Files implements BackupLinker {
  _Files(this.touch);

  final void Function(String what) touch;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    touch('files');
    return const LinkPaused('unexpected');
  }
}

/// One isolate: tells the test its port, waits for `go`, runs once, reports what came of it.
Future<void> _worker(_Job job) async {
  final inbox = ReceivePort();
  final go = Completer<void>();
  final release = Completer<void>();
  inbox.listen((message) {
    if (message == 'go' && !go.isCompleted) go.complete();
    if (message == 'release' && !release.isCompleted) release.complete();
  });
  void touch(String what) => File(
    job.log,
  ).writeAsStringSync('${job.id} $what\n', mode: FileMode.append, flush: true);
  void say(String kind, [Object? detail]) =>
      job.out.send([job.id, kind, detail]);

  final ledger = await BackupLedger.open(NativeDatabase(File(job.db)), _scope);
  final dir = Directory('${File(job.db).parent.path}/staging-${job.id}')
    ..createSync();
  final copies = StagedCopies(dir, deviceId: 'dev-1');
  final run = ForegroundRun(
    ledger: ledger,
    deviceId: 'dev-1',
    source: _Source(touch),
    copies: copies,
    pipeline: UploadPipeline(
      ledger: ledger,
      deviceId: 'dev-1',
      copies: copies,
      linker: _Files(touch),
      uploaderFor: (store) {
        touch('network');
        throw StateError('no request is made in this test');
      },
    ),
    verifyFolder: () async {
      touch('folder');
      if (job.mode == _Mode.fail) throw StateError('the folder check failed');
      return const DeviceFolderDone();
    },
    policy: const BackupPolicy(),
    conditions: () async {
      touch('conditions');
      if (job.mode == _Mode.hold) {
        say('running');
        await release.future;
      }
      return const DeviceConditions(
        network: NetworkState(link: NetworkLink.wifi),
      );
    },
    lockFile: File(job.lock),
    freeBytes: () async {
      touch('space');
      return 1 << 30;
    },
  );
  job.out.send([job.id, 'port', inbox.sendPort]);
  await go.future;
  try {
    final result = await run.run(
      origin: RunOrigin.explicit,
      cancel: release.future,
    );
    switch (result) {
      case RunNotStarted():
        say('not-started');
      case RunEnded(:final stopReason):
        say('ended', stopReason);
    }
  } on Object catch (error) {
    say('failed', error.runtimeType.toString());
  }
  await ledger.close();
  inbox.close();
}

/// The messages of the workers, taken in the order the test asks for them.
final class _Mailbox {
  final _events = <List<Object?>>[];
  final _waiting = <(bool Function(List<Object?>), Completer<List<Object?>>)>[];

  void add(List<Object?> event) {
    for (final waiter in List.of(_waiting)) {
      if (waiter.$1(event)) {
        _waiting.remove(waiter);
        waiter.$2.complete(event);
        return;
      }
    }
    _events.add(event);
  }

  Future<List<Object?>> take(bool Function(List<Object?>) test) {
    final at = _events.indexWhere(test);
    if (at >= 0) return Future.value(_events.removeAt(at));
    final waiter = Completer<List<Object?>>();
    _waiting.add((test, waiter));
    return waiter.future;
  }

  List<List<Object?>> get left => List.of(_events);
}

void main() {
  late Directory directory;
  late String lockPath;
  late String dbPath;
  late String logPath;
  late BackupLedger ledger;
  var spawned = 0;

  setUp(() async {
    directory = Directory.systemTemp.createTempSync('run_isolates');
    lockPath = '${directory.path}/backup.lock';
    dbPath = '${directory.path}/ledger.sqlite';
    logPath = '${directory.path}/touched.log';
    spawned = 0;
    ledger = await BackupLedger.open(NativeDatabase(File(dbPath)), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );
  });
  tearDown(() async {
    await ledger.close();
    directory.deleteSync(recursive: true);
  });

  /// Starts [count] workers of [mode] and waits until every one is ready.
  Future<(_Mailbox, Map<int, SendPort>)> spawn(int count, _Mode mode) async {
    final mail = _Mailbox();
    final port = ReceivePort();
    port.listen((m) => mail.add((m as List).cast<Object?>()));
    addTearDown(port.close);
    final ids = [for (var i = 0; i < count; i++) ++spawned];
    for (final id in ids) {
      await Isolate.spawn(
        _worker,
        _Job(port.sendPort, id, mode, lockPath, dbPath, logPath),
      );
    }
    final ports = <int, SendPort>{};
    for (var i = 0; i < count; i++) {
      final ready = await mail.take((e) => e[1] == 'port');
      ports[ready[0]! as int] = ready[2]! as SendPort;
    }
    return (mail, ports);
  }

  Future<int> runRows() async {
    var count = 0;
    while (await ledger.run(count + 1) != null) {
      count++;
    }
    return count;
  }

  List<String> touched() =>
      File(logPath).existsSync() ? File(logPath).readAsLinesSync() : const [];

  /// One worker of [mode], alone: its report once it ended.
  Future<List<Object?>> alone(_Mode mode) async {
    final (mail, ports) = await spawn(1, mode);
    ports.values.single.send('go');
    return mail.take(
      (e) => e[1] == 'ended' || e[1] == 'failed' || e[1] == 'not-started',
    );
  }

  group('simultaneous runs', () {
    test('only_one_of_many_isolates_starting_together_owns_the_lock', () async {
      const workers = 6;
      for (var round = 0; round < 3; round++) {
        final (mail, ports) = await spawn(workers, _Mode.hold);
        final before = touched().length;
        final rowsBefore = await runRows();

        // Everyone is ready: they start at the same moment.
        for (final port in ports.values) {
          port.send('go');
        }
        final running = await mail.take((e) => e[1] == 'running');
        final winner = running[0]! as int;
        for (var i = 0; i < workers - 1; i++) {
          await mail.take((e) => e[1] == 'not-started');
        }
        expect(
          mail.left.where((e) => e[1] == 'running'),
          isEmpty,
          reason:
              'round $round: a second run started while the first held the lock',
        );
        // The losers have all answered while the winner still holds the lock; what they
        // touched is nothing: every line written belongs to the winner.
        final lines = touched().skip(before).toList();
        expect(lines, isNotEmpty);
        expect(
          lines.where((l) => !l.startsWith('$winner ')),
          isEmpty,
          reason:
              'round $round: a run that did not own the lock touched $lines',
        );
        expect(
          await runRows(),
          rowsBefore + 1,
          reason: 'one run row, the winner\'s',
        );

        ports[winner]!.send('release');
        final ended = await mail.take((e) => e[1] == 'ended');
        expect((ended[0], ended[2]), (winner, 'cancelled'));
        for (final id in ports.keys.where((id) => id != winner)) {
          ports[id]!.send('release');
        }
        expect((await ledger.run(rowsBefore + 1))!.stopReason, 'cancelled');
      }
    });

    test('a_run_that_ended_normally_leaves_the_lock_to_the_next', () async {
      final first = await alone(_Mode.complete);
      expect((first[1], first[2]), ('ended', null));

      final second = await alone(_Mode.complete);

      expect((second[1], second[2]), ('ended', null));
      expect(await runRows(), 2);
    });

    test('a_run_that_failed_leaves_the_lock_to_the_next', () async {
      final failed = await alone(_Mode.fail);
      expect((failed[1], failed[2]), ('failed', 'StateError'));
      expect((await ledger.run(1))!.stopReason, 'error');

      final next = await alone(_Mode.complete);

      expect((next[1], next[2]), ('ended', null));
    });

    test('a_cancelled_run_leaves_the_lock_to_the_next', () async {
      final (mail, ports) = await spawn(1, _Mode.hold);
      ports.values.single.send('go');
      await mail.take((e) => e[1] == 'running');
      ports.values.single.send('release');
      final ended = await mail.take((e) => e[1] == 'ended');
      expect(ended[2], 'cancelled');

      final next = await alone(_Mode.complete);

      expect((next[1], next[2]), ('ended', null));
    });

    test(
      'a_run_that_cannot_start_touches_nothing_while_another_holds_the_lock',
      () async {
        final (mailA, portsA) = await spawn(1, _Mode.hold);
        portsA.values.single.send('go');
        await mailA.take((e) => e[1] == 'running');
        final before = touched().length;
        final rows = await runRows();

        final second = await alone(_Mode.complete);

        expect(second[1], 'not-started');
        expect(touched().skip(before), isEmpty);
        expect(await runRows(), rows);
        portsA.values.single.send('release');
        await mailA.take((e) => e[1] == 'ended');
      },
    );

    test('an_old_lock_is_not_taken_from_a_live_owner', () async {
      // Held here, with a record that says it was taken in 2000 and a file that old too.
      final held = await LockFile.acquire(
        File(lockPath),
        timeout: Duration.zero,
        writeContent: (file, content) async {
          await file.writeAsString(
            content.replaceFirst(
              RegExp(r'"acquired_at":"[^"]*"'),
              '"acquired_at":"2000-01-01T00:00:00.000Z"',
            ),
            flush: true,
          );
          file.setLastModifiedSync(DateTime.utc(2000));
        },
      );

      final other = await alone(_Mode.complete);

      expect(other[1], 'not-started');
      expect(touched(), isEmpty);
      await held.release();
      expect((await alone(_Mode.complete))[1], 'ended');
    });
  });
}

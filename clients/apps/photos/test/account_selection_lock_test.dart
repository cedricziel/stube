// The selection file is written by whichever Flutter engine of the app changes it, and an app
// process can run two engines (two isolates). These tests run the other engine as a real isolate.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sqlite_lock.dart';

const _origin = 'https://home.example.org';

/// The other engine: begins a sign-out whose read of the file stops half way, after the file was
/// read and before the change is written, so the test can change the file in that gap.
Future<void> _otherEngine(List<Object?> args) async {
  final path = args[0]! as String;
  final events = args[1]! as SendPort;
  final commands = ReceivePort();
  events.send(commands.sendPort);
  final go = Completer<void>();
  var stopped = false;
  final store = AccountSelection(
    File(path),
    readFile: (file) async {
      final contents = await file.readAsString();
      if (!stopped) {
        stopped = true;
        events.send('inside');
        await go.future;
      }
      return contents;
    },
  );
  await for (final message in commands) {
    switch (message) {
      case 'begin':
        unawaited(
          store
              .beginSignOut('account-a', _origin)
              .then<void>(
                (_) => events.send('done'),
                onError: (Object e) => events.send('failed:$e'),
              ),
        );
      case 'go':
        go.complete();
    }
  }
}

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('selection_lock');
    file = File('${dir.path}/selection.json')
      ..writeAsStringSync(
        jsonEncode({'account': 'seed', 'pendingServer': null}),
      );
  });
  tearDown(() => dir.deleteSync(recursive: true));

  String lockPath() => '${dir.path}/selection.lock';

  test(
    'two_engines_changing_the_selection_never_lose_each_others_sign_out',
    () async {
      final events = ReceivePort();
      final stream = events.asBroadcastStream();
      final isolate = await Isolate.spawn(_otherEngine, [
        file.path,
        events.sendPort,
      ]);
      addTearDown(() {
        isolate.kill(priority: Isolate.immediate);
        events.close();
      });
      final commands = await stream.first as SendPort;
      final inside = stream.where((e) => e == 'inside').first;
      final outcome = stream
          .where((e) => e == 'done' || (e is String && e.startsWith('failed')))
          .first;

      commands.send('begin');
      await inside;

      // This engine signs another account out while the first one holds its stale read.
      final mine = AccountSelection(
        file,
        lockPatience: const Duration(seconds: 20),
      ).beginSignOut('account-b', _origin);
      await Future.any<Object?>([
        mine,
        Future<void>.delayed(const Duration(milliseconds: 300)),
      ]);
      commands.send('go');

      expect(await outcome, 'done');
      await mine;
      final stored =
          jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      final fences = (stored['signOutFences'] as Map).keys.toSet();
      expect(fences, containsAll({'account-a', 'account-b'}));
      final attempts = (stored['signOutAttempts'] as List)
          .map((e) => (e as Map)['accountKey'])
          .toSet();
      expect(attempts, {'account-a', 'account-b'});
    },
  );

  test('a_busy_lock_fails_the_change_visibly_and_writes_nothing', () async {
    final held = SqliteLock.tryTake(lockPath())!;
    addTearDown(held.release);
    final before = file.readAsStringSync();
    final logged = <String>[];
    final store = AccountSelection(
      file,
      log: logged.add,
      lockPatience: const Duration(milliseconds: 250),
    );
    final timer = Stopwatch()..start();

    await expectLater(
      store.beginSignOut('account-a', _origin),
      throwsA(isA<SelectionUnavailable>()),
    );
    await expectLater(
      store.select('other'),
      throwsA(isA<SelectionUnavailable>()),
    );

    expect(timer.elapsed, lessThan(const Duration(seconds: 5)));
    expect(file.readAsStringSync(), before);
    expect(store.current.signOutRecovery, isNull);
    expect(logged, ['lock-busy']);
    expect(
      Directory(dir.path).listSync().where((e) => e.path.endsWith('.tmp')),
      isEmpty,
    );
  });

  test('a_lock_that_cannot_be_used_fails_the_change_without_waiting', () async {
    Directory(lockPath()).createSync();
    final before = file.readAsStringSync();
    final logged = <String>[];
    final store = AccountSelection(
      file,
      log: logged.add,
      lockPatience: const Duration(seconds: 30),
    );
    final timer = Stopwatch()..start();

    await expectLater(
      store.select('other'),
      throwsA(isA<SelectionUnavailable>()),
    );

    expect(timer.elapsed, lessThan(const Duration(seconds: 5)));
    expect(file.readAsStringSync(), before);
    expect(logged, ['lock-unusable']);
  });

  test('a_lock_is_given_up_after_a_change_and_after_a_failed_one', () async {
    var failWrites = false;
    final store = AccountSelection(
      file,
      writeFile: (f, contents) async {
        if (failWrites) throw const FileSystemException('disk full');
        await writeSelectionFile(f, contents);
      },
    );

    await store.select('first');
    SqliteLock.tryTake(lockPath())!.release();

    failWrites = true;
    await expectLater(store.select('second'), throwsA(anything));
    SqliteLock.tryTake(lockPath())!.release();

    failWrites = false;
    await store.select('third');
    expect(store.current.account, 'third');
  });

  test('a_change_waits_for_a_holder_that_lets_go_in_time', () async {
    final held = SqliteLock.tryTake(lockPath())!;
    final store = AccountSelection(
      file,
      lockPatience: const Duration(seconds: 10),
    );
    final change = store.select('later');
    await Future<void>.delayed(const Duration(milliseconds: 200));
    expect(store.current.account, isNot('later'));

    held.release();
    await change;

    expect(store.current.account, 'later');
  });
}

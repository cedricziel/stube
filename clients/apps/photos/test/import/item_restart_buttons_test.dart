// A share whose open files all wait for the person, found again after the app was killed: it is
// listed as paused with the buttons of its files, and Retry and Discard work through the engine.

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart' show ImportPhase;

import 'foreground_support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness a;
  late Harness b;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-restart-buttons-');
    file = File('${dir.path}/queue.db');
    a = await Harness.open(executor: NativeDatabase(file));
    a.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      a.bridge.declared[i] = 40 + i;
    }
    await a.intake.confirm(await a.stage());
    for (final item in await a.rig.queue.items('b1')) {
      await a.rig.queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unconfirmed' "
        "WHERE id = '${item.id}'",
      );
    }
    await a.crash();
    b = await Harness.open(executor: NativeDatabase(file), restartOf: a);
    addTearDown(b.rig.dispose);
    await b.engine.resumePending();
    await b.engine.whenIdle();
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  test('a_share_with_only_held_files_is_paused_after_a_restart', () {
    final reading = b.engine.current('b1');
    expect(reading?.phase, ImportPhase.paused);
    expect(reading?.pausedFor, 'unconfirmed');
    expect(
      b.engine.canResume('b1'),
      isFalse,
      reason:
          'a Resume would find nothing to run: the files have their buttons',
    );
    expect(b.server.uploadCount, 0, reason: 'nothing is sent by itself');
  });

  test('retry_all_after_a_restart_sends_the_held_files', () async {
    expect(await b.engine.retryAll('b1'), 3);
    await b.engine.whenIdle();

    final items = await b.rig.queue.items('b1');
    expect(items.map((i) => i.state), everyElement('done'));
  });

  test('discard_after_a_restart_leaves_the_file_out', () async {
    final items = await b.rig.queue.items('b1');
    expect(await b.engine.discardItem('b1', items.first.id), isTrue);
    await b.engine.whenIdle();

    final after = await b.rig.queue.items('b1');
    expect(after.first.state, 'skipped');
    expect(after.skip(1).map((i) => i.state), everyElement('held'));
  });
}

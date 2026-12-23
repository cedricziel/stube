// A file the person discarded stays left out when the app is killed and started again: the queue
// is the record, the restart reads it and sends nothing of that file.

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart' show ImportPhase;

import 'foreground_support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-discard-restart-');
    file = File('${dir.path}/queue.db');
    a = await Harness.open(executor: NativeDatabase(file));
    a.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      a.bridge.declared[i] = 40 + i;
    }
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  test('a_discarded_file_stays_left_out_after_a_restart', () async {
    await a.intake.confirm(await a.stage());
    final items = await a.rig.queue.items('b1');
    for (final i in [0, 1]) {
      await a.rig.queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = '${items[i].id}'",
      );
    }
    await a.engine.resumePending();
    await a.engine.whenIdle();
    expect(await a.engine.discardItem('b1', items[0].id), isTrue);
    final uploads = a.server.uploadCount;
    await a.crash();

    final b = await Harness.open(executor: NativeDatabase(file), restartOf: a);
    addTearDown(b.rig.dispose);
    await b.engine.resumePending();
    await b.engine.whenIdle();

    final after = {for (final i in await b.rig.queue.items('b1')) i.id: i};
    expect(
      [after[items[0].id]!.state, after[items[0].id]!.reason],
      ['skipped', 'discarded'],
    );
    expect(after[items[1].id]!.state, 'held');
    expect(b.server.uploadCount, uploads, reason: 'nothing of it is sent');
    // A share whose open files all wait for the person is not run again by a restart: it is
    // listed as paused, with the buttons of its files, and keeps their copies.
    expect(b.engine.current('b1')?.phase, ImportPhase.paused);
    expect(
      File('${b.rig.area.accountDirectory.path}/b1/${items[1].stagedName}')
          .existsSync(),
      isTrue,
    );
  });
}

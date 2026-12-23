// The queue file of version 1 (before what the person acknowledged about a shared landing folder
// was kept) and of version 2 (before the time an item last started its week afresh was kept) open
// as version 3 with their rows intact: nothing acknowledged (design A26), nobody retried (A27).

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:sqlite3/sqlite3.dart';

import 'support.dart';

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('stube-queue-migration-');
    file = File('${dir.path}/queue.sqlite');
  });
  tearDown(() => dir.deleteSync(recursive: true));

  // A file the way version [version] left it: the current schema without the columns of the later
  // versions, with a batch, an item and a verified landing folder in it.
  Future<void> fixture(int version) async {
    final q = await openQueue(executor: NativeDatabase(file));
    await batch(q);
    await item(q, id: 'i1');
    await q.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: 'stube:files:folder:one',
      name: 'Shared to Stube',
      now: t0,
    );
    await q.close();
    final raw = sqlite3.open(file.path)
      ..execute('ALTER TABLE import_item DROP COLUMN retried_at');
    if (version < 2) {
      raw
        ..execute('ALTER TABLE landing_folder DROP COLUMN audience_seen')
        ..execute('ALTER TABLE landing_folder DROP COLUMN audience_ack')
        ..execute('ALTER TABLE landing_folder DROP COLUMN audience_ack_at');
    }
    raw
      ..execute('PRAGMA user_version = $version')
      ..close();
  }

  Future<void> versionOne() => fixture(1);

  test(
    'a_version_1_file_opens_with_its_rows_and_nothing_acknowledged',
    () async {
      await versionOne();

      final q = await openQueue(executor: NativeDatabase(file));
      addTearDown(q.close);

      expect(
        (await select(q, 'PRAGMA user_version')).single['user_version'],
        3,
      );
      final folder = (await q.landingFolder('h1'))!;
      expect(folder.folderId, 'stube:files:folder:one');
      expect(folder.name, 'Shared to Stube');
      expect(folder.audienceSeen, isNull);
      expect(folder.audienceAck, isNull);
      expect(folder.audienceAckAt, isNull);
      expect(await q.batches(), hasLength(1));
    },
  );

  test('the_migrated_file_keeps_an_acknowledgement_it_is_given', () async {
    await versionOne();
    final q = await openQueue(executor: NativeDatabase(file));
    addTearDown(q.close);
    await q.holdForLandingFolder(
      'b1',
      checkedFolder: 'stube:files:folder:one',
      reason: 'folder_shared',
      now: t0,
      audienceSeen: 'seen',
    );

    expect(
      await q.useLandingFolder(
        'b1',
        folderId: 'stube:files:folder:one',
        verifiedAt: t0,
        acknowledge: 'seen',
      ),
      isTrue,
    );

    expect((await q.landingFolder('h1'))!.audienceAck, 'seen');
  });

  test('a_file_of_a_newer_version_is_still_refused', () async {
    final newer = sqlite3.openInMemory()..execute('PRAGMA user_version = 4');
    await expectLater(
      openQueue(executor: NativeDatabase.opened(newer)),
      throwsA(isA<ImportSchemaTooNew>()),
    );
  });

  test('a_version_2_file_opens_with_its_items_and_nobody_retried', () async {
    await fixture(2);

    final q = await openQueue(executor: NativeDatabase(file));
    addTearDown(q.close);

    expect((await select(q, 'PRAGMA user_version')).single['user_version'], 3);
    final items = await q.items('b1');
    expect(items, hasLength(1));
    expect(items.single.retriedAt, isNull);
    expect((await q.landingFolder('h1'))!.name, 'Shared to Stube');
  });

  test('a_version_1_file_has_both_new_parts_after_one_open', () async {
    await versionOne();

    final q = await openQueue(executor: NativeDatabase(file));
    addTearDown(q.close);

    expect((await q.items('b1')).single.retriedAt, isNull);
    expect((await q.landingFolder('h1'))!.audienceSeen, isNull);
  });
}

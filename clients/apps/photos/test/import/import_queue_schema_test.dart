import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:sqlite3/sqlite3.dart';

import 'support.dart';

Future<List<String>> _columns(ImportQueue q, String table) async => [
  for (final r in await select(q, 'PRAGMA table_info($table)'))
    r['name']! as String,
];

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;

  test('schema_v3_creates_batch_item_and_landing_folder', () async {
    final q = await openQueue();
    addTearDown(q.close);
    final tables = await select(
      q,
      "SELECT name FROM sqlite_master WHERE type = 'table' "
      "AND name NOT LIKE 'sqlite_%' ORDER BY name",
    );
    expect(
      [for (final t in tables) t['name']],
      [
        'import_batch', 'import_item', 'import_scope', 'landing_folder', //
      ],
    );
    expect((await select(q, 'PRAGMA user_version')).single['user_version'], 3);
    expect(await _columns(q, 'import_batch'), [
      'id', 'created_at', 'confirmed_at', 'server', 'account', 'household_id',
      'album_id', 'album_role', 'album_ack', 'landing_folder', 'cellular_ok',
      'state',
      'reason', 'attention_since', //
    ]);
    expect(await _columns(q, 'import_item'), [
      'id', 'batch_id', 'group_id', 'part', 'staged_name', 'display_name',
      'media_type', 'size', 'blake3', 'state', 'reason', 'upload_key',
      'upload_path', 'create_key', 'create_key_rename', 'add_key', 'file_id',
      'asset_id',
      'album_added',
      'attempts',
      'next_attempt_at',
      'key_replaced',
      'create_parent',
      'blob_misses',
      'asset_wait_since',
      'retried_at', //
    ]);
    expect(await _columns(q, 'import_scope'), [
      'id',
      'server',
      'account',
      'signing_out',
      'epoch',
      'teardown_owner',
      'teardown_lease_at',
    ]);
    expect(await _columns(q, 'landing_folder'), [
      'id', 'server', 'account', 'household_id', 'folder_id', 'name',
      'created_at', 'verified_at', 'audience_seen', 'audience_ack',
      'audience_ack_at', //
    ]);
  });

  test('item_part_and_state_reject_unknown_values', () async {
    final q = await openQueue();
    addTearDown(q.close);
    await batch(q);
    await expectLater(
      item(q, part: 'poster'),
      throwsA(isA<ImportWriteFailed>()),
    );
    await expectLater(
      q.database.customStatement(
        'INSERT INTO import_item (id, batch_id, part, staged_name, '
        'display_name, media_type, size, state, create_key, add_key, attempts, '
        "album_added) VALUES ('x', 'b1', 'single', 's', 'd', 'm', 1, "
        "'expired', 'a', 'b', 0, 0)",
      ),
      throwsA(anything),
    );
  });

  test('newer_schema_is_refused', () async {
    final newer = sqlite3.openInMemory()..execute('PRAGMA user_version = 4');
    await expectLater(
      openQueue(executor: NativeDatabase.opened(newer)),
      throwsA(
        isA<ImportSchemaTooNew>()
            .having((e) => e.found, 'found', 4)
            .having((e) => e.supported, 'supported', 3),
      ),
    );
  });

  test('batch_for_another_account_is_refused', () async {
    final q = await openQueue();
    addTearDown(q.close);
    await expectLater(
      q.createBatch(id: 'b1', owner: grace, householdId: 'h1', createdAt: t0),
      throwsA(isA<ImportScopeMismatch>()),
    );
    expect(await q.batches(), isEmpty);

    // A file that already holds another account's batch is not opened either.
    final dir = Directory.systemTemp.createTempSync('import-queue-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}/queue.db');
    final theirs = await openQueue(
      executor: NativeDatabase(file),
      scope: grace,
    );
    await batch(theirs);
    await theirs.close();
    await expectLater(
      openQueue(executor: NativeDatabase(file)),
      throwsA(isA<ImportScopeMismatch>()),
    );
    final mine = await openQueue(executor: NativeDatabase(file), scope: grace);
    expect(await mine.batches(), hasLength(1));
    await mine.close();
  });

  test('landing_folder_is_per_account_and_household', () async {
    final dir = Directory.systemTemp.createTempSync('import-queue-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}/queue.db');
    final q = await openQueue(executor: NativeDatabase(file));
    await q.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: 'stube:files:folder:one',
      name: 'Shared to Stube',
      now: t0,
    );
    expect((await q.landingFolder('h1'))!.folderId, 'stube:files:folder:one');
    expect(await q.landingFolder('h2'), isNull);

    // One current row per household: recording again replaces it.
    await q.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: 'stube:files:folder:two',
      name: 'Shared to Stube (2)',
      now: t0.add(const Duration(days: 1)),
    );
    expect((await q.landingFolder('h1'))!.folderId, 'stube:files:folder:two');
    expect(await select(q, 'SELECT id FROM landing_folder'), hasLength(1));

    await expectLater(
      q.recordLandingFolder(
        owner: grace,
        householdId: 'h1',
        folderId: 'stube:files:folder:three',
        name: 'Shared to Stube',
        now: t0,
      ),
      throwsA(isA<ImportScopeMismatch>()),
    );
    await q.close();

    // The folder an account recorded is never offered to another account.
    await expectLater(
      openQueue(executor: NativeDatabase(file), scope: grace),
      throwsA(isA<ImportScopeMismatch>()),
    );
  });
}

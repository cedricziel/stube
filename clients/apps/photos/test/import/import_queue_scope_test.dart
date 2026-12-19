import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:sqlite3/sqlite3.dart';

import 'support.dart';

const _otherServer = AccountScope(
  server: 'https://other.example',
  account: 'ada',
);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory dir;
  late File file;
  setUp(() {
    dir = Directory.systemTemp.createTempSync('import-scope-');
    file = File('${dir.path}/queue.db');
  });
  tearDown(() => dir.deleteSync(recursive: true));

  Future<ImportQueue> open(AccountScope scope) =>
      openQueue(executor: NativeDatabase(file), scope: scope);

  test('two_handles_on_the_same_empty_file_pin_the_first_scope_and_reject_the_other', () async {
    // Neither has written anything yet: the first open alone decides.
    final a = await open(ada);
    await expectLater(open(grace), throwsA(isA<ImportScopeMismatch>()));
    await expectLater(open(_otherServer), throwsA(isA<ImportScopeMismatch>()));
    await batch(a);
    expect(await a.batches(), hasLength(1));
    await a.close();
  });

  test('concurrent_first_opens_cannot_both_win', () async {
    // The pin is one row the database itself keeps single: a second scope
    // cannot be written, whatever the code around it does.
    final a = await open(ada);
    for (final id in [1, 2]) {
      await expectLater(
        a.database.customStatement(
          "INSERT INTO import_scope (id, server, account) VALUES ($id, 'x', 'y')",
        ),
        throwsA(anything),
        reason: 'id $id',
      );
    }
    expect(
      await a.database.customSelect('SELECT id FROM import_scope').get(),
      hasLength(1),
    );
    await a.close();

    // Two first opens racing on a fresh file: never two winners.
    final fresh = File('${dir.path}/race.db');
    final results = await Future.wait([
      for (final scope in [ada, grace])
        openQueue(
          executor: NativeDatabase(fresh),
          scope: scope,
        ).then<Object>((q) => q, onError: (Object e) => e),
    ]);
    final winners = results.whereType<ImportQueue>().toList();
    expect(winners.length, lessThanOrEqualTo(1));
    for (final failure in results.where((r) => r is! ImportQueue)) {
      expect(failure, isA<ImportQueueException>());
    }
    for (final w in winners) {
      await w.close();
    }
  });

  test('same_scope_reopen_after_close_works', () async {
    final first = await open(ada);
    await batch(first);
    await first.close();
    final again = await open(ada);
    addTearDown(again.close);
    expect(await again.batches(), hasLength(1));
  });

  test(
    'other_account_or_server_is_rejected_after_reopen_even_when_empty',
    () async {
      await (await open(ada)).close();
      await expectLater(open(grace), throwsA(isA<ImportScopeMismatch>()));
      await expectLater(
        open(_otherServer),
        throwsA(isA<ImportScopeMismatch>()),
      );
      await (await open(ada)).close();
    },
  );

  test('foreign_row_and_newer_schema_guards_still_fire', () async {
    final q = await open(ada);
    await q.database.customStatement(
      'INSERT INTO import_batch (id, created_at, server, account, household_id, '
      "state) VALUES ('fb', 1, 'https://other.example', 'zed', 'h9', 'staged')",
    );
    await q.close();
    await expectLater(open(ada), throwsA(isA<ImportScopeMismatch>()));

    final newer = sqlite3.openInMemory()..execute('PRAGMA user_version = 2');
    await expectLater(
      openQueue(executor: NativeDatabase.opened(newer)),
      throwsA(isA<ImportSchemaTooNew>()),
    );
  });

  test('accessors_never_return_or_touch_another_scopes_rows', () async {
    final q = await open(ada);
    addTearDown(q.close);
    await batch(q);
    await item(q);
    // Rows of another account that some other writer put in the file.
    await q.database.customStatement(
      'INSERT INTO import_batch (id, created_at, server, account, household_id, '
      "state) VALUES ('fb', 1, 'https://other.example', 'zed', 'h9', 'staged')",
    );
    await q.database.customStatement(
      'INSERT INTO import_item (id, batch_id, part, staged_name, display_name, '
      'media_type, size, state, create_key, add_key, attempts, album_added) '
      "VALUES ('fi', 'fb', 'single', 's', 'd', 'm', 1, 'held', 'fk1', 'fk2', "
      '0, 0)',
    );
    await q.database.customStatement(
      "UPDATE import_batch SET confirmed_at = 1 WHERE id = 'fb'",
    );
    // An unfinished item of that confirmed batch: the 7-day hold must skip it.
    await q.database.customStatement(
      'INSERT INTO import_item (id, batch_id, part, staged_name, display_name, '
      'media_type, size, state, create_key, add_key, attempts, album_added) '
      "VALUES ('fi2', 'fb', 'single', 's', 'd', 'm', 1, 'staged', 'fk3', 'fk4', "
      '0, 0)',
    );
    Future<List<Map<String, Object?>>> raw() async => [
      for (final r
          in await q.database
              .customSelect(
                "SELECT * FROM import_item WHERE id IN ('fi', 'fi2') "
                'ORDER BY id',
              )
              .get())
        r.data,
    ];
    final before = await raw();

    expect([for (final b in await q.batches()) b.id], ['b1']);
    expect(await q.batch('fb'), isNull);
    expect(await q.item('fi'), isNull);
    expect(await q.items('fb'), isEmpty);
    expect(await q.heldItems(), isEmpty);
    expect(await q.holdUnfinished(DateTime.utc(2030)), 0);
    await expectLater(
      item(q, id: 'x', batchId: 'fb'),
      throwsA(isA<ImportUnknownBatch>()),
    );
    for (final call in <Future<Object?> Function()>[
      () => q.renameKeyFor('fi'),
      () => q.recordHash('fi', blake3: hash, size: 1),
      () => q.replaceAddKey('fi'),
      () => q.restage('fi', size: 1),
    ]) {
      await expectLater(call(), throwsA(isA<ImportUnknownItem>()));
    }
    // The upload state is addressed by create key, and no key of this account
    // belongs to another scope's item.
    await expectLater(
      q.saveUploadState('fk1', blake3: hash, size: 1, key: 'k'),
      throwsA(isA<ImportUploadStateMismatch>()),
    );
    await q.clearUploadState('fk1');
    expect(await q.uploadStateFor('fk1'), isNull);
    expect(await q.itemByCreateKey('fk1'), isNull);
    expect(await raw(), before);
  });
}

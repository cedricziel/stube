import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  late StagingArea area;
  late ImportQueue queue;
  setUp(() async {
    world = World();
    area = world.area(ada);
    queue = await openQueue();
  });
  tearDown(() async {
    await queue.close();
    world.dispose();
  });

  Future<void> confirmed(String id, List<String> items) async {
    await stage(area, id, items);
    await (await area.batch(id))!.confirm(householdId: 'h1');
  }

  test(
    'unadopted_confirmed_manifest_is_listed_as_waiting_with_retry_and_discard',
    () async {
      await confirmed('b1', ['a', 'b']);
      await confirmed('b2', ['c']);
      world.advance(const Duration(days: 3));

      final waiting = await area.pendingAdoption();
      expect([for (final w in waiting) w.batchId], ['b1', 'b2']);
      expect(waiting.first.itemCount, 2);
      expect(waiting.first.confirmedAt, isNotNull);

      // Retry adopts it; discard deletes its staging.
      expect(await area.adopt('b1', queue), isTrue);
      await area.discard('b2');
      expect(await area.pendingAdoption(), isEmpty);
      expect(await area.batch('b2'), isNull);
      expect(await queue.items('b1'), hasLength(2));
    },
  );

  test('two_shares_that_name_their_files_alike_are_both_adopted', () async {
    await confirmed('b1', ['s0', 's1']);
    await confirmed('b2', ['s0']);

    expect(await area.adopt('b1', queue), isTrue);
    expect(await area.adopt('b2', queue), isTrue);

    expect(await queue.items('b1'), hasLength(2));
    final second = await queue.items('b2');
    expect(second.single.stagedName, 's0');
    expect(second.single.id, isNot('s0'));
  });

  test('an_unconfirmed_batch_is_not_adopted', () async {
    await stage(area, 'b1', ['a']);
    await expectLater(area.adopt('b1', queue), throwsStateError);
    expect(await queue.batch('b1'), isNull);
    expect((await area.batch('b1'))!.manifest.phase, StagingPhase.unconfirmed);
  });

  test('crash_after_manifest_before_row_is_adopted_once', () async {
    await confirmed('b1', ['a', 'b']);
    // The batch row was written, then the process died before the manifest
    // flipped to adopted.
    final manifest = (await area.batch('b1'))!.manifest;
    await queue.createBatch(
      id: 'b1',
      owner: ada,
      householdId: manifest.householdId!,
      createdAt: manifest.createdAt,
      confirmedAt: manifest.confirmedAt,
    );
    for (final i in manifest.items) {
      await queue.addItem(
        id: i.id,
        batchId: 'b1',
        part: i.part,
        stagedName: i.id,
        displayName: i.displayName,
        mediaType: i.mediaType,
        size: i.size,
      );
    }

    // The next run adopts by batch id: nothing is duplicated, and it is final.
    expect(await area.adopt('b1', queue), isFalse);
    expect(await area.adopt('b1', queue), isFalse);
    expect(await queue.batches(), hasLength(1));
    expect(await queue.items('b1'), hasLength(2));
    expect((await area.batch('b1'))!.manifest.phase, StagingPhase.adopted);
    expect(await area.pendingAdoption(), isEmpty);
  });

  test('adoption_writes_the_batch_and_its_items_together', () async {
    await stage(area, 'b1', ['a', 'b']);
    await (await area.batch('b1'))!.confirm(householdId: 'h1');
    // An item row that cannot be written (its id already belongs to another
    // batch) leaves no half batch behind and the manifest stays confirmed.
    await batch(queue, id: 'other');
    await item(queue, id: 'b1:b', batchId: 'other');
    await expectLater(
      area.adopt('b1', queue),
      throwsA(isA<ImportWriteFailed>()),
    );
    expect(await queue.batch('b1'), isNull);
    expect((await area.batch('b1'))!.manifest.phase, StagingPhase.confirmed);
  });

  test('confirmed_item_after_7_days_is_held_not_deleted', () async {
    await confirmed('b1', ['a', 'b']);
    expect(await area.adopt('b1', queue), isTrue);
    await queue.database.customStatement(
      "UPDATE import_item SET state = 'done' WHERE id = 'b1:b'",
    );

    world.advance(const Duration(days: 7) - const Duration(minutes: 1));
    expect(await queue.holdUnfinished(world.now), 0);

    world.advance(const Duration(minutes: 2));
    expect(await queue.holdUnfinished(world.now), 1);
    final held = (await queue.item('b1:a'))!;
    expect(held.state, 'held');
    expect(held.reason, 'unfinished');
    // A finished item is not touched, and the sweeper keeps the held file.
    expect((await queue.item('b1:b'))!.state, 'done');
    final report = await area.sweep(batchIdsWithRows: {'b1'});
    expect(report.deleted, isEmpty);
    final dir = (await area.batch('b1'))!.directory;
    expect(File('${dir.path}/a').existsSync(), isTrue);
    expect(
      [for (final i in await queue.heldItems()) i.displayName],
      ['IMG_a.jpg'],
    );
  });

  group('adoption is bound to the staging area\'s own scope', () {
    const otherServer = AccountScope(
      server: 'https://other.example',
      account: 'ada',
    );

    Future<ImportQueue> queueFor(AccountScope scope) => openQueue(scope: scope);

    test(
      'adopt_refuses_another_accounts_or_servers_queue_and_changes_nothing',
      () async {
        await confirmed('b1', ['a', 'b']);
        final dir = (await area.batch('b1'))!.directory;
        final manifest = File('${dir.path}/manifest.json').readAsStringSync();
        for (final scope in [grace, otherServer]) {
          final theirs = await queueFor(scope);
          addTearDown(theirs.close);
          await expectLater(
            area.adopt('b1', theirs),
            throwsA(isA<StagingScopeMismatch>()),
          );
          expect(await theirs.batches(), isEmpty);
        }
        expect(File('${dir.path}/manifest.json').readAsStringSync(), manifest);
        expect(
          (await area.batch('b1'))!.manifest.phase,
          StagingPhase.confirmed,
        );
        expect(await queue.batches(), isEmpty);
      },
    );

    test(
      'the_same_batch_id_in_two_scopes_is_adopted_only_by_its_own_area',
      () async {
        final theirsArea = world.area(grace);
        final theirsQueue = await queueFor(grace);
        addTearDown(theirsQueue.close);
        await confirmed('b1', ['a']);
        await stage(theirsArea, 'b1', ['x', 'y']);
        await (await theirsArea.batch('b1'))!.confirm(householdId: 'h2');

        await expectLater(
          theirsArea.adopt('b1', queue),
          throwsA(isA<StagingScopeMismatch>()),
        );
        await expectLater(
          area.adopt('b1', theirsQueue),
          throwsA(isA<StagingScopeMismatch>()),
        );
        expect(await area.adopt('b1', queue), isTrue);
        expect(await theirsArea.adopt('b1', theirsQueue), isTrue);
        expect([for (final i in await queue.items('b1')) i.stagedName], ['a']);
        expect(
          [for (final i in await theirsQueue.items('b1')) i.stagedName],
          ['x', 'y'],
        );
      },
    );

    test('adopt_rejects_an_invalid_manifest_and_keeps_it_unchanged', () async {
      await confirmed('b1', ['a', 'b']);
      final dir = (await area.batch('b1'))!.directory;
      final file = File('${dir.path}/manifest.json');
      final edits = <String, String Function(String)>{
        'another batch id': (m) => m.replaceFirst('"b1"', '"elsewhere"'),
        'unsafe item id': (m) => m.replaceFirst('"id":"a"', '"id":"../a"'),
        'duplicate item ids': (m) => m.replaceFirst('"id":"b"', '"id":"a"'),
      };
      for (final MapEntry(:key, :value) in edits.entries) {
        final original = file.readAsStringSync();
        final bad = value(original);
        expect(bad, isNot(original), reason: key);
        file.writeAsStringSync(bad);
        await expectLater(
          area.adopt('b1', queue),
          throwsA(isA<StagingManifestInvalid>()),
          reason: key,
        );
        expect(file.readAsStringSync(), bad, reason: key);
        expect(await queue.batches(), isEmpty, reason: key);
        file.writeAsStringSync(original);
      }
    });
  });
}

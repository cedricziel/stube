// The 7-day prompt (design A27): an item that did not finish a week after its share was confirmed
// is held for the person; one that already has its Files entry or its library asset is not, since
// neither Retry nor Discard may touch it and its own step has its own bounds.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';

import 'support.dart';

void main() {
  late ImportQueue queue;
  final confirmed = DateTime.utc(2026, 4, 1);

  setUp(() async {
    queue = await openQueue();
    await batch(queue);
    await queue.database.customStatement(
      'UPDATE import_batch SET confirmed_at = ${confirmed.millisecondsSinceEpoch}',
    );
  });
  tearDown(() => queue.close());

  Future<void> addItem(
    String id,
    String state, {
    String? fileId,
    String? assetId,
    String? createParent,
  }) async {
    await item(queue, id: id);
    await queue.database.customStatement(
      "UPDATE import_item SET state = '$state', "
      "file_id = ${fileId == null ? 'NULL' : "'$fileId'"}, "
      "asset_id = ${assetId == null ? 'NULL' : "'$assetId'"}, "
      "create_parent = ${createParent == null ? 'NULL' : "'$createParent'"} "
      "WHERE id = '$id'",
    );
  }

  Future<ImportItemRow> row(String id) async =>
      (await queue.items('b1')).singleWhere((r) => r.id == id);

  final aWeekLater = confirmed.add(const Duration(days: 7));

  test('an_item_with_no_file_or_asset_is_held_after_a_week', () async {
    for (final state in ['staged', 'hashing', 'waiting_network', 'uploading']) {
      await addItem(state, state);
    }
    await addItem('linking', 'linking');

    expect(await queue.holdUnfinished(aWeekLater), 5);

    for (final row in await queue.items('b1')) {
      expect((row.state, row.reason), ('held', 'unfinished'), reason: row.id);
    }
  });

  test('an_item_with_its_files_entry_or_asset_is_not_held', () async {
    await addItem('made', 'linking', fileId: 'stube:files:node:1');
    await addItem('waiting', 'waiting_asset', fileId: 'stube:files:node:2');
    await addItem(
      'album',
      'adding_to_album',
      fileId: 'stube:files:node:3',
      assetId: 'stube:photos:asset:1',
    );

    expect(await queue.holdUnfinished(aWeekLater), 0);

    expect(
      [for (final r in await queue.items('b1')) r.state],
      ['linking', 'waiting_asset', 'adding_to_album'],
    );
  });

  test('nothing_is_held_before_the_week_is_over', () async {
    await addItem('a', 'uploading');

    expect(
      await queue.holdUnfinished(
        aWeekLater.subtract(const Duration(minutes: 1)),
      ),
      0,
    );
  });

  group('Retry starts a new week', () {
    final dayEight = confirmed.add(const Duration(days: 8));

    test('a_retried_item_is_held_again_only_a_week_after_the_retry', () async {
      await addItem('a', 'uploading');
      await queue.holdUnfinished(aWeekLater);

      expect(await queue.retryPart('a', now: dayEight), isTrue);

      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(hours: 1))),
        0,
      );
      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(days: 7))),
        1,
      );
      expect((await row('a')).reason, 'unfinished');
    });

    test('an_unconfirmed_create_retried_starts_a_new_week_too', () async {
      await addItem('a', 'linking', createParent: 'stube:files:folder:1');
      await queue.holdUnfinished(aWeekLater);
      expect((await row('a')).reason, 'unconfirmed');

      expect(await queue.retryPart('a', now: dayEight), isTrue);

      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(hours: 1))),
        0,
      );
      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(days: 7))),
        1,
      );
    });

    test('an_item_that_was_not_retried_keeps_the_batchs_week', () async {
      await addItem('a', 'uploading');
      await addItem('b', 'uploading');
      await queue.holdUnfinished(aWeekLater);
      await queue.retryPart('a', now: dayEight);

      expect(await queue.holdUnfinished(dayEight), 0);
      expect((await row('b')).state, 'held');
    });
  });

  group('what a week without an answer may have left', () {
    test('a_create_that_may_have_been_sent_is_held_as_unconfirmed', () async {
      await addItem('a', 'linking', createParent: 'stube:files:folder:1');

      await queue.holdUnfinished(aWeekLater);

      final held = await row('a');
      expect((held.state, held.reason), ('held', 'unconfirmed'));
    });

    test('retrying_it_takes_a_new_create_key_not_the_old_one', () async {
      await addItem('a', 'linking', createParent: 'stube:files:folder:1');
      final before = (await row('a')).createKey;
      await queue.holdUnfinished(aWeekLater);

      await queue.retryPart('a', now: aWeekLater);

      final again = await row('a');
      expect(again.state, 'linking');
      expect(again.createKey, isNot(before));
      expect(again.fileId, isNull);
    });

    test('an_upload_that_was_not_confirmed_is_held_as_unfinished', () async {
      await addItem('a', 'uploading');

      await queue.holdUnfinished(aWeekLater);

      expect((await row('a')).reason, 'unfinished');
    });
  });

  group('a share the person has to answer for first', () {
    test('a_share_held_for_its_folder_keeps_its_files_as_they_are', () async {
      await addItem('a', 'uploading');
      await queue.holdForLandingFolder(
        'b1',
        checkedFolder: null,
        reason: 'folder_shared',
        now: confirmed,
        audienceSeen: 'seen',
      );

      expect(await queue.holdUnfinished(aWeekLater), 0);

      expect((await row('a')).state, 'uploading');
    });

    test('its_week_begins_when_it_goes_on', () async {
      await addItem('a', 'uploading');
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: 'stube:files:folder:one',
        name: 'Shared to Stube',
        now: confirmed,
      );
      await queue.holdForLandingFolder(
        'b1',
        checkedFolder: 'stube:files:folder:one',
        reason: 'folder_shared',
        now: confirmed,
        audienceSeen: 'seen',
      );
      final dayEight = confirmed.add(const Duration(days: 8));
      expect(
        await queue.useLandingFolder(
          'b1',
          folderId: 'stube:files:folder:one',
          verifiedAt: dayEight,
          acknowledge: 'seen',
        ),
        isTrue,
      );

      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(hours: 1))),
        0,
      );
      expect(
        await queue.holdUnfinished(dayEight.add(const Duration(days: 7))),
        1,
      );
    });

    test('only_the_batches_named_are_held', () async {
      await addItem('a', 'uploading');

      expect(await queue.holdUnfinished(aWeekLater, batchIds: {'other'}), 0);
      expect(await queue.holdUnfinished(aWeekLater, batchIds: {'b1'}), 1);
    });
  });
}

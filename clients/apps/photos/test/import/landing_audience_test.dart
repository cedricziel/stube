// "Import anyway" for a landing folder that is shared (design A26): it acknowledges exactly what
// the check found and nothing else. A folder that is shared with more people, gets a new link, is
// replaced or cannot be read is never imported into on the strength of an earlier answer.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';

import 'landing_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeFiles files;
  late LandingFolders landing;
  late String folder;
  final now = DateTime.utc(2026, 4, 1, 12);

  setUp(() async {
    queue = await openQueue();
    files = FakeFiles();
    landing = LandingFolders(queue: queue, files: files, now: () => now);
    await batch(queue);
    folder = files.addFolder('Shared to Stube');
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: folder,
      name: 'Shared to Stube',
      now: t0,
    );
  });
  tearDown(() => queue.close());

  Future<LandingFolderRow> recorded() async =>
      (await queue.landingFolder('h1'))!;

  // "Import anyway" for what the hold last showed.
  Future<LandingOutcome> anyway() async => landing.importAnyway(
    'b1',
    shown: (await recorded()).audienceSeen ?? 'nothing shown',
  );

  // The folder is shared with one person and the check held the batch for it.
  Future<void> held() async {
    files.shares[folder] = 1;
    final out = await landing.prepare('b1');
    expect(out.reason, 'folder_shared');
    expect(out.importAnywayOffered, isTrue);
  }

  test(
    'the_hold_records_what_it_found_shared_and_acknowledges_nothing',
    () async {
      await held();

      final row = await recorded();
      expect(row.audienceSeen, isNotNull);
      expect(row.audienceAck, isNull);
      expect(row.audienceAckAt, isNull);
    },
  );

  test('import_anyway_acknowledges_what_was_seen_and_lifts_the_hold', () async {
    await held();
    final seen = (await recorded()).audienceSeen;

    final out = await anyway();

    expect(out.isReady, isTrue);
    expect(out.folderId, folder);
    final row = await recorded();
    expect(row.audienceAck, seen);
    expect(row.audienceAckAt, now.millisecondsSinceEpoch);
    final batchRow = (await queue.batch('b1'))!;
    expect(batchRow.state, 'staged');
    expect(batchRow.landingFolder, folder);
  });

  test('the_acknowledgement_holds_for_the_next_run_of_that_folder', () async {
    await held();
    await anyway();
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    final again = await landing.prepare('b1');

    expect(again.isReady, isTrue, reason: 'nothing changed since the answer');
  });

  test('nothing_stored_names_who_the_folder_is_shared_with', () async {
    await held();
    await anyway();

    final row = await recorded();
    expect(row.audienceAck, matches(RegExp(r'^[0-9a-f]{64}$')));
    expect(row.audienceSeen, matches(RegExp(r'^[0-9a-f]{64}$')));
  });

  test(
    'import_anyway_asks_again_when_the_folder_is_shared_with_more_people',
    () async {
      await held();
      await anyway();
      files.shares[folder] = 2;
      await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

      final again = await landing.prepare('b1');

      expect(again.isReady, isFalse);
      expect(again.reason, 'folder_shared');
      expect(again.importAnywayOffered, isTrue);
      final row = await recorded();
      expect(row.audienceSeen, isNot(row.audienceAck));
    },
  );

  test('import_anyway_asks_again_for_a_new_link', () async {
    await held();
    await anyway();
    files.links[folder] = 1;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    final again = await landing.prepare('b1');

    expect(again.reason, 'folder_shared');
  });

  test('import_anyway_asks_again_for_a_share_on_an_ancestor', () async {
    await held();
    await anyway();
    files.shares[files.root] = 1;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    final again = await landing.prepare('b1');

    expect(again.reason, 'folder_shared');
  });

  test('a_folder_that_is_private_again_needs_no_acknowledgement', () async {
    await held();
    await anyway();
    files.shares[folder] = 0;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    final again = await landing.prepare('b1');

    expect(again.isReady, isTrue);
  });

  test(
    'import_anyway_holds_again_when_the_audience_changed_since_the_hold',
    () async {
      await held();
      final seen = (await recorded()).audienceSeen;
      files.shares[folder] = 2;

      final out = await landing.importAnyway('b1', shown: seen!);

      expect(out.isReady, isFalse);
      expect(out.reason, 'folder_shared');
      expect(out.importAnywayOffered, isTrue);
      final row = await recorded();
      expect(row.audienceAck, isNull, reason: 'the person saw something else');
      expect(row.audienceSeen, isNot(seen));
      expect((await queue.batch('b1'))!.state, 'held');
    },
  );

  test('import_anyway_never_applies_to_a_folder_that_cannot_be_read', () async {
    files.sharesForbidden.add(folder);
    final out = await landing.prepare('b1');
    expect(out.reason, 'access');
    expect(out.importAnywayOffered, isFalse);

    final again = await anyway();

    expect(again.isReady, isFalse);
    expect(again.reason, 'access');
    expect((await recorded()).audienceAck, isNull);
  });

  test(
    'import_anyway_does_nothing_for_a_batch_that_is_not_held_for_it',
    () async {
      final out = await anyway();

      expect(out.isReady, isFalse);
      expect((await recorded()).audienceAck, isNull);
      expect(files.calls, 0, reason: 'nothing is asked of the server');
    },
  );

  test(
    'a_check_that_cannot_be_completed_never_reads_the_acknowledgement',
    () async {
      await held();
      await anyway();
      files.linksFail.add(folder);
      await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

      final again = await landing.prepare('b1');

      expect(again.isReady, isFalse);
      expect(again.reason, 'folder_unknown');
    },
  );

  test('replacing_the_folder_clears_what_was_seen_and_acknowledged', () async {
    await held();
    await anyway();
    files.trash(folder);
    files.shares[folder] = 0;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    final out = await landing.prepare('b1');

    expect(out.isReady, isTrue);
    expect(out.folderId, isNot(folder));
    final row = await recorded();
    expect(row.audienceSeen, isNull);
    expect(row.audienceAck, isNull);
    expect(row.audienceAckAt, isNull);
  });

  test('a_new_private_folder_replaces_the_shared_one_and_its_answer', () async {
    await held();
    await anyway();
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);
    files.shares[folder] = 0;

    final out = await landing.chooseNewFolder('b1');

    expect(out.isReady, isTrue);
    expect(out.folderId, isNot(folder));
    final row = await recorded();
    expect(row.folderId, out.folderId);
    expect(row.audienceAck, isNull);
    expect(row.name, 'Shared to Stube (2)');
  });

  test(
    'an_audience_that_cannot_be_read_in_full_is_unknown_not_shared',
    () async {
      files.shares[folder] = 1;
      files.audienceFails.add(folder);

      final out = await landing.prepare('b1');

      expect(out.reason, 'folder_unknown');
      expect(out.importAnywayOffered, isFalse);
      expect((await recorded()).audienceSeen, isNull);
      final again = await anyway();
      expect(again.isReady, isFalse);
      expect((await recorded()).audienceAck, isNull);
    },
  );

  test('the_order_of_the_answers_does_not_change_the_hash', () async {
    files.shares[folder] = 2;
    files.links[folder] = 1;
    await landing.prepare('b1');
    final first = (await recorded()).audienceSeen;
    files.reverse = true;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);

    await landing.prepare('b1');

    expect((await recorded()).audienceSeen, first);
  });

  test('import_anyway_refuses_what_a_later_check_replaced', () async {
    await held();
    final shown = (await recorded()).audienceSeen!;
    // Another share of the same folder is checked after the person's screen was drawn: the
    // folder is shared with more people now, and that is what the record says it last found.
    files.shares[folder] = 2;
    await queue.holdBatch('b1', reason: 'folder_shared', now: t0);
    await landing.prepare('b1');
    expect((await recorded()).audienceSeen, isNot(shown));
    files.shares[folder] = 1;

    final out = await landing.importAnyway('b1', shown: shown);

    expect(out.isReady, isFalse);
    expect(out.reason, 'folder_shared');
    expect((await recorded()).audienceAck, isNull);
    expect((await queue.batch('b1'))!.state, 'held');
  });

  test('a_new_folder_is_not_made_while_the_home_root_is_shared', () async {
    await held();
    files.shares[files.root] = 1;
    final created = files.created.length;

    final out = await landing.chooseNewFolder('b1');

    expect(out.isReady, isFalse);
    expect(out.reason, 'parent_shared');
    expect(files.created, hasLength(created), reason: 'no empty folder left');
    expect((await recorded()).folderId, folder, reason: 'nothing was replaced');
    expect((await queue.batch('b1'))!.state, 'held');
  });

  test('a_refused_new_folder_leaves_the_hold_as_it_was', () async {
    await held();
    final seen = (await recorded()).audienceSeen;
    files.shares[files.root] = 1;

    await landing.chooseNewFolder('b1');

    final batchRow = (await queue.batch('b1'))!;
    expect(batchRow.state, 'held');
    expect(batchRow.reason, 'folder_shared', reason: 'not the refusal');
    expect((await recorded()).audienceSeen, seen);
    // Import anyway is still there and still works.
    files.shares[files.root] = 0;
    final out = await landing.importAnyway('b1', shown: seen!);
    expect(out.isReady, isTrue);
  });

  test('a_new_folder_is_made_once_the_home_root_is_private_again', () async {
    await held();
    files.shares[files.root] = 1;
    await landing.chooseNewFolder('b1');
    files.shares[files.root] = 0;
    files.shares[folder] = 0;

    final out = await landing.chooseNewFolder('b1');

    expect(out.isReady, isTrue);
    expect(out.folderId, isNot(folder));
    expect((await queue.batch('b1'))!.state, 'staged');
  });

  test('a_hold_the_check_does_not_name_is_never_written', () async {
    await held();

    await expectLater(
      queue.holdForLandingFolder(
        'b1',
        checkedFolder: folder,
        reason: 'parent_shared',
        now: t0,
      ),
      throwsA(isA<ImportWriteFailed>()),
    );
    expect((await queue.batch('b1'))!.reason, 'folder_shared');
  });
}

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';

import 'landing_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeFiles files;
  late LandingFolders landing;
  final now = DateTime.utc(2026, 4, 1, 12);

  setUp(() async {
    queue = await openQueue();
    files = FakeFiles();
    landing = LandingFolders(queue: queue, files: files, now: () => now);
    await batch(queue);
  });
  tearDown(() => queue.close());

  Future<void> record(String id, {String name = 'Shared to Stube'}) =>
      queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: id,
        name: name,
        now: t0,
      );

  group('creating the folder', () {
    test('a_fresh_account_gets_its_own_checked_folder', () async {
      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isTrue);
      expect(outcome.importAnywayOffered, isFalse);
      expect(outcome.reason, isNull);
      final recorded = (await queue.landingFolder('h1'))!;
      expect(outcome.folderId, recorded.folderId);
      expect(recorded.name, 'Shared to Stube');
      expect(recorded.verifiedAt, now.millisecondsSinceEpoch);
      expect((await queue.batch('b1'))!.landingFolder, recorded.folderId);
    });

    test(
      'name_taken_creates_the_next_free_name_without_reading_the_old_folder',
      () async {
        final old = files.addFolder('Shared to Stube');
        final old2 = files.addFolder('Shared to Stube (2)');

        final outcome = await landing.prepare('b1');

        expect(outcome.isReady, isTrue);
        expect((await queue.landingFolder('h1'))!.name, 'Shared to Stube (3)');
        expect(files.reads, isNot(contains(old)));
        expect(files.reads, isNot(contains(old2)));
        expect(files.created.map((c) => c['name']), [
          'Shared to Stube',
          'Shared to Stube (2)',
          'Shared to Stube (3)',
        ]);
      },
    );

    test('ensure_true_is_never_sent', () async {
      files.addFolder('Shared to Stube');
      await landing.prepare('b1');

      expect(files.created, isNotEmpty);
      for (final body in files.created) {
        expect(body.containsKey('ensure'), isFalse);
        expect(body.keys, unorderedEquals(['parent', 'name']));
        expect(body['parent'], files.root);
      }
    });

    test('second_account_never_uses_the_first_accounts_folder', () async {
      await landing.prepare('b1');
      final adas = (await queue.landingFolder('h1'))!.folderId;
      final other = await openQueue(scope: grace);
      addTearDown(other.close);
      await batch(other);
      files.reads.clear();

      final outcome = await LandingFolders(
        queue: other,
        files: files,
        now: () => now,
      ).prepare('b1');

      expect(outcome.isReady, isTrue);
      expect(outcome.folderId, isNot(adas));
      expect(files.reads, isNot(contains(adas)));
      expect((await other.landingFolder('h1'))!.name, 'Shared to Stube (2)');
    });
  });

  group('verifying the recorded folder', () {
    test('recorded_folder_is_reused_only_after_verification', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.folderId, id);
      expect(files.created, isEmpty);
      // Read as a folder, its chain walked, and every node asked for shares and links.
      expect(files.reads, containsAll([id, files.root]));
      expect((await queue.landingFolder('h1'))!.verifiedAt, isNotNull);
    });

    test(
      'landing_folder_recheck_covers_root_grants_even_for_a_fresh_folder',
      () async {
        files.shares[files.root] = 1;

        final outcome = await landing.prepare('b1');

        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'folder_shared');
        final batchRow = (await queue.batch('b1'))!;
        expect(batchRow.state, 'held');
        expect(batchRow.reason, 'folder_shared');
        expect(batchRow.landingFolder, isNull);
        expect((await queue.landingFolder('h1'))!.verifiedAt, isNull);
      },
    );

    for (final where in ['folder', 'parent', 'root']) {
      for (final kind in ['share', 'link']) {
        test('share_or_link_on_folder_or_ancestor_holds_the_batch '
            '($kind on $where)', () async {
          final mid = files.addFolder('Mid');
          final id = files.addFolder('Shared to Stube', parent: mid);
          await record(id);
          final target = {
            'folder': id,
            'parent': mid,
            'root': files.root,
          }[where]!;
          (kind == 'share' ? files.shares : files.links)[target] = 1;

          final outcome = await landing.prepare('b1');

          expect(outcome.isReady, isFalse);
          expect(outcome.reason, 'folder_shared');
          expect(outcome.importAnywayOffered, isTrue);
          expect((await queue.batch('b1'))!.state, 'held');
          expect((await queue.batch('b1'))!.landingFolder, isNull);
        });
      }
    }

    test('cut_chain_that_misses_the_home_root_holds_the_batch', () async {
      final id = files.addFolder('Shared to Stube');
      files.cut(id);
      await record(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'folder_unknown');
      expect(outcome.importAnywayOffered, isFalse);
    });

    test('unreadable_share_state_holds_the_batch', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.linksFail.add(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'folder_unknown');
      expect((await queue.batch('b1'))!.reason, 'folder_unknown');
    });

    test('unreadable_state_outranks_a_found_share', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.shares[files.root] = 1;
      files.linksFail.add(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.reason, 'folder_unknown');
      expect(outcome.importAnywayOffered, isFalse);
    });

    test('forbidden_folder_read_holds_with_access_reason', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.folderForbidden.add(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'access');
      expect(files.created, isEmpty);
      expect((await queue.batch('b1'))!.reason, 'access');
    });

    test('a_failed_folder_read_holds_as_unknown_and_creates_nothing', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.folderFails.add(id);

      final outcome = await landing.prepare('b1');

      expect(outcome.reason, 'folder_unknown');
      expect(files.created, isEmpty);
    });

    test(
      'import_anyway_is_not_offered_for_a_missing_or_unreadable_folder',
      () async {
        final id = files.addFolder('Shared to Stube');
        await record(id);
        for (final setup in <void Function()>[
          () => files.folderForbidden.add(id),
          () {
            files.folderForbidden.clear();
            files.folderFails.add(id);
          },
          () {
            files.folderFails.clear();
            files.sharesForbidden.add(id);
          },
          () {
            files.sharesForbidden.clear();
            files.cut(id);
          },
        ]) {
          setup();
          final outcome = await landing.prepare('b1');
          expect(outcome.isReady, isFalse);
          expect(outcome.importAnywayOffered, isFalse);
        }
      },
    );

    test('deleted_folder_is_recreated_fresh_and_checked', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.trash(id);
      files.shares[files.root] = 0;

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isTrue);
      expect(outcome.folderId, isNot(id));
      final recorded = (await queue.landingFolder('h1'))!;
      expect(recorded.folderId, outcome.folderId);
      expect(recorded.verifiedAt, isNotNull);
      expect(files.reads, contains(outcome.folderId));
    });

    test('a_deleted_folder_whose_new_home_is_shared_is_held', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.trash(id);
      files.links[files.root] = 2;

      final outcome = await landing.prepare('b1');

      expect(outcome.reason, 'folder_shared');
    });
  });

  group('holds on the batch', () {
    test('a_hold_for_another_reason_survives_a_good_check', () async {
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isTrue);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'held');
      expect(b.reason, 'household_changed');
      expect(b.landingFolder, outcome.folderId);
    });

    test('the_first_time_it_needed_attention_is_kept', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.shares[id] = 1;
      var clock = now;
      landing = LandingFolders(queue: queue, files: files, now: () => clock);
      await landing.prepare('b1');
      final first = (await queue.batch('b1'))!.attentionSince;
      clock = now.add(const Duration(hours: 3));

      await landing.prepare('b1');

      expect(first, now.millisecondsSinceEpoch);
      expect((await queue.batch('b1'))!.attentionSince, first);
    });
  });

  group('choosing a new private folder', () {
    test('a_new_folder_takes_the_next_free_name_and_is_checked', () async {
      final id = files.addFolder('Shared to Stube');
      await record(id);
      files.shares[id] = 1;
      expect((await landing.prepare('b1')).reason, 'folder_shared');

      final outcome = await landing.chooseNewFolder('b1');

      expect(outcome.isReady, isTrue);
      final recorded = (await queue.landingFolder('h1'))!;
      expect(recorded.name, 'Shared to Stube (2)');
      expect(recorded.folderId, outcome.folderId);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'staged');
      expect(b.reason, isNull);
      expect(b.landingFolder, outcome.folderId);
    });

    test('a_new_folder_under_a_shared_root_is_held_again', () async {
      files.shares[files.root] = 1;
      expect((await landing.prepare('b1')).reason, 'folder_shared');

      final outcome = await landing.chooseNewFolder('b1');

      expect(outcome.reason, 'folder_shared');
      expect((await queue.batch('b1'))!.state, 'held');
    });
  });

  group('a check holds for the moment it ran', () {
    test('landing_check_makes_no_promise_after_concurrent_change', () async {
      final first = await landing.prepare('b1');
      expect(first.isReady, isTrue);

      // Someone shares the home root while the run is creating files.
      files.shares[files.root] = 1;

      // The outcome already handed out is not revoked; the next run checks again.
      expect(first.isReady, isTrue);
      final next = await landing.prepare('b1');
      expect(next.isReady, isFalse);
      expect(next.reason, 'folder_shared');
    });

    test(
      'a_second_prepare_checks_again_instead_of_trusting_verified_at',
      () async {
        await landing.prepare('b1');
        files.reads.clear();

        await landing.prepare('b1');

        expect(files.reads, contains(files.root));
      },
    );
  });
}

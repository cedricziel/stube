import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:photos/import/remote_access.dart';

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
    test('a_hold_for_another_reason_is_not_checked_over', () async {
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'household_changed');
      expect(outcome.importAnywayOffered, isFalse);
      expect(files.calls, 0);
      expect(files.created, isEmpty);
      expect(await queue.landingFolder('h1'), isNull);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'held');
      expect(b.reason, 'household_changed');
      expect(b.landingFolder, isNull);
    });

    test('choosing_a_new_folder_does_not_check_over_it_either', () async {
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await landing.chooseNewFolder('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'household_changed');
      expect(files.calls, 0);
      expect(await queue.landingFolder('h1'), isNull);
    });

    test('a_failed_check_never_replaces_a_hold_for_another_reason', () async {
      files.shares[files.root] = 1;
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final outcome = await landing.prepare('b1');

      expect(outcome.reason, 'household_changed');
      expect((await queue.batch('b1'))!.reason, 'household_changed');
    });

    test('a_hold_that_arrives_during_a_good_check_is_kept', () async {
      final release = files.gateChain('stube:files:folder:0');
      final run = landing.prepare('b1');
      await files.chainEntered['stube:files:folder:0']!.future;
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);
      release.complete();

      final outcome = await run;

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'household_changed');
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'held');
      expect(b.reason, 'household_changed');
      expect(b.landingFolder, isNull);
      expect((await queue.landingFolder('h1'))!.verifiedAt, isNull);
    });

    test('a_hold_that_arrives_during_a_failing_check_is_kept', () async {
      files.shares[files.root] = 1;
      final release = files.gateChain('stube:files:folder:0');
      final run = landing.prepare('b1');
      await files.chainEntered['stube:files:folder:0']!.future;
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);
      release.complete();

      final outcome = await run;

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'household_changed');
      final b = (await queue.batch('b1'))!;
      expect(b.reason, 'household_changed');
      expect(b.state, 'held');
    });

    test(
      'a_later_good_check_cannot_lift_a_hold_a_failure_did_not_write',
      () async {
        files.shares[files.root] = 1;
        await queue.holdBatch('b1', reason: 'household_changed', now: t0);
        await landing.prepare('b1');
        files.shares.clear();

        final outcome = await landing.prepare('b1');

        expect(outcome.isReady, isFalse);
        expect((await queue.batch('b1'))!.reason, 'household_changed');
        expect(files.calls, 0);
      },
    );

    test('a_folder_hold_is_still_lifted_by_a_later_good_check', () async {
      files.shares[files.root] = 1;
      expect((await landing.prepare('b1')).reason, 'folder_shared');
      files.shares.clear();

      final outcome = await landing.prepare('b1');

      expect(outcome.isReady, isTrue);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'staged');
      expect(b.reason, isNull);
    });

    for (final reason in ['folder_shared', 'folder_unknown', 'access']) {
      test('a_${reason}_hold_is_lifted_by_a_good_check', () async {
        await queue.holdBatch('b1', reason: reason, now: t0);

        final outcome = await landing.prepare('b1');

        expect(outcome.isReady, isTrue);
        final b = (await queue.batch('b1'))!;
        expect(b.state, 'staged');
        expect(b.reason, isNull);
      });

      test('a_${reason}_hold_is_replaced_by_a_failed_check', () async {
        await queue.holdBatch('b1', reason: reason, now: t0);
        files.shares[files.root] = 1;

        final outcome = await landing.prepare('b1');

        expect(outcome.reason, 'folder_shared');
        expect((await queue.batch('b1'))!.reason, 'folder_shared');
      });
    }

    test('a_folder_hold_is_replaced_by_another_folder_hold', () async {
      files.shares[files.root] = 1;
      expect((await landing.prepare('b1')).reason, 'folder_shared');
      files.shares.clear();
      files.sharesForbidden.add(files.root);

      expect((await landing.prepare('b1')).reason, 'access');

      expect((await queue.batch('b1'))!.reason, 'access');
    });

    test('a_check_of_a_replaced_folder_is_not_applied', () async {
      final a = files.addFolder('Shared to Stube');
      await record(a);
      final release = files.gateChain(a);
      final stale = landing.prepare('b1');
      await files.chainEntered[a]!.future;
      files.shares['stube:files:folder:1'] = 1;
      final replacement = await landing.chooseNewFolder('b1');
      expect(replacement.reason, 'folder_shared');
      release.complete();

      final outcome = await stale;

      expect(outcome.isReady, isFalse);
      final recorded = (await queue.landingFolder('h1'))!;
      expect(recorded.folderId, 'stube:files:folder:1');
      expect(recorded.verifiedAt, isNull);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'held');
      expect(b.reason, 'folder_shared');
      expect(b.landingFolder, isNull);
    });

    test('a_replacement_does_not_inherit_the_old_verified_time', () async {
      final a = files.addFolder('Shared to Stube');
      await record(a);
      await landing.prepare('b1');
      expect((await queue.landingFolder('h1'))!.verifiedAt, isNotNull);

      await record(files.addFolder('Shared to Stube (2)'));

      final recorded = (await queue.landingFolder('h1'))!;
      expect(recorded.name, 'Shared to Stube');
      expect(recorded.verifiedAt, isNull);
    });
  });

  group('the queue guards the landing folder itself', () {
    test('using_an_unrecorded_folder_attaches_nothing', () async {
      await record('stube:files:folder:a');

      final applied = await queue.useLandingFolder(
        'b1',
        folderId: 'stube:files:folder:b',
        verifiedAt: now,
      );

      expect(applied, isFalse);
      expect((await queue.batch('b1'))!.landingFolder, isNull);
      expect((await queue.landingFolder('h1'))!.verifiedAt, isNull);
    });

    test('using_a_folder_with_none_recorded_attaches_nothing', () async {
      final applied = await queue.useLandingFolder(
        'b1',
        folderId: 'stube:files:folder:a',
        verifiedAt: now,
      );

      expect(applied, isFalse);
      expect((await queue.batch('b1'))!.landingFolder, isNull);
    });

    test('using_a_recorded_folder_stamps_and_attaches_it', () async {
      await record('stube:files:folder:a');

      final applied = await queue.useLandingFolder(
        'b1',
        folderId: 'stube:files:folder:a',
        verifiedAt: now,
      );

      expect(applied, isTrue);
      expect((await queue.batch('b1'))!.landingFolder, 'stube:files:folder:a');
      expect(
        (await queue.landingFolder('h1'))!.verifiedAt,
        now.millisecondsSinceEpoch,
      );
    });

    test('using_a_folder_never_lifts_a_hold_for_another_reason', () async {
      await record('stube:files:folder:a');
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final applied = await queue.useLandingFolder(
        'b1',
        folderId: 'stube:files:folder:a',
        verifiedAt: now,
      );

      expect(applied, isFalse);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'held');
      expect(b.reason, 'household_changed');
      expect(b.landingFolder, isNull);
      expect((await queue.landingFolder('h1'))!.verifiedAt, isNull);
    });

    test('holding_never_replaces_a_hold_for_another_reason', () async {
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final held = await queue.holdBatch('b1', reason: 'access', now: now);

      expect(held, isFalse);
      expect((await queue.batch('b1'))!.reason, 'household_changed');
    });

    test('holding_replaces_a_folder_hold_and_a_staged_batch', () async {
      expect(
        await queue.holdBatch('b1', reason: 'folder_shared', now: t0),
        isTrue,
      );
      expect(await queue.holdBatch('b1', reason: 'access', now: now), isTrue);

      final b = (await queue.batch('b1'))!;
      expect(b.reason, 'access');
      expect(b.attentionSince, t0.millisecondsSinceEpoch);
    });
  });

  group('the time it first needed attention', () {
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

    test('a_new_folder_under_a_shared_root_is_not_made', () async {
      files.shares[files.root] = 1;
      expect((await landing.prepare('b1')).reason, 'folder_shared');
      final created = files.created.length;

      final outcome = await landing.chooseNewFolder('b1');

      expect(outcome.reason, 'parent_shared');
      expect(files.created, hasLength(created), reason: 'no empty folder');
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

  group('a late failure for a replaced folder', () {
    // Each way a check fails, with the setup that makes folder [id] fail it.
    final failures = <String, void Function(FakeFiles, String)>{
      'folder_shared': (f, id) => f.shares[id] = 1,
      'folder_unknown': (f, id) => f.linksFail.add(id),
      'access': (f, id) => f.sharesForbidden.add(id),
    };

    for (final entry in failures.entries) {
      final reason = entry.key;

      test('a_late_${reason}_for_a_replaced_folder_changes_nothing', () async {
        final a = files.addFolder('Shared to Stube');
        await record(a);
        entry.value(files, a);
        final release = files.gateChain(a);
        final late = landing.prepare('b1');
        await files.chainEntered[a]!.future;
        final replacement = await landing.chooseNewFolder('b1');
        expect(replacement.isReady, isTrue);
        final verified = (await queue.landingFolder('h1'))!;
        release.complete();

        final outcome = await late;

        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'superseded');
        expect(outcome.importAnywayOffered, isFalse);
        final b = (await queue.batch('b1'))!;
        expect(b.state, 'staged');
        expect(b.reason, isNull);
        expect(b.attentionSince, isNull);
        expect(b.landingFolder, replacement.folderId);
        final recorded = (await queue.landingFolder('h1'))!;
        expect(recorded.folderId, replacement.folderId);
        expect(recorded.verifiedAt, verified.verifiedAt);
      });

      test(
        'a_late_${reason}_for_a_replaced_new_folder_changes_nothing',
        () async {
          // The first choice is still being checked when the person chooses again.
          entry.value(files, 'stube:files:folder:0');
          final release = files.gateChain('stube:files:folder:0');
          final late = landing.chooseNewFolder('b1');
          await files.chainEntered['stube:files:folder:0']!.future;
          final replacement = await landing.chooseNewFolder('b1');
          expect(replacement.isReady, isTrue);
          release.complete();

          final outcome = await late;

          expect(outcome.reason, 'superseded');
          expect(outcome.importAnywayOffered, isFalse);
          final b = (await queue.batch('b1'))!;
          expect(b.state, 'staged');
          expect(b.reason, isNull);
          expect(b.landingFolder, replacement.folderId);
        },
      );
    }

    test(
      'a_late_failure_while_the_replacement_is_still_checking_loses',
      () async {
        final a = files.addFolder('Shared to Stube');
        await record(a);
        files.shares[a] = 1;
        final releaseA = files.gateChain(a);
        final releaseB = files.gateChain('stube:files:folder:1');
        final late = landing.prepare('b1');
        await files.chainEntered[a]!.future;
        final replacement = landing.chooseNewFolder('b1');
        await files.chainEntered['stube:files:folder:1']!.future;

        releaseA.complete();
        final stale = await late;
        expect(stale.reason, 'superseded');
        expect((await queue.batch('b1'))!.state, 'staged');

        releaseB.complete();
        final fresh = await replacement;
        expect(fresh.isReady, isTrue);
        final b = (await queue.batch('b1'))!;
        expect(b.state, 'staged');
        expect(b.landingFolder, fresh.folderId);
      },
    );

    test(
      'an_ordinary_failure_still_holds_with_its_reason_and_first_time',
      () async {
        files.shares[files.root] = 1;
        var clock = now;
        landing = LandingFolders(queue: queue, files: files, now: () => clock);
        await landing.prepare('b1');
        final first = (await queue.batch('b1'))!.attentionSince;
        clock = now.add(const Duration(hours: 2));
        files.shares.clear();
        files.sharesForbidden.add(files.root);

        final outcome = await landing.prepare('b1');

        expect(outcome.reason, 'access');
        final b = (await queue.batch('b1'))!;
        expect(b.state, 'held');
        expect(b.reason, 'access');
        expect(b.attentionSince, first);
        expect(first, now.millisecondsSinceEpoch);
      },
    );

    test('a_failure_with_no_folder_yet_holds_when_none_is_recorded', () async {
      files.folderFails.add('unused');
      files.sharesForbidden.add(files.root);

      final outcome = await landing.prepare('b1');

      expect(outcome.reason, 'access');
      expect((await queue.batch('b1'))!.reason, 'access');
    });

    test(
      'a_failure_with_no_folder_is_superseded_by_a_folder_recorded_since',
      () async {
        // Nothing recorded when the check starts; another run records a folder
        // before this one reports that it could not create one.
        final gate = Completer<void>();
        final entered = Completer<void>();
        final gated = _GatedRoot(files, entered, gate);
        landing = LandingFolders(queue: queue, files: gated, now: () => now);
        final late = landing.prepare('b1');
        await entered.future;
        await record(files.addFolder('Shared to Stube'));
        gate.complete();

        final outcome = await late;

        expect(outcome.reason, 'superseded');
        expect((await queue.batch('b1'))!.state, 'staged');
      },
    );
  });

  group('the queue guards a hold for the checked folder', () {
    test('a_hold_for_the_recorded_folder_is_written', () async {
      await record('stube:files:folder:a');

      final held = await queue.holdForLandingFolder(
        'b1',
        checkedFolder: 'stube:files:folder:a',
        reason: 'folder_shared',
        now: now,
      );

      expect(held, isTrue);
      expect((await queue.batch('b1'))!.reason, 'folder_shared');
    });

    test('a_hold_for_a_folder_that_is_no_longer_recorded_is_refused', () async {
      await record('stube:files:folder:a');
      await record('stube:files:folder:b');

      final held = await queue.holdForLandingFolder(
        'b1',
        checkedFolder: 'stube:files:folder:a',
        reason: 'folder_shared',
        now: now,
      );

      expect(held, isFalse);
      final b = (await queue.batch('b1'))!;
      expect(b.state, 'staged');
      expect(b.reason, isNull);
    });

    test('a_hold_without_a_folder_is_refused_once_one_is_recorded', () async {
      await record('stube:files:folder:a');

      final held = await queue.holdForLandingFolder(
        'b1',
        checkedFolder: null,
        reason: 'folder_unknown',
        now: now,
      );

      expect(held, isFalse);
      expect((await queue.batch('b1'))!.state, 'staged');
    });

    test('a_hold_without_a_folder_is_written_while_none_is_recorded', () async {
      final held = await queue.holdForLandingFolder(
        'b1',
        checkedFolder: null,
        reason: 'folder_unknown',
        now: now,
      );

      expect(held, isTrue);
    });

    test('a_hold_for_the_folder_never_replaces_another_reasons_hold', () async {
      await record('stube:files:folder:a');
      await queue.holdBatch('b1', reason: 'household_changed', now: t0);

      final held = await queue.holdForLandingFolder(
        'b1',
        checkedFolder: 'stube:files:folder:a',
        reason: 'access',
        now: now,
      );

      expect(held, isFalse);
      expect((await queue.batch('b1'))!.reason, 'household_changed');
    });
  });
}

/// Reads of the home root wait until released; everything else is [_inner].
final class _GatedRoot implements LandingFiles {
  _GatedRoot(this._inner, this._entered, this._gate);

  final FakeFiles _inner;
  final Completer<void> _entered;
  final Completer<void> _gate;

  @override
  Future<String> homeRoot() async {
    _entered.complete();
    await _gate.future;
    throw const RemoteFailure();
  }

  @override
  Future<String> createFolder(NewFolderRequest request) =>
      _inner.createFolder(request);

  @override
  Future<LandingFolderInfo?> folder(String id) => _inner.folder(id);

  @override
  Future<List<String>> chain(String id) => _inner.chain(id);

  @override
  Future<int> shareCount(String folderId) => _inner.shareCount(folderId);

  @override
  Future<int> linkCount(String folderId) => _inner.linkCount(folderId);

  @override
  Future<List<String>> audience(String folderId) => _inner.audience(folderId);
}

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';

import 'link_support.dart';
import 'network_support.dart';
import 'support.dart';

// A folder this run has just created is recorded only while nothing it was
// made under has changed: the batch, the session and network, and the folder
// recorded before. A late answer never recreates a record that was cleared nor
// overwrites a newer verified folder.
void main() {
  late World w;

  setUp(() async {
    w = await World.open();
    // The name is free, so the first create is the one that succeeds.
    w.landingFiles.trash(FakeFilesLinks.landing);
    await w.queue.createBatch(
      id: 'b1',
      owner: ada,
      householdId: 'h1',
      createdAt: t0,
    );
  });
  tearDown(() => w.queue.close());

  Future<Map<String, Object?>> rawBatch() async =>
      (await w.queue.database
              .customSelect("SELECT * FROM import_batch WHERE id = 'b1'")
              .getSingle())
          .data;

  // Holds the answer of the create while [during] runs, and counts the calls
  // made before and after.
  Future<(LandingOutcome, int, int)> prepareWhile(
    Future<void> Function() during,
  ) async {
    var atAnswer = 0;
    w.landingFiles.afterCall = (c) async {
      if (c != 'createFolder') return;
      w.landingFiles.afterCall = null;
      atAnswer = w.landingFiles.calls;
      await during();
    };
    final out = await w.landing.prepare('b1');
    return (out, atAnswer, w.landingFiles.calls);
  }

  group(
    'the session or the network changed while the create was in flight',
    () {
      for (final (name, conditions, reason) in [
        (
          'another_account',
          const SendConditions(network: wifi, session: grace, household: 'h1'),
          'account_mismatch',
        ),
        (
          'another_household',
          const SendConditions(network: wifi, session: ada, household: 'h2'),
          'household_mismatch',
        ),
        (
          'mobile_data',
          const SendConditions(
            network: cellular,
            session: ada,
            household: 'h1',
          ),
          'waiting_for_wifi',
        ),
        (
          'signed_out',
          const SendConditions(network: wifi, session: null, household: null),
          'account_mismatch',
        ),
      ]) {
        test('${name}_records_nothing_and_asks_for_nothing_more', () async {
          final (out, atAnswer, after) = await prepareWhile(
            () async => w.now = conditions,
          );

          expect(out.isReady, isFalse);
          expect(out.reason, reason);
          expect(after, atAnswer, reason: 'no request after the answer');
          expect(await w.queue.landingFolder('h1'), isNull);
          final batch = await rawBatch();
          expect(batch['state'], isNot('held'));
          expect(batch['landing_folder'], isNull);
        });
      }

      test('an_unreadable_conditions_reader_records_nothing', () async {
        final (out, atAnswer, after) = await prepareWhile(
          () async => w.state.reader = () => throw StateError('gone'),
        );

        expect(out.reason, 'conditions_unavailable');
        expect(after, atAnswer);
        expect(await w.queue.landingFolder('h1'), isNull);
      });
    },
  );

  group('the batch changed while the create was in flight', () {
    test('a_deleted_batch_leaves_no_record', () async {
      final (out, atAnswer, after) = await prepareWhile(() async {
        await w.queue.database.customStatement('DELETE FROM import_batch');
      });

      expect(out.reason, 'batch_unknown');
      expect(after, atAnswer);
      expect(await w.queue.landingFolder('h1'), isNull);
    });

    test('a_cancelled_batch_leaves_no_record', () async {
      final (out, atAnswer, after) = await prepareWhile(() async {
        await w.queue.database.customStatement(
          "UPDATE import_batch SET state = 'cancelled'",
        );
      });

      expect(out.reason, 'cancelled');
      expect(after, atAnswer);
      expect(await w.queue.landingFolder('h1'), isNull);
    });
  });

  group('another folder was recorded while the create was in flight', () {
    const folderB = 'stube:files:folder:verified-b';

    Future<void> recordVerifiedB() async {
      await w.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: folderB,
        name: 'Shared to Stube (B)',
        now: t0,
      );
      await w.queue.useLandingFolder(
        'b1',
        folderId: folderB,
        verifiedAt: t0.add(const Duration(minutes: 1)),
      );
    }

    test('with_no_folder_before_the_newer_one_is_kept', () async {
      final (out, atAnswer, after) = await prepareWhile(recordVerifiedB);

      expect(out.isReady, isFalse);
      expect(out.isSuperseded, isTrue);
      expect(after, atAnswer, reason: 'A is neither read nor checked');
      final kept = await w.queue.landingFolder('h1');
      expect(kept!.folderId, folderB);
      expect(kept.verifiedAt, isNotNull, reason: 'B is still verified');
      expect((await rawBatch())['landing_folder'], folderB);
      expect((await rawBatch())['state'], isNot('held'));
    });

    test('with_an_older_folder_before_the_newer_one_is_kept', () async {
      const folderX = 'stube:files:folder:old-x';
      await w.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: folderX,
        name: 'Shared to Stube',
        now: t0,
      );
      // X is gone from Files, so the run creates a fresh folder A.
      final (out, atAnswer, after) = await prepareWhile(recordVerifiedB);

      expect(out.isSuperseded, isTrue);
      expect(after, atAnswer);
      expect((await w.queue.landingFolder('h1'))!.folderId, folderB);
    });

    test('a_record_cleared_meanwhile_is_not_recreated', () async {
      const folderX = 'stube:files:folder:old-x';
      await w.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: folderX,
        name: 'Shared to Stube',
        now: t0,
      );
      final (out, atAnswer, after) = await prepareWhile(
        () => w.queue.database.customStatement('DELETE FROM landing_folder'),
      );

      expect(out.isSuperseded, isTrue);
      expect(after, atAnswer);
      expect(await w.queue.landingFolder('h1'), isNull);
    });
  });

  group('nothing changed', () {
    test('a_new_folder_is_recorded_when_there_was_none', () async {
      final (out, atAnswer, after) = await prepareWhile(() async {});

      expect(out.isReady, isTrue);
      expect(after, greaterThan(atAnswer), reason: 'the check went on');
      final recorded = await w.queue.landingFolder('h1');
      expect(recorded!.folderId, out.folderId);
      expect(recorded.verifiedAt, isNotNull);
    });

    test('a_new_folder_replaces_the_recorded_one_that_is_gone', () async {
      const folderX = 'stube:files:folder:old-x';
      await w.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: folderX,
        name: 'Shared to Stube',
        now: t0,
      );

      final out = await w.landing.prepare('b1');

      expect(out.isReady, isTrue);
      expect(out.folderId, isNot(folderX));
      expect((await w.queue.landingFolder('h1'))!.folderId, out.folderId);
    });
  });
}

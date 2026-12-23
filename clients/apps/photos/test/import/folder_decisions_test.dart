// What the person can do with a share held because its landing folder is shared (design A26):
// Import anyway acknowledges exactly what the check found, and a new private folder replaces the
// shared one. Real queue, engine and staging; synthetic servers.

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_folder_decision.dart';
import 'package:photos/import/import_progress_row.dart';

import 'foreground_support.dart';

void main() {
  late Directory dir;
  late File file;
  late Harness h;

  Future<Harness> boot({Harness? restartOf}) => Harness.open(
    executor: NativeDatabase(file),
    restartOf: restartOf,
    watchEvery: const Duration(hours: 1),
  );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-folder-decisions-');
    file = File('${dir.path}/queue.db');
    h = await boot();
  });
  tearDown(() async {
    h.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  ImportFolderSource source(Harness x) =>
      ImportRowSource.of(x.engine) as ImportFolderSource;

  // A share of one file whose landing folder is shared with one person: held for the person.
  Future<String> heldShare(Harness x) async {
    x.bridge.items = 1;
    x.bridge.declared[0] = 40;
    x.rig.landingFiles.shares['stube:files:folder:0'] = 1;
    await x.engine.submit(await x.stage());
    await x.engine.whenIdle();
    expect(x.engine.current('b1')!.pausedFor, 'folder_shared');
    return 'stube:files:folder:0';
  }

  // Import anyway for what the row last showed.
  Future<FolderAnswer> anyway(Harness x) async {
    final hold = (await source(x).folderHold('b1'))!;
    return source(x).importAnyway('b1', hold.seen!);
  }

  test('the_hold_offers_import_anyway_for_a_shared_folder', () async {
    await heldShare(h);

    final hold = await source(h).folderHold('b1');

    expect(hold?.importAnyway, isTrue);
    expect(hold?.seen, isNotNull);
  });

  test('the_hold_names_the_recorded_folder', () async {
    await heldShare(h);

    final hold = await source(h).folderHold('b1');

    expect(hold?.name, (await h.rig.queue.landingFolder('h1'))!.name);
    expect(hold?.name, isNotEmpty);
  });

  test('import_anyway_lets_the_share_go_on_into_that_folder', () async {
    final folder = await heldShare(h);
    final created = h.rig.landingFiles.created.length;

    expect(await anyway(h), FolderAnswer.done);
    await h.engine.whenIdle();

    expect(h.engine.current('b1')!.phase, ImportPhase.done);
    expect((await h.rig.queue.landingFolder('h1'))!.folderId, folder);
    expect((await h.rig.queue.landingFolder('h1'))!.audienceAck, isNotNull);
    expect(
      h.rig.landingFiles.created,
      hasLength(created),
      reason: 'no new folder',
    );
  });

  test(
    'import_anyway_asks_again_when_the_folder_is_shared_with_more_people',
    () async {
      final folder = await heldShare(h);
      h.rig.landingFiles.shares[folder] = 2;

      expect(await anyway(h), FolderAnswer.changed);
      await h.engine.whenIdle();

      expect(h.engine.current('b1')!.phase, ImportPhase.paused);
      expect(h.engine.current('b1')!.pausedFor, 'folder_shared');
      expect((await h.rig.queue.landingFolder('h1'))!.audienceAck, isNull);
      expect(h.server.seen, isEmpty, reason: 'nothing was sent');
      expect((await source(h).folderHold('b1'))?.importAnyway, isTrue);
    },
  );

  test(
    'a_new_private_folder_replaces_the_shared_one_and_the_share_goes_on',
    () async {
      final shared = await heldShare(h);
      final created = h.rig.landingFiles.created.length;

      expect(await source(h).chooseNewFolder('b1'), FolderAnswer.done);
      await h.engine.whenIdle();

      final recorded = (await h.rig.queue.landingFolder('h1'))!;
      expect(recorded.folderId, isNot(shared));
      expect(recorded.name, startsWith('Shared to Stube ('));
      expect(h.rig.landingFiles.created.length, greaterThan(created));
      expect(h.engine.current('b1')!.phase, ImportPhase.done);
    },
  );

  test('a_restart_finds_the_held_share_with_its_folder_decisions', () async {
    await heldShare(h);
    await h.crash();

    final b = await boot(restartOf: h);
    addTearDown(b.rig.dispose);
    await b.engine.resumePending();
    await b.engine.whenIdle();

    expect(b.engine.current('b1')?.phase, ImportPhase.paused);
    expect((await source(b).folderHold('b1'))?.importAnyway, isTrue);
    expect(await anyway(b), FolderAnswer.done);
    await b.engine.whenIdle();
    expect(b.engine.current('b1')!.phase, ImportPhase.done);
  });

  test('a_share_that_is_not_held_for_its_folder_has_no_folder_hold', () async {
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();

    expect(await source(h).folderHold('b1'), isNull);
    expect(await source(h).importAnyway('b1', 'x'), FolderAnswer.notNow);
  });

  // The server cannot be asked about the folder's parents.
  void offline(Harness x) =>
      x.rig.landingFiles.linksFail.add(x.rig.landingFiles.root);

  test('import_anyway_without_a_connection_waits_and_says_why', () async {
    await heldShare(h);
    final hold = (await source(h).folderHold('b1'))!;
    offline(h);

    final answer = await source(h).importAnyway('b1', hold.seen!);

    expect(answer, FolderAnswer.couldNotCheck);
    final run = h.engine.current('b1')!;
    expect(run.phase, ImportPhase.paused);
    expect(run.pausedFor, 'folder_unknown', reason: 'what the hold is now');
    expect(
      run.goesOnByItself,
      isTrue,
      reason: 'the retry that reason promises',
    );
    expect((await h.rig.queue.landingFolder('h1'))!.audienceAck, isNull);
  });

  test('a_new_folder_without_a_connection_waits_and_says_why', () async {
    await heldShare(h);
    offline(h);

    final answer = await source(h).chooseNewFolder('b1');

    expect(answer, FolderAnswer.couldNotCheck);
    final run = h.engine.current('b1')!;
    expect(run.pausedFor, 'folder_unknown');
    expect(run.goesOnByItself, isTrue);
  });

  test('import_anyway_for_a_folder_that_cannot_be_read_says_access', () async {
    await heldShare(h);
    final hold = (await source(h).folderHold('b1'))!;
    h.rig.landingFiles.sharesForbidden.add(h.rig.landingFiles.root);

    final answer = await source(h).importAnyway('b1', hold.seen!);

    expect(answer, FolderAnswer.couldNotCheck);
    expect(h.engine.current('b1')!.pausedFor, 'access');
  });

  test(
    'a_restart_takes_up_a_share_held_for_a_folder_it_could_not_check',
    () async {
      h.bridge.items = 1;
      h.bridge.declared[0] = 40;
      offline(h);
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.engine.current('b1')!.pausedFor, 'folder_unknown');
      await h.crash();

      final b = await boot(restartOf: h);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      final run = b.engine.current('b1');
      expect(run?.phase, ImportPhase.paused);
      expect(run?.pausedFor, 'folder_unknown');
      expect(run?.goesOnByItself, isTrue, reason: 'it tries again by itself');
    },
  );

  test(
    'a_restart_takes_up_a_share_held_for_a_folder_it_may_not_read',
    () async {
      h.bridge.items = 1;
      h.bridge.declared[0] = 40;
      h.rig.landingFiles.sharesForbidden.add(h.rig.landingFiles.root);
      await h.engine.submit(await h.stage());
      await h.engine.whenIdle();
      expect(h.engine.current('b1')!.pausedFor, 'access');
      await h.crash();

      final b = await boot(restartOf: h);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(b.engine.current('b1')?.pausedFor, 'access');
    },
  );

  test('import_anyway_refuses_what_another_check_replaced', () async {
    final folder = await heldShare(h);
    final shown = (await source(h).folderHold('b1'))!.seen!;
    // Folder shared with more people; another check (a second share's) records that.
    h.rig.landingFiles.shares[folder] = 2;
    await h.rig.landing.prepare('b1');
    h.rig.landingFiles.shares[folder] = 1;

    final answer = await source(h).importAnyway('b1', shown);

    expect(answer, FolderAnswer.changed);
    expect((await h.rig.queue.landingFolder('h1'))!.audienceAck, isNull);
    expect(h.engine.current('b1')!.phase, ImportPhase.paused);
    expect((await source(h).folderHold('b1'))!.seen, isNot(shown));
  });

  test('a_new_folder_under_a_shared_home_is_not_made', () async {
    await heldShare(h);
    h.rig.landingFiles.shares[h.rig.landingFiles.root] = 1;
    final created = h.rig.landingFiles.created.length;

    final answer = await source(h).chooseNewFolder('b1');

    expect(answer, FolderAnswer.parentShared);
    expect(h.rig.landingFiles.created, hasLength(created));
    expect(h.engine.current('b1')!.pausedFor, 'folder_shared');
  });

  test('a_refused_new_folder_leaves_the_decisions_in_place', () async {
    final folder = await heldShare(h);
    final before = (await source(h).folderHold('b1'))!;
    h.rig.landingFiles.shares[h.rig.landingFiles.root] = 1;

    expect(await source(h).chooseNewFolder('b1'), FolderAnswer.parentShared);

    final batch = (await h.rig.queue.batch('b1'))!;
    expect(batch.state, 'held');
    expect(batch.reason, 'folder_shared', reason: 'not the refusal');
    final after = await source(h).folderHold('b1');
    expect(after?.importAnyway, isTrue, reason: 'both buttons stay');
    expect(after?.seen, before.seen);
    // The root is private again: a new folder works, and so did Import anyway before.
    h.rig.landingFiles.shares[h.rig.landingFiles.root] = 0;
    expect(await source(h).chooseNewFolder('b1'), FolderAnswer.done);
    await h.engine.whenIdle();
    expect(h.engine.current('b1')!.phase, ImportPhase.done);
    expect((await h.rig.queue.landingFolder('h1'))!.folderId, isNot(folder));
  });

  test(
    'a_refused_new_folder_still_allows_import_anyway_after_a_restart',
    () async {
      await heldShare(h);
      h.rig.landingFiles.shares[h.rig.landingFiles.root] = 1;
      await source(h).chooseNewFolder('b1');
      h.rig.landingFiles.shares[h.rig.landingFiles.root] = 0;
      await h.crash();

      final b = await boot(restartOf: h);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(b.engine.current('b1')?.pausedFor, 'folder_shared');
      expect(await anyway(b), FolderAnswer.done);
      await b.engine.whenIdle();
      expect(b.engine.current('b1')!.phase, ImportPhase.done);
    },
  );

  group('a hold of the folder that is not true any more', () {
    // The share's one file also waits for storage the person has to free, so every open file
    // waits for the person and a Resume would find no file to run.
    Future<void> storageWait(Harness x) => x.rig.queue.database.customStatement(
      "UPDATE import_item SET state = 'uploading', "
      "reason = 'insufficient_storage:household'",
    );

    test(
      'can_be_checked_again_with_resume_when_the_folder_is_private',
      () async {
        await heldShare(h);
        await storageWait(h);
        await h.crash();
        final b = await boot(restartOf: h);
        addTearDown(b.rig.dispose);
        await b.engine.resumePending();
        await b.engine.whenIdle();
        b.rig.landingFiles.shares.clear();

        expect(b.engine.canResume('b1'), isTrue);
        await b.engine.resume('b1');
        await b.engine.whenIdle();

        final batch = (await b.rig.queue.batch('b1'))!;
        expect(batch.state, isNot('held'));
        expect(await source(b).folderHold('b1'), isNull);
      },
    );

    test('stays_held_when_the_folder_is_still_shared', () async {
      await heldShare(h);
      await storageWait(h);
      await h.crash();
      final b = await boot(restartOf: h);
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      await b.engine.resume('b1');
      await b.engine.whenIdle();

      expect((await b.rig.queue.batch('b1'))!.state, 'held');
      expect((await source(b).folderHold('b1'))?.importAnyway, isTrue);
    });
  });
}

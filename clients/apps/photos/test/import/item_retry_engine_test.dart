// What a retry or a discard of one file does in the engine (design A24, review corrections): each
// case goes through the real planner, uploader and linker against synthetic servers that behave as
// the real ones do, a 404 replayed for the same key included.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'real_upload_support.dart' show Seen;

void main() {
  late Harness h;

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 3;
    for (var i = 0; i < 3; i++) {
      h.bridge.declared[i] = 40 + i;
    }
  });
  tearDown(() => h.dispose());

  bool uploadCreation(Seen r) =>
      r.method == 'POST' && r.path == '/api/v1/uploads';

  Future<void> run() async {
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
  }

  // The engine takes a step that came back (a lost blob) up again on its own watch: wait until
  // every file rests where the test expects it.
  Future<void> settle(String state, [String? reason]) async {
    for (var i = 0; i < 40; i++) {
      final items = await h.rig.queue.items('b1');
      if (items.every(
        (x) => x.state == state && (reason == null || x.reason == reason),
      )) {
        return;
      }
      // The person's Resume is a pass over what came back.
      await h.engine.resume('b1');
      await h.engine.whenIdle();
    }
    final now = await h.rig.queue.items('b1');
    throw StateError(
      'the files never all came to $state: ${[for (final x in now) '${x.state}/${x.reason}']}',
    );
  }

  test(
    'a_lost_blob_is_created_under_a_new_key_when_the_person_retries',
    () async {
      h.loseClaims = true;
      await run();
      await settle('held', 'blob_missing');

      h.loseClaims = false;
      expect(await h.engine.retryAll('b1'), 3);
      await h.engine.whenIdle();

      await settle('done');
      final keys = h.rig.files.sent.map((s) => s.key).toList();
      expect(
        keys.toSet(),
        hasLength(keys.length),
        reason:
            'a 404 is a definite answer: the next create is another request',
      );
    },
  );

  test('an_upload_the_app_could_not_confirm_is_retried_as_an_upload', () async {
    h.server.failWith = (r) => uploadCreation(r) ? 400 : null;
    await run();
    final held = await h.rig.queue.items('b1');
    expect(
      held.map((i) => [i.state, i.reason]),
      everyElement(['held', 'unconfirmed']),
    );
    expect(
      h.rig.files.sent,
      isEmpty,
      reason: 'nothing was uploaded, nothing was created',
    );

    h.server.failWith = null;
    expect(await h.engine.retryAll('b1'), 3);
    await h.engine.whenIdle();

    await settle('done');
    expect(
      h.rig.files.sent,
      hasLength(3),
      reason: 'one create each, none before the bytes were up',
    );
  });

  test('a_hold_on_the_library_lookup_is_retried_from_the_plan', () async {
    h.rig.plannerServer.lookupForbidden = true;
    await run();
    expect(
      (await h.rig.queue.items('b1')).map((i) => i.reason),
      everyElement('access'),
    );
    expect(h.server.uploadCount, 0);

    // The library has the first file by now.
    h.rig.plannerServer.lookupForbidden = false;
    h.rig.plannerServer.library[blake3Of(shared(40))] = 'asset-40';
    expect(await h.engine.retryAll('b1'), 3);
    await h.engine.whenIdle();

    final items = await h.rig.queue.items('b1');
    expect(items[0].assetId, 'asset-40');
    expect(
      items[0].fileId,
      isNull,
      reason: 'the library had it: no second Files entry',
    );
    expect(h.server.uploadCount, 2);
    expect(h.rig.files.sent, hasLength(2));
  });

  test('discarding_a_file_gives_its_twin_back_to_the_share', () async {
    h.bridge.declared[1] = 40;
    h.server.failWith = (r) => uploadCreation(r) ? 400 : null;
    await run();
    final items = await h.rig.queue.items('b1');
    expect(items[0].state, 'held');
    expect([items[1].state, items[1].reason], ['skipped', 'duplicate']);
    h.server.failWith = null;

    expect(await h.engine.discardItem('b1', items[0].id), isTrue);
    await h.engine.whenIdle();

    final after = {for (final i in await h.rig.queue.items('b1')) i.id: i};
    expect(after[items[0].id]!.reason, 'discarded');
    expect(
      after[items[1].id]!.state,
      'done',
      reason: 'the same bytes go in once, as the twin',
    );
    expect(
      File('${h.rig.area.accountDirectory.path}/b1/${items[1].stagedName}')
          .existsSync(),
      isTrue,
      reason: 'the share is not over: item 3 still waits',
    );
  });

  test('resume_is_offered_only_where_it_can_do_something', () async {
    h.server.failWith = (r) => uploadCreation(r) ? 400 : null;
    await run();
    final source = ImportRowSource.of(h.engine);
    expect(h.engine.current('b1')!.phase, ImportPhase.paused);
    expect(
      source.canResume('b1'),
      isFalse,
      reason: 'every open file waits for the person, and has its own buttons',
    );
  });

  test(
    'resume_is_back_once_a_retry_ran_into_a_landing_folder_that_stops_it',
    () async {
      h.server.failWith = (r) => uploadCreation(r) ? 400 : null;
      await run();
      expect(ImportRowSource.of(h.engine).canResume('b1'), isFalse);

      h.server.failWith = null;
      h.rig.landingFiles.shares['stube:files:folder:0'] = 1;
      expect(await h.engine.retryAll('b1'), 3);
      await h.engine.whenIdle();

      expect(h.engine.current('b1')!.phase, ImportPhase.paused);
      expect(h.engine.current('b1')!.pausedFor, 'folder_shared');
      expect(
        ImportRowSource.of(h.engine).canResume('b1'),
        isTrue,
        reason: 'the files wait for the folder now, not for the person',
      );
    },
  );

  test('retry_after_a_refused_create_uses_a_new_key', () async {
    h.rig.files.forbidCreates = true;
    await run();
    await settle('held', 'access');

    h.rig.files.forbidCreates = false;
    expect(await h.engine.retryAll('b1'), 3);
    await settle('done');
    final keys = h.rig.files.sent.map((s) => s.key).toList();
    expect(keys.toSet(), hasLength(keys.length));
  });

  test('resume_is_offered_while_a_file_waits_for_a_sign_in', () async {
    h.server.failWith = (r) => uploadCreation(r) ? 401 : null;
    await run();

    expect(h.engine.current('b1')!.phase, ImportPhase.paused);
    expect(ImportRowSource.of(h.engine).canResume('b1'), isTrue);
  });
}

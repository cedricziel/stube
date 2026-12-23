import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/import_queue.dart';
import 'package:stube_core/upload.dart';

import 'album_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeAlbums server;
  late AlbumAdder adder;
  final start = DateTime.utc(2026, 4, 1, 12);
  var clock = start;
  final fileHash = blake3Of(bytesOf(90));
  const asset = 'stube:photos:asset:a1';

  AlbumAdder adderOn(ImportQueue q) => AlbumAdder(
    queue: q,
    library: server,
    albums: server,
    now: () => clock,
    jitter: () => 1,
  );

  // A linked item of a batch with an album, waiting for its asset.
  Future<void> linked(ImportQueue q) async {
    await batch(q);
    await q.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');
    await q.acknowledgeAudience(
      'b1',
      albumId: 'album-1',
      role: 'owner',
      shared: false,
      now: t0,
    );
    await q.addItem(
      id: 'i1',
      batchId: 'b1',
      part: 'single',
      stagedName: 'i1.bin',
      displayName: 'IMG_1.jpg',
      mediaType: 'image/jpeg',
      size: 64,
    );
    await q.recordHash('i1', blake3: fileHash, size: 64);
    await q.decide(
      'i1',
      ifCreateKey: (await q.item('i1'))!.createKey,
      state: 'linking',
    );
    await q.recordLinked(
      'i1',
      identity: await q.identity('i1'),
      fileId: 'stube:files:file:i1',
    );
  }

  Future<ImportItemRow> row([ImportQueue? q]) async =>
      (await (q ?? queue).item('i1'))!;

  void later(Duration d) => clock = clock.add(d);

  UploadServerFailure problem(
    int status,
    String type, {
    Duration? retryAfter,
  }) => UploadServerFailure(
    status: status,
    problemType: '$problemPrefix$type',
    retryAfter: retryAfter,
  );

  setUp(() async {
    clock = start;
    queue = await openQueue();
    server = FakeAlbums();
    adder = adderOn(queue);
    await linked(queue);
  });
  tearDown(() => queue.close());

  // The first step claims the item and starts the wait; the next one is due.
  Future<void> begin() async {
    expect((await adder.step('i1')).result, AlbumResult.waiting);
  }

  Future<void> settle() async {
    await begin();
    later(const Duration(seconds: 2));
  }

  group('the 24 hours are a deadline, not a check after a look', () {
    test('a_failing_lookup_cannot_wait_forever', () async {
      server.lookupFails = true;
      expect((await adder.step('i1')).result, AlbumResult.retryLater);
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      expect((await adder.step('i1')).result, AlbumResult.retryLater);

      later(AlbumAdder.assetGiveUp);
      final asked = server.lookups;
      final out = await adder.step('i1');

      expect(out.result, AlbumResult.gaveUp);
      expect(server.lookups, asked, reason: 'nothing is asked past the end');
      final r = await row();
      expect((r.state, r.reason), ('done', 'not_added_to_album'));
      expect(r.albumAdded, isFalse);
    });

    test('a_failure_that_returns_after_the_deadline_ends_the_wait', () async {
      await begin();
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      server.lookupFails = true;
      server.afterLookup = () async {
        server.afterLookup = null;
        later(const Duration(seconds: 2));
      };

      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.gaveUp);
      expect((await row()).state, 'done');
    });

    test('an_asset_that_appears_after_the_deadline_is_not_added', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp + const Duration(seconds: 1));

      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.gaveUp);
      expect(server.lookups, 1, reason: 'only the first look');
      expect(server.adds, isEmpty);
      final r = await row();
      expect((r.state, r.albumAdded), ('done', false));
      expect(r.assetId, isNull);
    });

    test('a_lookup_that_returns_after_the_deadline_adds_nothing', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      server.afterLookup = () async {
        server.afterLookup = null;
        later(const Duration(seconds: 2));
      };

      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.gaveUp);
      expect(server.adds, isEmpty);
      expect((await row()).assetId, isNull);
    });

    test('the_exact_boundary_has_ended_and_a_second_before_has_not', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      expect((await adder.step('i1', wake: true)).result, AlbumResult.added);

      // A second item at the exact boundary.
      await queue.close();
      queue = await openQueue();
      clock = start;
      server = FakeAlbums();
      adder = adderOn(queue);
      await linked(queue);
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp);

      expect((await adder.step('i1', wake: true)).result, AlbumResult.gaveUp);
      expect(server.adds, isEmpty);
    });

    test('a_restart_in_the_middle_of_the_wait_keeps_the_clock', () async {
      final dir = Directory.systemTemp.createTempSync('album-wait-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      await queue.close();
      var q = await openQueue(executor: NativeDatabase(file));
      clock = start;
      adder = adderOn(q);
      await linked(q);
      expect((await adder.step('i1')).result, AlbumResult.waiting);
      await q.close();

      // 23 h 59 min later the app opens: the wait began at the first look.
      later(const Duration(hours: 23, minutes: 59));
      q = await openQueue(executor: NativeDatabase(file));
      adder = adderOn(q);
      server.library[fileHash] = asset;
      expect((await adder.step('i1', wake: true)).result, AlbumResult.added);
      await q.close();

      // And a restart that finds the deadline passed ends it.
      final other = File('${dir.path}/other.db');
      clock = start;
      server.library.clear();
      q = await openQueue(executor: NativeDatabase(other));
      adder = adderOn(q);
      server.adds.clear();
      await linked(q);
      expect((await adder.step('i1')).result, AlbumResult.waiting);
      await q.close();
      later(const Duration(hours: 24, minutes: 1));
      q = await openQueue(executor: NativeDatabase(other));
      addTearDown(q.close);
      adder = adderOn(q);

      expect((await adder.step('i1', wake: true)).result, AlbumResult.gaveUp);
      expect(server.adds, isEmpty);
    });

    test('an_album_list_that_keeps_failing_does_not_outlive_it', () async {
      await settle();
      server.library[fileHash] = asset;
      server.listFails = true;
      expect((await adder.step('i1')).result, AlbumResult.retryLater);
      expect((await row()).state, 'adding_to_album');

      later(AlbumAdder.assetGiveUp);
      final out = await adder.step('i1');

      expect(out.result, AlbumResult.gaveUp);
      expect(server.adds, isEmpty);
    });

    // A clock that stands still until it is told to jump to [at] on its
    // [n]th reading after being armed.
    AlbumAdder adderWithJump(DateTime Function() armedJump) => AlbumAdder(
      queue: queue,
      library: server,
      albums: server,
      now: armedJump,
      jitter: () => 1,
    );

    test(
      'the_awaits_before_the_post_cannot_carry_it_past_the_deadline',
      () async {
        await begin();
        server.library[fileHash] = asset;
        later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
        var readings = -1;
        final jumped = adderWithJump(() {
          if (readings < 0) return clock;
          readings++;
          // The lookup's own check is the first reading; the claim after the
          // asset was recorded is the second: the time is up from there.
          return readings >= 2
              ? start.add(AlbumAdder.assetGiveUp + const Duration(seconds: 7))
              : clock;
        });
        server.afterLookup = () async {
          server.afterLookup = null;
          readings = 0;
        };

        final out = await jumped.step('i1', wake: true);

        expect(out.result, AlbumResult.gaveUp);
        expect(server.adds, isEmpty, reason: 'zero POST');
        final r = await row();
        expect(
          (r.state, r.reason, r.albumAdded),
          ('done', 'not_added_to_album', false),
        );
      },
    );

    test(
      'a_list_that_returns_at_the_deadline_is_not_followed_by_a_post',
      () async {
        await settle();
        server.library[fileHash] = asset;
        later(AlbumAdder.assetGiveUp - const Duration(seconds: 3));
        server.afterList = () async {
          server.afterList = null;
          later(const Duration(seconds: 3));
        };

        final out = await adder.step('i1', wake: true);

        expect(out.result, AlbumResult.gaveUp);
        expect(server.adds, isEmpty, reason: 'zero POST');
        final r = await row();
        expect(
          (r.state, r.reason, r.albumAdded),
          ('done', 'not_added_to_album', false),
        );
      },
    );

    test('a_list_that_returns_just_in_time_is_followed_by_the_post', () async {
      await settle();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 5));
      server.afterList = () async {
        server.afterList = null;
        later(const Duration(seconds: 2));
      };

      expect((await adder.step('i1', wake: true)).result, AlbumResult.added);
    });

    test('a_post_sent_in_time_is_recorded_when_its_answer_is_late', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      server.afterAdd = () async {
        server.afterAdd = null;
        later(const Duration(minutes: 5));
      };

      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.added);
      expect(server.adds, hasLength(1));
      final r = await row();
      expect((r.state, r.albumAdded), ('done', true));
      expect(server.members['album-1'], {asset});
    });

    test('a_post_at_the_exact_deadline_is_not_sent', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      var readings = -1;
      final jumped = adderWithJump(() {
        if (readings < 0) return clock;
        readings++;
        return readings >= 2 ? start.add(AlbumAdder.assetGiveUp) : clock;
      });
      server.afterLookup = () async {
        server.afterLookup = null;
        readings = 0;
      };

      expect((await jumped.step('i1', wake: true)).result, AlbumResult.gaveUp);
      expect(server.adds, isEmpty);
    });

    test('a_retrying_add_does_not_outlive_the_deadline', () async {
      await begin();
      server.library[fileHash] = asset;
      later(const Duration(hours: 23));
      server.script.add(
        AlbumAddRejected(
          problem(429, 'rate-limited', retryAfter: const Duration(hours: 2)),
        ),
      );
      expect(
        (await adder.step('i1', wake: true)).result,
        AlbumResult.retryLater,
      );
      expect((await row()).state, 'adding_to_album');

      later(const Duration(hours: 3));
      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.gaveUp);
      expect(server.adds, hasLength(1), reason: 'never sent past the end');
      expect((await row()).albumAdded, isFalse);
    });

    test('a_request_that_fails_after_the_deadline_ends_the_wait', () async {
      await begin();
      server.library[fileHash] = asset;
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
      server.script.add(
        const AlbumAddRejected(UploadFailed(UploadFailureKind.network)),
      );
      server.afterAdd = () async {
        server.afterAdd = null;
        later(const Duration(seconds: 2));
      };

      final out = await adder.step('i1', wake: true);

      expect(out.result, AlbumResult.gaveUp);
      expect((await row()).state, 'done');
    });

    test(
      'a_sign_in_wait_that_starts_after_the_deadline_ends_the_wait',
      () async {
        await begin();
        server.library[fileHash] = asset;
        later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));
        server.script.add(
          const AlbumAddRejected(
            UploadFailed(UploadFailureKind.signInRequired),
          ),
        );
        server.afterAdd = () async {
          server.afterAdd = null;
          later(const Duration(seconds: 2));
        };

        final out = await adder.step('i1', wake: true);

        expect(out.result, AlbumResult.gaveUp);
        expect((await row()).reason, 'not_added_to_album');
      },
    );
  });

  group('a parked item is not looked up by the loop that parked it', () {
    Future<void> park() async {
      await begin();
      later(AlbumAdder.foregroundWait);
      expect((await adder.step('i1')).result, AlbumResult.parked);
    }

    test('a_foreground_loop_ends_at_the_park', () async {
      var out = await adder.step('i1');
      var runs = 1;
      while (out.retryAt != null && runs < 200) {
        clock = out.retryAt!;
        later(const Duration(minutes: 1));
        out = await adder.step('i1');
        runs++;
      }
      expect(out.result, AlbumResult.parked);
      expect(runs, lessThan(200));
    });

    test('a_parked_item_gets_no_lookup_until_it_is_woken', () async {
      await park();
      final asked = server.lookups;
      final before = await row();
      server.library[fileHash] = asset;

      for (var i = 0; i < 10; i++) {
        later(const Duration(hours: 1));
        final out = await adder.step('i1');
        expect(out.result, AlbumResult.parked);
        expect(out.reason, 'asset_parked');
      }

      expect(server.lookups, asked);
      final after = await row();
      expect(
        (after.state, after.reason, after.attempts, after.nextAttemptAt),
        (before.state, before.reason, before.attempts, before.nextAttemptAt),
      );
      expect((await adder.step('i1', wake: true)).result, AlbumResult.added);
      expect(server.lookups, asked + 1);
    });

    test('a_wake_is_not_a_way_around_a_wait_with_a_time', () async {
      await begin();
      server.lookupFails = true;
      later(AlbumAdder.foregroundWait);
      final failed = await adder.step('i1', wake: true);
      expect(failed.result, AlbumResult.retryLater);
      final asked = server.lookups;

      final early = await adder.step('i1', wake: true);

      expect(early.result, AlbumResult.retryLater);
      expect(server.lookups, asked);
    });
  });

  group('what a 409 or a 422 on the add means', () {
    setUp(() async {
      await settle();
      server.library[fileHash] = asset;
    });

    test('album_limit_holds_as_album_full', () async {
      server.script.add(AlbumAddRejected(problem(409, 'photos:album-limit')));

      final out = await adder.step('i1');

      expect((out.result, out.reason), (AlbumResult.held, 'album_full'));
    });

    test('a_conflict_in_flight_retries_the_same_key_later', () async {
      final key = (await row()).addKey;
      server.script.add(AlbumAddRejected(problem(409, 'conflict')));

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'in_flight');
      expect(out.retryAt, isNotNull);
      var r = await row();
      expect((r.state, r.addKey), ('adding_to_album', key));
      expect(r.reason, 'in_flight');

      later(out.retryAt!.difference(clock) + const Duration(seconds: 1));
      expect((await adder.step('i1')).result, AlbumResult.added);
      expect(server.adds.map((a) => a.key).toSet(), {key});
      expect(server.members['album-1'], {asset});
      r = await row();
      expect((r.state, r.albumAdded), ('done', true));
    });

    test('an_unknown_conflict_is_not_taken_for_a_full_album', () async {
      server.script.add(AlbumAddRejected(problem(409, 'something-else')));

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'album_unconfirmed');
      expect(out.reason, isNot('album_full'));
    });

    test('a_reused_key_holds_without_touching_a_file_create', () async {
      final before = await row();
      server.script.add(
        AlbumAddRejected(problem(422, 'idempotency-key-reused')),
      );

      final out = await adder.step('i1');

      expect((out.result, out.reason), (AlbumResult.held, 'album_unconfirmed'));
      final after = await row();
      expect(after.addKey, before.addKey, reason: 'the key is not rotated');
      expect(after.createKey, before.createKey);
      expect(after.createKeyRename, isNull);
      expect((after.state, after.fileId), ('held', before.fileId));
      expect(server.adds, hasLength(1), reason: 'nothing is sent again');
      // The file step's retries do not reach it.
      expect(await queue.retryPart('i1', now: t0), isFalse);
      await expectLater(
        queue.retryUnconfirmed('i1'),
        throwsA(isA<ImportItemNotHeld>()),
      );
      final kept = await row();
      expect((kept.state, kept.createKey), ('held', before.createKey));
    });

    test('a_file_that_exists_is_never_created_again_by_a_retry', () async {
      // Even a hold that carries the file step's own reason.
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'unconfirmed'",
      );
      final before = await row();

      await expectLater(
        queue.retryUnconfirmed('i1'),
        throwsA(isA<ImportItemNotHeld>()),
      );
      expect(await queue.retryPart('i1', now: t0), isFalse);

      final after = await row();
      expect((after.state, after.createKey), (before.state, before.createKey));
    });

    test(
      'a_failure_the_file_step_would_call_unconfirmed_is_an_album_hold',
      () async {
        server.script.add(AlbumAddRejected(problem(418, 'teapot')));

        final out = await adder.step('i1');

        expect(
          (out.result, out.reason),
          (AlbumResult.held, 'album_unconfirmed'),
        );
      },
    );
  });

  group('an older answer never overwrites a newer run', () {
    // A second run, as another engine pass would be, on the same queue.
    late AlbumAdder other;
    setUp(() => other = adderOn(queue));

    Future<void> adding() async {
      await settle();
      server.library[fileHash] = asset;
      // The asset is recorded; the item waits to be added.
      final item = await row();
      await queue.recordAsset(
        'i1',
        identity: AlbumIdentity.of(item, await queue.batch('b1')),
        at: AlbumSnapshot.of(item),
        assetId: asset,
      );
    }

    test('an_older_miss_after_the_add_advanced_is_dropped', () async {
      await settle();
      server.afterLookup = () async {
        server.afterLookup = null;
        server.library[fileHash] = asset;
        server.script.add(
          AlbumAddRejected(
            problem(
              429,
              'rate-limited',
              retryAfter: const Duration(minutes: 5),
            ),
          ),
        );
        await other.step('i1');
      };

      final out = await adder.step('i1');

      expect(out.result, isNot(AlbumResult.waiting));
      final r = await row();
      expect(r.state, 'adding_to_album');
      expect(r.assetId, asset);
      expect(r.reason, 'rate_limited', reason: 'the newer wait stays');
      expect(r.nextAttemptAt, isNotNull);
      expect(r.attempts, 0, reason: 'a refusal for pace is no failed attempt');
    });

    test('an_older_miss_after_the_item_was_added_is_dropped', () async {
      await settle();
      server.afterLookup = () async {
        server.afterLookup = null;
        server.library[fileHash] = asset;
        await other.step('i1');
      };

      await adder.step('i1');

      final r = await row();
      expect((r.state, r.albumAdded), ('done', true));
      expect(r.reason, isNull);
    });

    test('an_older_error_after_a_retry_after_wait_keeps_the_wait', () async {
      await adding();
      server.script
        ..add(const AlbumAddRejected(UploadFailed(UploadFailureKind.network)))
        ..add(
          AlbumAddRejected(
            problem(429, 'rate-limited', retryAfter: const Duration(hours: 1)),
          ),
        );
      server.afterAdd = () async {
        server.afterAdd = null;
        await other.step('i1');
      };

      await adder.step('i1');

      final r = await row();
      expect(r.reason, 'rate_limited');
      expect(r.attempts, 0, reason: 'a refusal for pace is no failed attempt');
      expect(
        r.nextAttemptAt,
        clock.add(const Duration(hours: 1)).millisecondsSinceEpoch,
      );
    });

    test('an_older_error_after_a_sign_in_wait_keeps_it', () async {
      await adding();
      server.script
        ..add(const AlbumAddRejected(UploadFailed(UploadFailureKind.network)))
        ..add(
          const AlbumAddRejected(
            UploadFailed(UploadFailureKind.signInRequired),
          ),
        );
      server.afterAdd = () async {
        server.afterAdd = null;
        await other.step('i1');
      };

      await adder.step('i1');

      expect((await row()).reason, ImportQueue.signInWait);
      expect((await row()).nextAttemptAt, isNull);
    });

    test('a_hold_that_arrives_during_the_lookup_is_not_overwritten', () async {
      await settle();
      server.afterLookup = () async {
        server.afterLookup = null;
        await queue.database.customStatement(
          "UPDATE import_item SET state = 'held', reason = 'unfinished'",
        );
      };

      await adder.step('i1');

      final r = await row();
      expect((r.state, r.reason), ('held', 'unfinished'));
    });

    test('a_batch_hold_during_the_lookup_is_not_written_over', () async {
      await settle();
      final before = await row();
      server.library[fileHash] = asset;
      server.afterLookup = () async {
        server.afterLookup = null;
        await queue.holdBatch('b1', reason: 'access', now: t0);
      };

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.notDue);
      final r = await row();
      expect(r.assetId, isNull);
      expect(
        (r.state, r.reason, r.attempts),
        (before.state, before.reason, before.attempts),
      );
      expect(server.adds, isEmpty);
    });

    test('a_batch_hold_during_the_add_does_not_record_it', () async {
      await adding();
      server.afterAdd = () async {
        server.afterAdd = null;
        await queue.holdBatch('b1', reason: 'access', now: t0);
      };

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.notDue);
      expect((await row()).state, 'adding_to_album');
      expect((await row()).albumAdded, isFalse);
    });

    for (final name in [
      'the_state',
      'the_reason',
      'the_attempts',
      'the_wait',
    ]) {
      test('a_write_for_a_changed_${name}_changes_nothing', () async {
        await settle();
        final item = await row();
        final identity = AlbumIdentity.of(item, await queue.batch('b1'));
        final at = AlbumSnapshot.of(item);
        switch (name) {
          case 'the_state':
            await queue.recordAsset(
              'i1',
              identity: identity,
              at: at,
              assetId: asset,
            );
          case 'the_reason':
            await queue.database.customStatement(
              "UPDATE import_item SET reason = 'x'",
            );
          case 'the_attempts':
            await queue.database.customStatement(
              'UPDATE import_item SET attempts = attempts + 1',
            );
          default:
            await queue.database.customStatement(
              'UPDATE import_item SET next_attempt_at = 1',
            );
        }
        final moved = await row();
        for (final write in [
          queue.recordAsset('i1', identity: identity, at: at, assetId: 'z'),
          queue.parkAlbumStep(
            'i1',
            identity: identity,
            at: at,
            reason: 'y',
            retryAt: null,
          ),
          queue.recordAlbumAdded('i1', identity: identity, at: at),
          queue.endAlbumStep(
            'i1',
            identity: identity,
            at: at,
            state: 'held',
            reason: 'y',
          ),
        ]) {
          expect(await write, PlanWrite.alreadyDecided);
        }
        final after = await row();
        expect(
          (after.state, after.reason, after.attempts, after.nextAttemptAt),
          (moved.state, moved.reason, moved.attempts, moved.nextAttemptAt),
        );
        expect(after.assetId, moved.assetId);
      });
    }

    test('a_write_belongs_to_the_state_it_is_for', () async {
      await settle();
      var item = await row();
      final identity = AlbumIdentity.of(item, await queue.batch('b1'));
      // The add is recorded only for an item that is adding.
      expect(
        await queue.recordAlbumAdded(
          'i1',
          identity: identity,
          at: AlbumSnapshot.of(item),
        ),
        PlanWrite.alreadyDecided,
      );
      await queue.recordAsset(
        'i1',
        identity: identity,
        at: AlbumSnapshot.of(item),
        assetId: asset,
      );
      item = await row();
      // And the asset only for one that waits for it.
      expect(
        await queue.recordAsset(
          'i1',
          identity: identity,
          at: AlbumSnapshot.of(item),
          assetId: 'other',
        ),
        PlanWrite.alreadyDecided,
      );
      expect((await row()).assetId, asset);
    });

    test('every_album_write_waits_while_the_batch_is_held', () async {
      await settle();
      final item = await row();
      final identity = AlbumIdentity.of(item, await queue.batch('b1'));
      final at = AlbumSnapshot.of(item);
      await queue.holdBatch('b1', reason: 'access', now: t0);

      for (final write in [
        queue.recordAsset('i1', identity: identity, at: at, assetId: asset),
        queue.parkAlbumStep(
          'i1',
          identity: identity,
          at: at,
          reason: 'y',
          retryAt: null,
        ),
        queue.endAlbumStep(
          'i1',
          identity: identity,
          at: at,
          state: 'held',
          reason: 'y',
        ),
      ]) {
        expect(await write, PlanWrite.alreadyDecided);
      }
      expect((await row()).state, 'waiting_asset');
    });
  });
}

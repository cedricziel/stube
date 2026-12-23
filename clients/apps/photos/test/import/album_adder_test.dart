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
  var clock = DateTime.utc(2026, 4, 1, 12);
  final hash = blake3Of(bytesOf(90));
  const asset = 'stube:photos:asset:a1';

  AlbumAdder adderOn(ImportQueue q) => AlbumAdder(
    queue: q,
    library: server,
    albums: server,
    now: () => clock,
    jitter: () => 1,
  );

  // A linked item of a batch with an album: waiting for its asset.
  Future<void> linked({String id = 'i1', String album = 'album-1'}) async {
    if (await queue.batch('b1') == null) {
      await batch(queue);
      await queue.changeAlbum('b1', albumId: album, albumRole: 'owner');
      await queue.acknowledgeAudience(
        'b1',
        albumId: album,
        role: 'owner',
        shared: false,
        now: t0,
      );
    }
    await queue.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: 64,
    );
    await queue.recordHash(id, blake3: hash, size: 64);
    await queue.decide(
      id,
      ifCreateKey: (await queue.item(id))!.createKey,
      state: 'linking',
    );
    await queue.recordLinked(
      id,
      identity: await queue.identity(id),
      fileId: 'stube:files:file:$id',
    );
  }

  Future<ImportItemRow> row([String id = 'i1']) async =>
      (await queue.item(id))!;

  void later(Duration d) => clock = clock.add(d);

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeAlbums();
    adder = adderOn(queue);
  });
  tearDown(() => queue.close());

  group('the add waits for the asset', () {
    test('album_add_waits_for_the_asset', () async {
      await linked();
      expect((await row()).state, 'waiting_asset');

      // 1, 2, 4, 8, 16 seconds: a look at each, the asset not there yet.
      var elapsed = 0;
      for (final wait in [1, 2, 4, 8]) {
        final out = await adder.step('i1');
        expect(out.result, AlbumResult.waiting);
        expect(out.retryAt, clock.add(Duration(seconds: wait)));
        // Not due: nothing is asked.
        final asked = server.lookups;
        later(Duration(seconds: wait - 1));
        expect((await adder.step('i1')).result, AlbumResult.retryLater);
        expect(server.lookups, asked);
        later(const Duration(seconds: 1));
        elapsed += wait;
      }
      expect(elapsed, 15);
      expect(server.adds, isEmpty);

      server.library[hash] = asset;
      final out = await adder.step('i1');

      expect(out.result, AlbumResult.added);
      final done = await row();
      expect(done.state, 'done');
      expect(done.albumAdded, isTrue);
      expect(done.assetId, asset);
      expect(server.members['album-1'], {asset});
      expect(server.adds, hasLength(1));
      expect(server.adds.single.key, done.addKey);
    });

    test('the_wait_grows_to_32_seconds_and_stays_there', () async {
      await linked();
      final waits = <int>[];
      for (var i = 0; i < 9; i++) {
        final out = await adder.step('i1');
        waits.add(out.retryAt!.difference(clock).inSeconds);
        clock = out.retryAt!;
      }
      expect(waits, [1, 2, 4, 8, 16, 32, 32, 32, 32]);
    });

    test(
      'asset_wait_parks_after_five_minutes_and_ends_after_24_hours',
      () async {
        await linked();
        await adder.step('i1');
        later(AlbumAdder.foregroundWait);

        final parked = await adder.step('i1');

        expect(parked.result, AlbumResult.parked);
        expect(parked.reason, 'asset_parked');
        var r = await row();
        expect(
          (r.state, r.reason, r.nextAttemptAt),
          ('waiting_asset', 'asset_parked', null),
        );

        // Parked: it is tried whenever the engine wakes it, without a timer.
        later(const Duration(hours: 1));
        expect((await adder.step('i1', wake: true)).result, AlbumResult.parked);
        later(const Duration(hours: 20));
        expect((await adder.step('i1', wake: true)).result, AlbumResult.parked);

        later(const Duration(hours: 2, minutes: 55));
        final ended = await adder.step('i1', wake: true);

        expect(ended.result, AlbumResult.gaveUp);
        expect(ended.reason, 'not_added_to_album');
        r = await row();
        expect(
          (r.state, r.reason, r.albumAdded),
          ('done', 'not_added_to_album', false),
        );
        expect(r.fileId, 'stube:files:file:i1', reason: 'the file stays');
        // Nothing is retried silently afterwards.
        final asked = server.lookups;
        later(const Duration(days: 2));
        expect((await adder.step('i1')).result, AlbumResult.notDue);
        expect(server.lookups, asked);
        expect(server.adds, isEmpty);
      },
    );

    test('an_asset_that_appears_late_is_still_added_while_parked', () async {
      await linked();
      await adder.step('i1');
      later(const Duration(hours: 23));
      expect((await adder.step('i1', wake: true)).result, AlbumResult.parked);
      server.library[hash] = asset;
      later(const Duration(minutes: 30));

      expect((await adder.step('i1', wake: true)).result, AlbumResult.added);
    });

    test('a_look_just_before_24_hours_has_not_given_up', () async {
      await linked();
      await adder.step('i1');
      later(AlbumAdder.assetGiveUp - const Duration(seconds: 1));

      expect((await adder.step('i1', wake: true)).result, AlbumResult.parked);
    });

    test('an_item_already_in_the_library_adds_without_a_lookup', () async {
      await batch(queue);
      await queue.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');
      await queue.acknowledgeAudience(
        'b1',
        albumId: 'album-1',
        role: 'owner',
        shared: false,
        now: t0,
      );
      await queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'a.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await queue.recordHash('i1', blake3: hash, size: 64);
      await queue.decideInLibrary(
        'i1',
        ifCreateKey: (await row()).createKey,
        assetId: asset,
      );
      server.library[hash] = asset;

      expect((await adder.step('i1')).result, AlbumResult.added);
      expect(server.lookups, 0);
      expect(server.members['album-1'], {asset});
    });
  });

  group('what the add says', () {
    setUp(() async {
      await linked();
      server.library[hash] = asset;
    });

    test('already_present_counts_as_added', () async {
      server.members['album-1'] = {asset};

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.added);
      expect((await row()).albumAdded, isTrue);
      expect((await row()).state, 'done');
    });

    test('not_found_skip_for_a_hidden_photo_is_reported_not_retried', () async {
      server.hidden.add(asset);

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'asset_hidden');
      expect((await row()).state, 'held');
      expect((await row()).albumAdded, isFalse);
      later(const Duration(days: 1));
      expect((await adder.step('i1')).result, AlbumResult.notDue);
      expect(server.adds, hasLength(1), reason: 'not retried');
    });

    test('a_forbidden_skip_is_reported_as_not_in_the_library', () async {
      server.foreign.add(asset);

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'asset_not_in_library');
      expect(server.adds, hasLength(1));
    });

    test('album_add_retry_adds_once', () async {
      server.loseNextAnswer = true;

      final lost = await adder.step('i1');

      expect(lost.result, AlbumResult.retryLater);
      expect((await row()).state, 'adding_to_album');
      expect(server.members['album-1'], {asset}, reason: 'the server did add');

      // A restart: a new adder over the same queue, the same key.
      later(const Duration(minutes: 1));
      final again = await adderOn(queue).step('i1');

      expect(again.result, AlbumResult.added);
      expect(server.adds.map((a) => a.key).toSet(), {(await row()).addKey});
      expect(server.adds, hasLength(2));
      expect(server.members['album-1'], {asset}, reason: 'once');
      expect((await row()).albumAdded, isTrue);
    });

    test('a_reused_key_is_never_rotated_blindly', () async {
      final key = (await row()).addKey;
      server.script.add(
        AlbumAddRejected(
          UploadServerFailure(
            status: 422,
            problemType: '${problemPrefix}idempotency-key-reused',
          ),
        ),
      );

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'album_unconfirmed');
      expect((await row()).addKey, key);
    });
  });

  group('the add is refused', () {
    for (final (status, name) in [(404, 'not_found'), (403, 'forbidden')]) {
      test('album_${name}_keeps_items_in_the_library', () async {
        await linked();
        server.library[hash] = asset;
        server.albumStatus['album-1'] = status;
        final before = await row();

        final out = await adder.step('i1');

        expect(out.result, AlbumResult.held);
        expect(out.reason, 'album_refused');
        final after = await row();
        expect(after.state, 'held');
        expect(after.fileId, before.fileId);
        expect(after.assetId, asset);
        expect(after.createKey, before.createKey);
        expect(
          await queue.retryPart('i1', now: t0),
          isFalse,
          reason: 'no re-upload',
        );
        expect(server.members, isEmpty);
      });
    }

    test('a_full_album_holds_the_add', () async {
      await linked();
      server.library[hash] = asset;
      server.albumStatus['album-1'] = 409;
      // 409 is not "not found" or "forbidden": its own named cause.
      server.script.add(
        AlbumAddRejected(
          UploadServerFailure(
            status: 409,
            problemType: '${problemPrefix}photos:album-limit',
          ),
        ),
      );

      final out = await adder.step('i1');

      expect(out.reason, 'album_full');
      expect((await row()).state, 'held');
    });
  });

  group('failures of the request wait or hold like every step', () {
    setUp(() async {
      await linked();
      server.library[hash] = asset;
    });

    test('a_429_honours_retry_after', () async {
      server.script.add(
        AlbumAddRejected(
          UploadServerFailure(
            status: 429,
            problemType: '${problemPrefix}rate-limited',
            retryAfter: const Duration(seconds: 90),
          ),
        ),
      );

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'rate_limited');
      expect(out.retryAt, clock.add(const Duration(seconds: 90)));
      expect((await row()).state, 'adding_to_album');
    });

    test('a_refused_token_waits_for_a_sign_in', () async {
      server.script.add(
        const AlbumAddRejected(UploadFailed(UploadFailureKind.signInRequired)),
      );

      final out = await adder.step('i1');

      expect(out.reason, ImportQueue.signInWait);
      later(const Duration(days: 1));
      expect((await adder.step('i1')).result, AlbumResult.retryLater);
      expect(server.adds, hasLength(1));
    });

    test('a_lookup_the_caller_may_not_make_holds_the_step', () async {
      await queue.close();
      queue = await openQueue(newKey: countingKeys());
      server = FakeAlbums()..lookupDenied = true;
      adder = adderOn(queue);
      await linked();

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'access');
    });

    test('a_lookup_that_fails_is_retried_later', () async {
      await queue.close();
      queue = await openQueue(newKey: countingKeys());
      server = FakeAlbums()..lookupFails = true;
      adder = adderOn(queue);
      await linked();

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'unavailable');
      expect((await row()).state, 'waiting_asset');
    });
  });

  group('the step writes only for the item it began with', () {
    setUp(() async {
      await linked();
    });

    test('a_held_batch_asks_and_adds_nothing', () async {
      server.library[hash] = asset;
      await queue.holdBatch('b1', reason: 'access', now: t0);

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.blocked);
      expect(server.lookups, 0);
      expect(server.adds, isEmpty);
    });

    test('an_album_changed_while_the_lookup_ran_adds_nothing', () async {
      server.library[hash] = asset;
      server.afterLookup = () async {
        server.afterLookup = null;
        await queue.changeAlbum('b1', albumId: 'album-2', albumRole: 'owner');
      };

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.stale);
      expect(server.adds, isEmpty);
      expect((await row()).state, 'waiting_asset');
      expect((await row()).assetId, isNull);
    });

    test('a_restage_while_the_lookup_ran_writes_nothing', () async {
      server.library[hash] = asset;
      server.afterLookup = () async {
        server.afterLookup = null;
        await queue.restage('i1', size: 10);
      };

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.stale);
      expect(server.adds, isEmpty);
      expect((await row()).assetId, isNull);
      expect((await row()).state, 'staged');
    });

    // Each part of what a step began with is checked on its own: the claim and
    // every write refuse a row that differs in just that part.
    for (final change in [
      ('the_add_key', (ImportQueue q) => q.replaceAddKey('i1')),
      (
        'the_album',
        (ImportQueue q) => q.database.customStatement(
          "UPDATE import_batch SET album_id = 'album-2'",
        ),
      ),
      (
        'the_create_key',
        (ImportQueue q) => q.database.customStatement(
          "UPDATE import_item SET create_key = 'other'",
        ),
      ),
    ]) {
      test(
        'a_changed_${change.$1}_makes_the_claim_and_every_write_stale',
        () async {
          final identity = AlbumIdentity.of(
            await row(),
            await queue.batch('b1'),
          );
          final at = AlbumSnapshot.of(await row());
          await change.$2(queue);
          final claim = await queue.claimAlbumStep(
            'i1',
            identity: identity,
            now: clock,
          );
          expect(claim.kind, SendClaimKind.stale);
          for (final write in [
            queue.recordAsset('i1', identity: identity, at: at, assetId: asset),
            queue.parkAlbumStep(
              'i1',
              identity: identity,
              at: at,
              reason: 'x',
              retryAt: null,
            ),
            queue.recordAlbumAdded('i1', identity: identity, at: at),
            queue.endAlbumStep(
              'i1',
              identity: identity,
              at: at,
              state: 'held',
              reason: 'x',
            ),
          ]) {
            expect(await write, PlanWrite.stale);
          }
          expect((await row()).state, 'waiting_asset');
          expect((await row()).assetId, isNull);
        },
      );
    }

    test('a_restage_forgets_when_the_wait_began', () async {
      await adder.step('i1');
      expect((await row()).assetWaitSince, isNotNull);

      await queue.restage('i1', size: 10);

      expect((await row()).assetWaitSince, isNull);
    });

    test('an_item_not_in_the_album_step_is_not_due', () async {
      await queue.restage('i1', size: 10);

      expect((await adder.step('i1')).result, AlbumResult.notDue);
      expect(server.lookups, 0);
    });
  });
}

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/import_planner.dart';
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

  AlbumAdder adderOn(ImportQueue q) => AlbumAdder(
    queue: q,
    library: server,
    albums: server,
    now: () => clock,
    jitter: () => 1,
  );

  String hashOf(String id) => blake3Of(bytesOf(id.hashCode & 0xff));

  Future<void> acknowledge({
    String album = 'album-1',
    String role = 'owner',
    bool shared = false,
    DateTime? at,
  }) => queue.acknowledgeAudience(
    'b1',
    albumId: album,
    role: role,
    shared: shared,
    now: at ?? t0,
  );

  void listAlbums() {
    server.listings['album-2'] = const AlbumListing(
      id: 'album-2',
      role: 'owner',
    );
  }

  // A linked item whose asset the library already has: it goes straight to the
  // add. The first one creates the batch with album-1, acknowledged.
  Future<void> linked(String id, {bool ack = true}) async {
    if (await queue.batch('b1') == null) {
      await batch(queue);
      await queue.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');
      if (ack) await acknowledge();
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
    await queue.recordHash(id, blake3: hashOf(id), size: 64);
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
    server.library[hashOf(id)] = 'stube:photos:asset:$id';
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  Future<void> sql(String statement) =>
      queue.database.customStatement(statement);

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeAlbums();
    adder = adderOn(queue);
  });
  tearDown(() => queue.close());

  group('a verdict is for the consent it was made for', () {
    test('a_destination_changed_during_the_list_is_not_posted_to', () async {
      await linked('i1');
      listAlbums();
      server.afterList = () async {
        server.afterList = null;
        // The person withdrew album-1 and chose album-2, and confirmed it.
        await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
        await acknowledge(album: 'album-2');
      };

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.stale);
      expect(server.adds, isEmpty, reason: 'neither to the old nor the new');
    });

    test('the_next_item_of_a_run_is_not_added_to_a_new_album', () async {
      await linked('i1');
      await linked('i2');
      listAlbums();
      final run = AlbumRun();
      expect((await adder.step('i1', run: run)).result, AlbumResult.added);

      // The person chooses album-2 between two items of the same run.
      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      final out = await adder.step('i2', run: run);

      expect(out.result, AlbumResult.held);
      expect(out.reason, 'audience_unconfirmed');
      expect(server.adds, hasLength(1), reason: 'only the first, to album-1');
      expect(server.adds.single.album, 'album-1');
    });

    test('a_run_reads_the_list_again_for_another_consent', () async {
      await linked('i1');
      await linked('i2');
      await linked('i3');
      final run = AlbumRun();
      await adder.step('i1', run: run);
      await adder.step('i2', run: run);
      expect(server.listReads, 1, reason: 'the same consent: once');

      // The same album and role, acknowledged again: another consent.
      await acknowledge(at: t0.add(const Duration(minutes: 1)));
      await adder.step('i3', run: run);

      expect(server.listReads, 2);
    });

    test('a_list_that_could_not_be_read_is_not_kept_for_the_run', () async {
      await linked('i1');
      await linked('i2');
      final run = AlbumRun();
      server.listFails = true;
      expect((await adder.step('i1', run: run)).reason, 'unavailable');

      server.listFails = false;
      final out = await adder.step('i2', run: run);

      expect(out.result, AlbumResult.added);
      expect(server.listReads, 2);
    });

    // Two queues that show the very same consent fields: same batch id,
    // household, album, role and acknowledgement, for another account or on
    // another server. One run serves both.
    for (final (name, scope) in <(String, AccountScope)>[
      ('account', grace),
      (
        'server',
        const AccountScope(server: 'https://other.example', account: 'ada'),
      ),
    ]) {
      test('a_run_never_serves_another_${name}_from_its_cache', () async {
        await linked('i1');
        final otherQueue = await openQueue(
          scope: scope,
          newKey: countingKeys(),
        );
        addTearDown(otherQueue.close);
        final otherServer = FakeAlbums();
        await batch(otherQueue);
        await otherQueue.changeAlbum(
          'b1',
          albumId: 'album-1',
          albumRole: 'owner',
        );
        await otherQueue.acknowledgeAudience(
          'b1',
          albumId: 'album-1',
          role: 'owner',
          shared: false,
          now: t0,
        );
        await otherQueue.addItem(
          id: 'i1',
          batchId: 'b1',
          part: 'single',
          stagedName: 'i1.bin',
          displayName: 'IMG_i1.jpg',
          mediaType: 'image/jpeg',
          size: 64,
        );
        await otherQueue.recordHash('i1', blake3: hashOf('i1'), size: 64);
        await otherQueue.decide(
          'i1',
          ifCreateKey: (await otherQueue.item('i1'))!.createKey,
          state: 'linking',
        );
        await otherQueue.recordLinked(
          'i1',
          identity: await otherQueue.identity('i1'),
          fileId: 'stube:files:file:i1',
        );
        otherServer.library[hashOf('i1')] = 'stube:photos:asset:i1';
        final otherAdder = AlbumAdder(
          queue: otherQueue,
          library: otherServer,
          albums: otherServer,
          now: () => clock,
          jitter: () => 1,
        );
        final run = AlbumRun();
        expect((await adder.step('i1', run: run)).result, AlbumResult.added);
        expect(server.listReads, 1);

        final out = await otherAdder.step('i1', run: run);

        expect(out.result, AlbumResult.added);
        expect(otherServer.listReads, 1, reason: 'its own fresh list');
        expect(otherServer.adds, hasLength(1));
      });
    }

    test('an_item_that_waited_for_its_asset_reads_the_list_again', () async {
      await linked('i1');
      await linked('i2');
      server.library.remove(hashOf('i2'));
      final run = AlbumRun();

      expect((await adder.step('i1', run: run)).result, AlbumResult.added);
      expect(server.listReads, 1);
      expect((await adder.step('i2', run: run)).result, AlbumResult.waiting);
      // The album is gone by the time the asset shows.
      server.listings.clear();
      server.library[hashOf('i2')] = 'stube:photos:asset:i2';
      clock = clock.add(const Duration(minutes: 1));

      final out = await adder.step('i2', run: run);

      expect((out.result, out.reason), (AlbumResult.held, 'album_changed'));
      expect(server.listReads, 2, reason: 'the list of i1 is not reused');
      expect(server.adds, hasLength(1));
    });

    test('a_retry_of_the_same_item_reads_the_list_again_in_the_run', () async {
      final withdraw = <(String, Future<void> Function(), String)>[
        (
          'the_album_removed',
          () async => server.listings.clear(),
          'album_changed',
        ),
        (
          'the_role_lowered',
          () async => server.listings['album-1'] = const AlbumListing(
            id: 'album-1',
            role: 'viewer',
          ),
          'album_changed',
        ),
        (
          'the_acknowledgement_withdrawn',
          () => sql('UPDATE import_batch SET album_ack = NULL'),
          'audience_unconfirmed',
        ),
      ];
      for (final (name, change, reason) in withdraw) {
        await queue.close();
        queue = await openQueue(newKey: countingKeys());
        server = FakeAlbums();
        adder = adderOn(queue);
        await linked('i1');
        final run = AlbumRun();
        server.script.add(
          AlbumAddRejected(
            UploadServerFailure(
              status: 429,
              problemType: '${problemPrefix}rate-limited',
              retryAfter: const Duration(seconds: 60),
            ),
          ),
        );
        final first = await adder.step('i1', run: run);
        expect(first.result, AlbumResult.retryLater, reason: name);
        expect(server.listReads, 1);
        clock = clock.add(const Duration(minutes: 2));
        await change();

        final retry = await adder.step('i1', run: run);

        expect((retry.result, retry.reason), (AlbumResult.held, reason));
        expect(server.listReads, 2, reason: '$name: a retry reads again');
        expect(server.adds, hasLength(1), reason: '$name: no second POST');
      }
    });

    test('first_adds_of_a_run_share_one_list', () async {
      for (final id in ['i1', 'i2', 'i3']) {
        await linked(id);
      }
      final run = AlbumRun();

      for (final id in ['i1', 'i2', 'i3']) {
        expect((await adder.step(id, run: run)).result, AlbumResult.added);
      }

      expect(server.listReads, 1);
      expect(server.adds, hasLength(3));
    });

    for (final at in [
      '9223372036854775807',
      '8640000000000001',
      '-1',
      '-9223372036854775808',
      '99999999999999999999',
    ]) {
      test(
        'an_acknowledgement_time_of_${at}_asks_again_and_does_not_throw',
        () async {
          await linked('i1');
          await sql(
            'UPDATE import_batch SET album_ack = \'{"album":"album-1",'
            '"role":"owner","shared":false,"at":$at}\'',
          );

          final out = await adder.step('i1');

          expect(out.result, AlbumResult.held);
          expect(out.reason, 'audience_unconfirmed');
          expect(server.adds, isEmpty);
          expect(
            AudienceAck.parse(
              '{"album":"a","role":"owner","shared":false,"at":$at}',
            ),
            isNull,
          );
        },
      );
    }

    final during = <(String, Future<void> Function())>[
      (
        'the_batch_is_held',
        () => queue.holdBatch('b1', reason: 'access', now: t0),
      ),
      ('the_item_is_restaged', () => queue.restage('i1', size: 10)),
      (
        'the_item_is_held',
        () => sql("UPDATE import_item SET state = 'held', reason = 'x'"),
      ),
      (
        'the_asset_changes',
        () => sql("UPDATE import_item SET asset_id = 'stube:photos:asset:z'"),
      ),
      ('the_add_key_is_replaced', () => queue.replaceAddKey('i1')),
      (
        'the_create_key_changes',
        () => sql("UPDATE import_item SET create_key = 'other'"),
      ),
      ('the_album_is_withdrawn', () => queue.changeAlbum('b1', albumId: null)),
      (
        'the_role_changes',
        () => sql("UPDATE import_batch SET album_role = 'editor'"),
      ),
      (
        'the_acknowledgement_is_given_again',
        () => acknowledge(at: t0.add(const Duration(minutes: 1))),
      ),
      (
        'the_acknowledgement_is_withdrawn',
        () => sql('UPDATE import_batch SET album_ack = NULL'),
      ),
      (
        'the_acknowledgement_is_for_another_album',
        () => acknowledge(album: 'album-9'),
      ),
      (
        'the_household_changes',
        () => sql("UPDATE import_batch SET household_id = 'h2'"),
      ),
      (
        'the_wait_changes',
        () => sql('UPDATE import_item SET next_attempt_at = 1, attempts = 3'),
      ),
    ];
    for (final (name, change) in during) {
      test('nothing_is_posted_when_${name}_during_the_list', () async {
        await linked('i1');
        server.afterList = () async {
          server.afterList = null;
          await change();
        };

        await adder.step('i1');

        expect(server.adds, isEmpty);
        expect((await row('i1')).albumAdded, isFalse);
      });
    }

    test('an_acknowledgement_that_turns_implausible_is_not_trusted', () async {
      await linked('i1');
      // Dated 4 minutes ahead: within the skew allowed when it is read.
      await acknowledge(at: clock.add(const Duration(minutes: 4)));
      server.afterList = () async {
        server.afterList = null;
        // The clock is corrected backwards: the date is now too far ahead.
        clock = clock.subtract(const Duration(minutes: 2));
      };

      await adder.step('i1');

      expect(server.adds, isEmpty);
    });

    for (final (name, at) in <(String, DateTime)>[
      ('in_the_future', DateTime.utc(2026, 4, 2)),
      ('before_the_batch_existed', DateTime.utc(2026, 2, 1)),
    ]) {
      test('an_acknowledgement_dated_${name}_asks_again', () async {
        await linked('i1');
        await acknowledge(at: at);

        final out = await adder.step('i1');

        expect(out.result, AlbumResult.held);
        expect(out.reason, 'audience_unconfirmed');
        expect(server.adds, isEmpty);
      });
    }

    test('an_acknowledgement_just_inside_the_skew_is_trusted', () async {
      await linked('i1');
      await acknowledge(at: clock.add(const Duration(minutes: 4)));

      expect((await adder.step('i1')).result, AlbumResult.added);
    });

    test('an_acknowledgement_for_another_album_holds_the_add', () async {
      await linked('i1');
      await acknowledge(album: 'album-0');
      expect((await adder.step('i1')).reason, 'album_changed');
      expect(server.adds, isEmpty);
    });
  });

  group('an item the library already held recovers from an album hold', () {
    late FakeServer remote;
    late FakeSource source;
    late ImportPlanner planner;
    final bytes = bytesOf(70);
    final fileHash = blake3Of(bytes);
    const asset = 'stube:photos:asset:held';

    Future<void> stage(String id) async {
      source.files['$id.bin'] = bytes;
      await queue.addItem(
        id: id,
        batchId: 'b1',
        part: 'single',
        stagedName: '$id.bin',
        displayName: '$id.jpg',
        mediaType: 'image/jpeg',
        size: bytes.length,
      );
    }

    setUp(() async {
      remote = FakeServer()..library[fileHash] = asset;
      source = FakeSource();
      planner = ImportPlanner(
        queue: queue,
        source: source,
        library: remote,
        blobs: remote,
      );
      server.library[fileHash] = asset;
      await batch(queue);
      await queue.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');
      await acknowledge();
      listAlbums();
    });

    test('the_whole_flow_needs_no_upload_and_no_link', () async {
      await stage('i1');
      await planner.plan('b1');
      final planned = await row('i1');
      expect(planned.state, 'adding_to_album');
      expect(planned.fileId, isNull);
      // An unrelated hold, which none of this may touch.
      await queue.addItem(
        id: 'other',
        batchId: 'b1',
        part: 'single',
        stagedName: 'other.bin',
        displayName: 'other.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await sql(
        "UPDATE import_item SET state = 'held', reason = 'unreadable' "
        "WHERE id = 'other'",
      );
      final other = await row('other');

      // The album refuses.
      server.albumStatus['album-1'] = 404;
      final refused = await adder.step('i1');
      expect(
        (refused.result, refused.reason),
        (AlbumResult.held, 'album_refused'),
      );
      expect(
        await queue.retryPart('i1', now: t0),
        isFalse,
        reason: 'no re-upload',
      );

      // The person chooses another album and confirms it.
      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      var held = await row('i1');
      expect((held.state, held.reason), ('held', 'audience_unconfirmed'));
      await acknowledge(album: 'album-2');
      held = await row('i1');
      expect(held.state, 'adding_to_album');
      expect(held.reason, isNull);

      final out = await adder.step('i1');

      expect(out.result, AlbumResult.added);
      final done = await row('i1');
      expect((done.state, done.albumAdded), ('done', true));
      expect(done.fileId, isNull, reason: 'never linked');
      expect(done.createKey, planned.createKey, reason: 'never created');
      expect(done.uploadKey, planned.uploadKey, reason: 'never uploaded');
      expect(server.members['album-2'], {asset});
      expect(server.adds.last.album, 'album-2');
      final kept = await row('other');
      expect(
        (kept.state, kept.reason, kept.createKey, kept.fileId, kept.assetId),
        (other.state, other.reason, other.createKey, other.fileId, null),
        reason: 'an unrelated hold is kept',
      );
    });

    test('a_library_item_is_never_made_again_by_the_file_retries', () async {
      await stage('i1');
      await planner.plan('b1');
      await sql(
        "UPDATE import_item SET state = 'held', reason = 'unconfirmed' "
        "WHERE id = 'i1'",
      );
      final before = await row('i1');

      await expectLater(
        queue.retryUnconfirmed('i1'),
        throwsA(isA<ImportItemNotHeld>()),
      );
      expect(await queue.retryPart('i1', now: t0), isFalse);

      final after = await row('i1');
      expect((after.state, after.createKey), (before.state, before.createKey));
    });

    test('an_acknowledgement_releases_a_held_library_item', () async {
      await stage('i1');
      await planner.plan('b1');
      await sql('UPDATE import_batch SET album_ack = NULL');
      expect((await adder.step('i1')).reason, 'audience_unconfirmed');

      final released = await queue.acknowledgeAudience(
        'b1',
        albumId: 'album-1',
        role: 'owner',
        shared: false,
        now: t0,
      );

      expect(released, 1);
      expect((await adder.step('i1')).result, AlbumResult.added);
    });

    test('a_linked_and_a_library_item_recover_together', () async {
      await stage('lib');
      await planner.plan('b1');
      await linked('file');
      server.albumStatus['album-1'] = 403;
      await adder.step('lib');
      await adder.step('file');
      await queue.addItem(
        id: 'other',
        batchId: 'b1',
        part: 'single',
        stagedName: 'other.bin',
        displayName: 'other.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await sql(
        "UPDATE import_item SET state = 'held', "
        "reason = 'audience_unconfirmed' WHERE id = 'other'",
      );

      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      await acknowledge(album: 'album-2');

      expect((await row('lib')).state, 'adding_to_album');
      expect((await row('file')).state, 'adding_to_album');
      expect(
        (await row('other')).state,
        'held',
        reason: 'an item that never reached the album step stays held',
      );
      expect((await adder.step('lib')).result, AlbumResult.added);
      expect((await adder.step('file')).result, AlbumResult.added);
    });
  });
}

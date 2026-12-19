import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/import_queue.dart';
import 'package:stube_core/upload.dart';

import 'album_support.dart';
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
  }) => queue.acknowledgeAudience(
    'b1',
    albumId: album,
    role: role,
    shared: shared,
    now: t0,
  );

  // A linked item whose asset the library already has: it goes straight to
  // the add. [ack] records the acknowledgement of album-1 as the list shows it.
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

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeAlbums();
    adder = adderOn(queue);
  });
  tearDown(() => queue.close());

  group('the album is re-read from the live list before an add', () {
    // Each way the album can differ from the confirmation holds the add: the
    // file and the asset stay and nothing is sent to the album.
    final cases = <(String, void Function(FakeAlbums))>[
      ('album_missing_from_the_list_holds_the_add', (s) => s.listings.clear()),
      (
        'album_no_longer_writable_holds_the_add',
        (s) => s.listings['album-1'] = const AlbumListing(
          id: 'album-1',
          role: 'viewer',
        ),
      ),
      (
        'album_role_changed_holds_the_add',
        (s) => s.listings['album-1'] = const AlbumListing(
          id: 'album-1',
          role: 'editor',
        ),
      ),
    ];
    for (final (name, change) in cases) {
      test(name, () async {
        await linked('i1');
        change(server);

        final out = await adder.step('i1');

        expect(out.result, AlbumResult.held);
        expect(out.reason, 'album_changed');
        final held = await row('i1');
        expect(held.state, 'held');
        expect(held.fileId, 'stube:files:file:i1');
        expect(held.assetId, 'stube:photos:asset:i1');
        expect(held.albumAdded, isFalse);
        expect(server.adds, isEmpty);
      });
    }

    test('album_id_changed_holds_the_add', () async {
      await linked('i1');
      // What the person acknowledged was another album than the batch's.
      await acknowledge(album: 'album-0');

      final out = await adder.step('i1');

      expect(out.reason, 'album_changed');
      expect((await row('i1')).state, 'held');
      expect(server.adds, isEmpty);
    });

    test(
      'every_step_reads_the_list_but_first_adds_of_a_run_share_one',
      () async {
        for (final id in ['i1', 'i2', 'i3', 'i4']) {
          await linked(id);
        }

        await adder.step('i1');
        expect(server.listReads, 1);
        await adder.step('i2');
        expect(server.listReads, 2, reason: 'a step without a run re-checks');

        final run = AlbumRun();
        await adder.step('i3', run: run);
        await adder.step('i4', run: run);
        expect(server.listReads, 3, reason: 'once for the run');
        expect(server.adds, hasLength(4));
      },
    );

    test('a_role_other_than_the_one_acknowledged_holds_the_add', () async {
      await linked('i1');
      await acknowledge(role: 'editor');

      expect((await adder.step('i1')).reason, 'album_changed');
      expect(server.adds, isEmpty);
    });

    test('a_role_that_may_not_add_holds_the_add_even_when_confirmed', () async {
      await linked('i1');
      await queue.database.customStatement(
        "UPDATE import_batch SET album_role = 'viewer'",
      );
      await acknowledge(role: 'viewer');
      server.listings['album-1'] = const AlbumListing(
        id: 'album-1',
        role: 'viewer',
      );

      expect((await adder.step('i1')).reason, 'album_changed');
      expect(server.adds, isEmpty);
    });

    test('a_role_that_is_not_the_confirmed_one_holds_the_add', () async {
      await linked('i1');
      // The list and the acknowledgement agree with each other, but not with
      // the role the batch confirmed.
      await acknowledge(role: 'editor');
      server.listings['album-1'] = const AlbumListing(
        id: 'album-1',
        role: 'editor',
      );

      expect((await adder.step('i1')).reason, 'album_changed');
      expect(server.adds, isEmpty);
    });

    for (final stored in ['album-1@1', '[1]', '{"album": 1}', '{}']) {
      test(
        'an_acknowledgement_that_cannot_be_read_is_asked_again_$stored',
        () async {
          await linked('i1');
          await queue.database.customStatement(
            'UPDATE import_batch SET album_ack = ?',
            [stored],
          );

          expect((await adder.step('i1')).reason, 'audience_unconfirmed');
          expect(server.adds, isEmpty);
        },
      );
    }

    test('a_list_the_caller_may_not_read_holds_the_add', () async {
      await linked('i1');
      server.listDenied = true;

      final out = await adder.step('i1');

      expect((out.result, out.reason), (AlbumResult.held, 'access'));
      expect(server.adds, isEmpty);
    });

    test('a_list_that_fails_is_retried_later', () async {
      await linked('i1');
      server.listFails = true;

      final out = await adder.step('i1');

      expect((out.result, out.reason), (AlbumResult.retryLater, 'unavailable'));
      expect((await row('i1')).state, 'adding_to_album');
      expect(server.adds, isEmpty);
    });

    test('a_batch_without_an_acknowledgement_asks_for_it', () async {
      await linked('i1', ack: false);

      final out = await adder.step('i1');

      expect(out.reason, 'audience_unconfirmed');
      expect((await row('i1')).state, 'held');
      expect(server.adds, isEmpty);
    });
  });

  group('"Add anyway" only records the acknowledgement', () {
    final cases = <(String, void Function(FakeAlbums))>[
      ('add_anyway_cannot_override_missing_album', (s) => s.listings.clear()),
      (
        'add_anyway_cannot_override_unwritable_album',
        (s) => s.listings['album-1'] = const AlbumListing(
          id: 'album-1',
          role: 'viewer',
        ),
      ),
    ];
    for (final (name, change) in cases) {
      test(name, () async {
        await linked('i1', ack: false);
        await adder.step('i1'); // held: audience_unconfirmed
        change(server);

        // The person acknowledges, and the hold of the audience is lifted...
        expect(await _acknowledgeOf(queue), 1);
        // ...but the live check runs again and the album is still not usable.
        final out = await adder.step('i1');

        expect(out.reason, 'album_changed');
        expect((await row('i1')).state, 'held');
        expect(server.adds, isEmpty);

        // And acknowledging a hold the album caused releases nothing.
        expect(await _acknowledgeOf(queue), 0);
        expect((await adder.step('i1')).result, AlbumResult.notDue);
        expect(server.adds, isEmpty);
      });
    }

    test('add_anyway_cannot_override_changed_album_id', () async {
      await linked('i1', ack: false);
      await adder.step('i1');

      // The sheet showed another album than the batch has now.
      expect(await _acknowledgeOf(queue, album: 'album-0'), 1);
      final out = await adder.step('i1');

      expect(out.reason, 'album_changed');
      expect(await _acknowledgeOf(queue, album: 'album-0'), 0);
      expect((await row('i1')).state, 'held');
      expect(server.adds, isEmpty);
    });
  });

  group('the audience is acknowledged once per destination', () {
    test(
      'audience_acknowledgement_asked_once_per_destination_not_per_retry',
      () async {
        await linked('i1');
        for (var i = 0; i < 3; i++) {
          server.script.add(
            AlbumAddRejected(
              UploadServerFailure(status: 503, problemType: 'about:blank'),
            ),
          );
        }

        final reasons = <String?>[];
        for (var i = 0; i < 3; i++) {
          reasons.add((await adder.step('i1')).reason);
          clock = clock.add(const Duration(hours: 1));
        }
        final done = await adder.step('i1');

        expect(reasons, everyElement(isNot(startsWith('audience'))));
        expect(done.result, AlbumResult.added);
        expect((await queue.batch('b1'))!.albumAck, isNotNull);
      },
    );

    test(
      'audience_acknowledgement_asked_again_when_destination_changes',
      () async {
        await linked('i1');
        await linked('i2');
        expect((await adder.step('i1')).result, AlbumResult.added);
        server.listings['album-2'] = const AlbumListing(
          id: 'album-2',
          role: 'owner',
        );

        await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
        final asked = await adder.step('i2');

        expect(asked.reason, 'audience_unconfirmed');
        expect((await queue.batch('b1'))!.albumAck, isNull);
        expect(server.members['album-2'], isNull);

        expect(await _acknowledgeOf(queue, album: 'album-2'), 1);
        expect((await adder.step('i2')).result, AlbumResult.added);
        expect(server.members['album-2'], {'stube:photos:asset:i2'});
      },
    );

    test(
      'audience_acknowledgement_asked_again_when_the_list_reports_shared',
      () async {
        await linked('i1');
        server.listings['album-1'] = const AlbumListing(
          id: 'album-1',
          role: 'owner',
          shared: true,
        );

        final asked = await adder.step('i1');

        expect(asked.reason, 'audience_changed');
        expect(server.adds, isEmpty);

        expect(await _acknowledgeOf(queue, shared: true), 1);
        expect((await adder.step('i1')).result, AlbumResult.added);
      },
    );

    test('share_routes_are_never_read_for_albums', () async {
      await linked('i1');
      await linked('i2', ack: false);
      server.listings['album-1'] = const AlbumListing(
        id: 'album-1',
        role: 'owner',
        shared: true,
      );
      await adder.step('i1');
      await _acknowledgeOf(queue, shared: true);
      await adder.step('i1');
      await adder.step('i2');

      // Albums are read from the own-albums list alone; the album ports have
      // no share or link route, and nothing else was called.
      expect(server.calls.toSet(), {'lookup', 'list', 'add'});
    });
  });

  group('Choose another album', () {
    setUp(() async {
      await linked('i1');
      server.albumStatus['album-1'] = 404;
      server.listings['album-2'] = const AlbumListing(
        id: 'album-2',
        role: 'owner',
      );
    });

    test(
      'choose_another_album_retries_album_add_only_without_reupload',
      () async {
        expect((await adder.step('i1')).reason, 'album_refused');
        final before = await row('i1');
        final lookups = server.lookups;

        await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
        await _acknowledgeOf(queue, album: 'album-2');
        final out = await adder.step('i1');

        expect(out.result, AlbumResult.added);
        final after = await row('i1');
        expect(after.fileId, before.fileId);
        expect(after.assetId, before.assetId);
        expect(after.createKey, before.createKey);
        expect(after.blake3, before.blake3);
        expect(
          server.lookups,
          lookups,
          reason: 'no second asset is looked for',
        );
        expect(server.members['album-2'], {'stube:photos:asset:i1'});
        expect(server.members['album-1'], isNull);
      },
    );

    test('an_item_without_a_library_file_is_not_given_an_album_hold', () async {
      await linked('i2');
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = 'album_refused', "
        "file_id = NULL WHERE id = 'i2'",
      );

      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');

      expect((await row('i2')).reason, 'album_refused');
    });

    test('choosing_the_same_album_again_changes_nothing', () async {
      await adder.step('i1');
      final before = await row('i1');

      await queue.chooseAlbum('b1', albumId: 'album-1', role: 'owner');

      expect(await row('i1'), before);
      expect((await queue.batch('b1'))!.albumAck, isNotNull);
    });

    test('choose_another_album_uses_a_new_idempotency_key', () async {
      await adder.step('i1');
      final first = (await row('i1')).addKey;

      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      await _acknowledgeOf(queue, album: 'album-2');
      await adder.step('i1');

      final second = (await row('i1')).addKey;
      expect(second, isNot(first));
      expect(server.adds.map((a) => a.key), [first, second]);
      expect(server.adds.map((a) => a.album), ['album-1', 'album-2']);
    });

    test('choose_another_album_requires_sharing_confirmation_again', () async {
      await adder.step('i1');
      expect((await queue.batch('b1'))!.albumAck, isNotNull);

      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');

      expect((await queue.batch('b1'))!.albumAck, isNull);
      final held = await row('i1');
      expect((held.state, held.reason), ('held', 'audience_unconfirmed'));
      expect((await adder.step('i1')).result, AlbumResult.notDue);
      // The acknowledgement of the first album does not carry over.
      expect(await _acknowledgeOf(queue, album: 'album-1'), 1);
      expect((await adder.step('i1')).reason, 'album_changed');
      expect(server.adds, hasLength(1), reason: 'only the first, refused add');
    });

    test(
      'choose_another_album_keeps_items_already_added_to_the_first_album',
      () async {
        server.albumStatus.remove('album-1');
        await linked('i2');
        expect((await adder.step('i1')).result, AlbumResult.added);
        final added = await row('i1');
        server.albumStatus['album-1'] = 404;
        expect((await adder.step('i2')).reason, 'album_refused');

        await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
        await _acknowledgeOf(queue, album: 'album-2');
        await adder.step('i2');

        expect(await row('i1'), added, reason: 'nothing of it moved');
        expect(server.members['album-1'], {'stube:photos:asset:i1'});
        expect(server.members['album-2'], {'stube:photos:asset:i2'});
      },
    );

    test('choose_another_album_denied_replacement_adds_nothing_and_keeps_the_library_files', () async {
      await adder.step('i1');
      server.albumStatus['album-2'] = 403;
      final before = await row('i1');

      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      await _acknowledgeOf(queue, album: 'album-2');
      final refused = await adder.step('i1');

      expect(refused.reason, 'album_refused');
      var after = await row('i1');
      expect(after.state, 'held');
      expect(after.fileId, before.fileId);
      expect(after.assetId, before.assetId);
      expect(server.members, isEmpty);
      expect((await queue.batch('b1'))!.state, isNot('held'), reason: 'open');

      // Not writable is refused too, and the person can still try another.
      server.listings['album-2'] = const AlbumListing(
        id: 'album-2',
        role: 'viewer',
      );
      await queue.chooseAlbum('b1', albumId: 'album-2', role: 'owner');
      await queue.chooseAlbum('b1', albumId: 'album-3', role: 'owner');
      await _acknowledgeOf(queue, album: 'album-3');
      expect((await adder.step('i1')).reason, 'album_changed');
      after = await row('i1');
      expect((after.state, after.fileId), ('held', before.fileId));
      expect(server.members, isEmpty);
    });
  });
}

Future<int> _acknowledgeOf(
  ImportQueue queue, {
  String album = 'album-1',
  String role = 'owner',
  bool shared = false,
}) => queue.acknowledgeAudience(
  'b1',
  albumId: album,
  role: role,
  shared: shared,
  now: DateTime.utc(2026, 4, 1),
);

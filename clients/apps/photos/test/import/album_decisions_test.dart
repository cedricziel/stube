// What the person can do with a share whose album step is held (photos-share-import
// task 4.4, amendment A25): add anyway (only the audience), choose another album, or
// skip the album. The files are in the library in every case; nothing is uploaded or
// linked again, and nothing reaches an album the live list does not allow.

import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  const one = AlbumListing(id: 'album-1', role: 'owner');
  const two = AlbumListing(id: 'album-2', role: 'owner');

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-album-decisions-');
    file = File('${dir.path}/queue.db');
    a = await Harness.open(
      executor: NativeDatabase(file),
      albumStep: true,
      watchEvery: const Duration(hours: 1),
    );
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  // A share of one file the library already holds, for album-1, whose audience
  // the person has not acknowledged: the album step holds it.
  Future<void> held({
    bool ack = false,
    void Function(Map<String, AlbumListing> listings)? world,
  }) async {
    a.bridge.items = 1;
    a.bridge.declared[0] = 40;
    final decision = await a.intake.confirm(await a.stage());
    expect(decision.adoption, Adoption.adopted);
    await a.rig.queue.chooseAlbum('b1', albumId: 'album-1', role: 'owner');
    if (ack) {
      await a.rig.queue.acknowledgeAudience(
        'b1',
        albumId: 'album-1',
        role: 'owner',
        shared: false,
        now: a.rig.clock,
      );
    }
    a.rig.albums.library[blake3Of(shared(40))] = 'asset-40';
    world?.call(a.rig.albums.listings);
    await a.engine.resumePending();
    await a.engine.whenIdle();
  }

  Future<ImportItemRow> item() async => (await a.rig.queue.items('b1')).single;

  Future<void> idle() => a.engine.whenIdle();

  group('what the row reads', () {
    test('the_hold_says_whether_the_audience_is_what_waits', () async {
      await held();
      final source = ImportRowSource.of(a.engine) as ImportAlbumSource;

      final hold = await source.albumHold('b1');

      expect(hold?.albumId, 'album-1');
      expect(hold?.audience, isTrue);
      final offer = await source.ownAlbums();
      expect(offer?.albums.map((l) => l.id), ['album-1']);
    });

    test('a_missing_album_is_a_hold_without_add_anyway', () async {
      await held(ack: true, world: (l) => l.clear());
      final source = ImportRowSource.of(a.engine) as ImportAlbumSource;

      final hold = await source.albumHold('b1');

      expect(hold?.audience, isFalse);
    });

    test('a_restart_finds_the_held_share_with_its_album_decisions', () async {
      await held();
      await a.crash();
      final b = await Harness.open(
        executor: NativeDatabase(file),
        restartOf: a,
        albumStep: true,
        watchEvery: const Duration(hours: 1),
      );
      addTearDown(b.rig.dispose);
      await b.engine.resumePending();
      await b.engine.whenIdle();
      final source = ImportRowSource.of(b.engine) as ImportAlbumSource;

      expect((await source.albumHold('b1'))?.audience, isTrue);
      expect(await b.engine.skipAlbum('b1'), isTrue);
      await b.engine.whenIdle();
      expect((await b.rig.queue.items('b1')).single.state, 'done');
    });

    test('a_share_that_is_not_held_at_the_album_has_no_hold', () async {
      await held(ack: true);
      final source = ImportRowSource.of(a.engine) as ImportAlbumSource;

      expect(await source.albumHold('b1'), isNull, reason: 'it is done');
    });
  });

  group('add anyway', () {
    test(
      'add_anyway_records_the_audience_as_shown_and_adds_to_the_album',
      () async {
        await held();
        expect((await item()).reason, 'audience_unconfirmed');

        expect(await a.engine.addAnyway('b1', one), isTrue);
        await idle();

        expect((await item()).state, 'done');
        expect(a.rig.albums.adds.map((x) => x.album), ['album-1']);
        final ack = AudienceAck.parse(
          (await a.rig.queue.batch('b1'))!.albumAck!,
        );
        expect(ack?.albumId, 'album-1');
        expect(ack?.shared, isFalse);
        expect(ack?.at, a.rig.clock);
      },
    );

    test(
      'add_anyway_holds_again_when_the_list_changed_after_the_warning',
      () async {
        await held();
        // The person was shown "not shared"; the list says shared by the time they tap.
        a.rig.albums.listings['album-1'] = const AlbumListing(
          id: 'album-1',
          role: 'owner',
          shared: true,
        );

        expect(await a.engine.addAnyway('b1', one), isTrue);
        await idle();

        final row = await item();
        expect(row.state, 'held');
        expect(row.reason, 'audience_changed');
        expect(a.rig.albums.adds, isEmpty);
      },
    );

    test('add_anyway_never_overrides_a_missing_album', () async {
      await held();
      a.rig.albums.listings.clear();

      expect(await a.engine.addAnyway('b1', one), isTrue);
      await idle();

      final row = await item();
      expect(row.state, 'held');
      expect(row.reason, 'album_changed');
      expect(a.rig.albums.adds, isEmpty);
    });

    test(
      'add_anyway_for_another_album_than_the_share_names_is_refused',
      () async {
        await held();

        expect(await a.engine.addAnyway('b1', two), isFalse);
        await idle();

        expect((await a.rig.queue.batch('b1'))!.albumAck, isNull);
        expect((await item()).reason, 'audience_unconfirmed');
        expect(a.rig.albums.adds, isEmpty);
      },
    );
  });

  group('choose another album', () {
    test(
      'choose_another_album_adds_only_to_the_new_album_under_a_new_key',
      () async {
        // The first album went away: the live check holds the item.
        await held(
          ack: true,
          world: (l) => l
            ..remove('album-1')
            ..['album-2'] = two,
        );
        final before = await item();
        expect(before.reason, 'album_changed');
        final uploads = a.server.seen.length;

        expect(await a.engine.chooseAlbum('b1', two), isTrue);
        await idle();

        final after = await item();
        expect(after.state, 'done');
        expect(after.addKey, isNot(before.addKey));
        expect(after.fileId, before.fileId);
        expect(after.assetId, before.assetId);
        expect(a.rig.albums.adds.map((x) => x.album), ['album-2']);
        expect(a.server.seen.length, uploads, reason: 'nothing sent again');
        expect((await a.rig.queue.batch('b1'))!.albumId, 'album-2');
      },
    );

    test('choose_another_album_records_the_audience_it_was_shown_for_the_new_album', () async {
      await held(
        ack: true,
        world: (l) => l
          ..remove('album-1')
          ..['album-2'] = const AlbumListing(
            id: 'album-2',
            role: 'owner',
            shared: true,
          ),
      );
      // The warning shown was the strong one.
      expect(
        await a.engine.chooseAlbum(
          'b1',
          const AlbumListing(id: 'album-2', role: 'owner', shared: true),
        ),
        isTrue,
      );
      await idle();

      final ack = AudienceAck.parse((await a.rig.queue.batch('b1'))!.albumAck!);
      expect(ack?.albumId, 'album-2');
      expect(ack?.shared, isTrue);
      expect((await item()).state, 'done');
    });

    test('a_new_album_that_is_not_writable_holds_the_item_again', () async {
      await held(
        ack: true,
        world: (l) => l
          ..remove('album-1')
          ..['album-2'] = const AlbumListing(id: 'album-2', role: 'viewer'),
      );

      expect(
        await a.engine.chooseAlbum(
          'b1',
          const AlbumListing(id: 'album-2', role: 'viewer'),
        ),
        isTrue,
      );
      await idle();

      final row = await item();
      expect(row.state, 'held');
      expect(row.reason, 'album_changed');
      expect(a.rig.albums.adds, isEmpty);
    });
  });

  group('skip the album', () {
    test('skip_the_album_keeps_the_library_files_and_ends_the_step', () async {
      await held();
      final before = await item();
      final uploads = a.server.seen.length;

      await a.engine.skipAlbum('b1');
      await idle();

      final row = await item();
      expect(row.state, 'done');
      expect(row.reason, 'not_added_to_album');
      expect(row.assetId, before.assetId);
      expect(row.fileId, before.fileId);
      expect((await a.rig.queue.batch('b1'))!.albumId, isNull);
      expect(a.rig.albums.adds, isEmpty);
      expect(a.server.seen.length, uploads);
      expect(a.engine.current('b1')?.phase, ImportPhase.done);
    });

    test('skip_the_album_leaves_files_already_in_the_album_there', () async {
      a.bridge.items = 2;
      a.bridge.declared[0] = 40;
      a.bridge.declared[1] = 41;
      await a.intake.confirm(await a.stage());
      await a.rig.queue.chooseAlbum('b1', albumId: 'album-1', role: 'owner');
      await a.rig.queue.acknowledgeAudience(
        'b1',
        albumId: 'album-1',
        role: 'owner',
        shared: false,
        now: a.rig.clock,
      );
      a.rig.albums.library[blake3Of(shared(40))] = 'asset-40';
      // The second file has no asset yet: its album step waits.
      await a.engine.resumePending();
      await a.engine.whenIdle();
      final rows = await a.rig.queue.items('b1');
      expect(rows.map((r) => r.state), ['done', 'waiting_asset']);

      await a.engine.skipAlbum('b1');
      await idle();

      final after = await a.rig.queue.items('b1');
      expect(after.map((r) => r.state), ['done', 'done']);
      expect(after[0].albumAdded, isTrue);
      expect(after[1].albumAdded, isFalse);
      expect(after[1].reason, 'not_added_to_album');
    });

    test('skip_the_album_survives_a_restart', () async {
      await held();
      await a.engine.skipAlbum('b1');
      await idle();
      await a.crash();

      final b = await Harness.open(
        executor: NativeDatabase(file),
        restartOf: a,
        albumStep: true,
        watchEvery: const Duration(hours: 1),
      );
      addTearDown(b.rig.dispose);
      final out = await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect((await b.rig.queue.items('b1')).single.state, 'done');
      expect(b.rig.albums.adds, isEmpty);
    });
  });
}

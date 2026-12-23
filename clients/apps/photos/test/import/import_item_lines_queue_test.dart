// The line of a file, read from the real queue after the real album calls: what a file the
// library already had, and a new file, say at each step of a share with an album.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_queue.dart';

import 'album_support.dart';
import 'planner_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeAlbums server;
  late AlbumAdder adder;
  final hash = blake3Of(bytesOf(90));
  const asset = 'stube:photos:asset:a1';

  Future<ImportItemReading> reading() async =>
      (await readImportItemLines(queue, 'b1')).single.reading;

  Future<void> albumBatchWithItem() async {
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
  }

  setUp(() async {
    queue = await openQueue(newKey: countingKeys());
    server = FakeAlbums();
    adder = AlbumAdder(
      queue: queue,
      library: server,
      albums: server,
      now: () => DateTime.utc(2026, 4, 1, 12),
      jitter: () => 1,
    );
  });
  tearDown(() => queue.close());

  group('a file the library already had, in a share with an album', () {
    setUp(() async {
      await albumBatchWithItem();
      await queue.decideInLibrary(
        'i1',
        ifCreateKey: (await queue.item('i1'))!.createKey,
        assetId: asset,
      );
    });

    test(
      'before_the_add_nothing_was_uploaded_and_it_goes_in_the_album',
      () async {
        final r = await reading();
        expect(r.status, 'Already in your library');
        expect(r.detail, 'It goes into the album when it is ready.');
        expect(r.waits, isTrue);
        expect((await queue.item('i1'))!.fileId, isNull);
      },
    );

    test('after_the_add_it_is_still_a_file_the_library_had', () async {
      server.library[hash] = asset;
      expect((await adder.step('i1')).result, AlbumResult.added);

      final r = await reading();
      expect(r.status, 'Already in your library');
      expect(r.detail, 'Left out; nothing was uploaded. It is in the album.');
    });

    test(
      'when_the_album_step_ends_it_says_so_and_stays_in_the_library',
      () async {
        final row = (await queue.item('i1'))!;
        await queue.endAlbumStep(
          'i1',
          identity: AlbumIdentity.of(row, await queue.batch('b1')),
          at: AlbumSnapshot.of(row),
          state: 'done',
          reason: 'not_added_to_album',
        );

        final r = await reading();
        expect(r.status, 'Already in your library');
        expect(
          r.detail,
          'Left out; nothing was uploaded. Not added to the album.',
        );
      },
    );
  });

  test('a_new_file_is_added_and_the_album_is_a_second_fact', () async {
    await albumBatchWithItem();
    await queue.decide(
      'i1',
      ifCreateKey: (await queue.item('i1'))!.createKey,
      state: 'linking',
    );
    await queue.recordLinked(
      'i1',
      identity: await queue.identity('i1'),
      fileId: 'stube:files:file:i1',
    );
    expect((await reading()).status, 'Added, preparing');

    server.library[hash] = asset;
    expect((await adder.step('i1')).result, AlbumResult.added);

    final r = await reading();
    expect(r.status, 'Added');
    expect(r.detail, 'In your library and in the album.');
  });
}

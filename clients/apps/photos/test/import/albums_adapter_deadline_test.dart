// The deadline of an album add (design D6) gates the dispatch, once and last: the clock may
// cross it after the step's own look and before the request leaves, and then nothing is sent.

import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/albums_adapter.dart';
import 'package:stube_core/upload.dart';

import 'albums_adapter_support.dart';

void main() {
  late AlbumWorld w;

  setUp(() async {
    w = await AlbumWorld.open();
    w.adderOver(w.albums());
    await w.linked();
  });
  tearDown(() async => w.close());

  List<AlbumRequest> posts() => [
    for (final r in w.wire.seen)
      if (r.method == 'POST') r,
  ];

  // How many times `isCurrent` was asked when the add reached the transport: the last
  // question of the guard is the one right before it, with nothing awaited after.
  Future<int> askedAtDispatch() async {
    final probe = await AlbumWorld.open();
    addTearDown(probe.close);
    probe.adderOver(probe.albums());
    await probe.linked();
    var atPost = -1;
    probe.wire.onRequest = (r, _) {
      if (r.method == 'POST') atPost = probe.asked;
    };
    expect((await probe.adder.step('i1')).result, AlbumResult.added);
    return atPost;
  }

  Future<void> pastTheWait() async {
    w.clock = w.clock.add(AlbumAdder.assetGiveUp);
  }

  group('the clock crosses the deadline after the step looked', () {
    test('at the last look before the transport, nothing is sent', () async {
      final last = await askedAtDispatch();
      w.onAsk = (n) {
        if (n == last) w.clock = w.clock.add(AlbumAdder.assetGiveUp);
      };

      final out = await w.adder.step('i1');

      expect(posts(), isEmpty);
      expect(w.wire.members, isEmpty);
      expect(out.result, AlbumResult.gaveUp);
      expect(out.reason, 'not_added_to_album');
      final row = await w.row();
      expect(
        (row.state, row.reason, row.albumAdded),
        ('done', 'not_added_to_album', false),
      );
    });

    test('an add that was already past its deadline is not sent', () async {
      // The asset is not there yet: the step starts its wait, then the clock passes it.
      final held = Map.of(w.library.library);
      w.library.library.clear();
      expect((await w.adder.step('i1')).result, AlbumResult.waiting);
      w.library.library.addAll(held);
      await pastTheWait();

      final out = await w.adder.step('i1');

      expect(out.result, AlbumResult.gaveUp);
      expect(posts(), isEmpty);
    });

    test('a request sent in time keeps its answer, however late', () async {
      w.wire.onRequest = (r, _) {
        if (r.method == 'POST') w.clock = w.clock.add(AlbumAdder.assetGiveUp);
      };

      final out = await w.adder.step('i1');

      expect(out.result, AlbumResult.added);
      expect(posts(), hasLength(1));
      expect(w.wire.members, {assetOf(1)});
      expect((await w.row()).albumAdded, isTrue);
    });

    // The adapter's own answer when the run stops at the last look while the deadline has
    // also passed: the stop is what is reported (the step then ends as it does for any add
    // that comes back past its deadline).
    Future<int> askedAtDirectDispatch() async {
      final probe = await AlbumWorld.open();
      addTearDown(probe.close);
      var atPost = -1;
      probe.wire.onRequest = (r, _) {
        if (r.method == 'POST') atPost = probe.asked;
      };
      await probe.albums().add(albumGlobal, [
        assetOf(1),
      ], idempotencyKey: 'key-1');
      return atPost;
    }

    test(
      'a run that is no longer current at the last look is stale, not late',
      () async {
        final last = await askedAtDirectDispatch();
        final world = await AlbumWorld.open();
        addTearDown(world.close);
        // The deadline passes at the same last look at which the run stops being current.
        var crossed = false;
        world.onAsk = (n) {
          if (n == last) {
            world.current = false;
            crossed = true;
          }
        };

        final answer = await world.albums().add(
          albumGlobal,
          [assetOf(1)],
          idempotencyKey: 'key-1',
          pastDeadline: () => crossed,
        );

        expect(answer, isA<AlbumAddRejected>());
        expect(
          ((answer as AlbumAddRejected).failure as UploadFailed).kind,
          UploadFailureKind.sessionUnavailable,
        );
        expect(world.wire.seen, isEmpty);
      },
    );

    test(
      'a run cancelled before the last look is cancelled, not late',
      () async {
        final last = await askedAtDirectDispatch();
        final world = await AlbumWorld.open();
        addTearDown(world.close);
        final cancel = Completer<void>();
        var crossed = false;
        world.onAsk = (n) {
          if (n == last - 1) {
            cancel.complete();
            crossed = true;
          }
        };

        final answer = await world
            .albums(cancelled: cancel.future)
            .add(
              albumGlobal,
              [assetOf(1)],
              idempotencyKey: 'key-1',
              pastDeadline: () => crossed,
            );

        expect(answer, isA<AlbumAddRejected>());
        expect(
          ((answer as AlbumAddRejected).failure as UploadFailed).kind,
          UploadFailureKind.cancelled,
        );
        expect(world.wire.seen, isEmpty);
      },
    );
  });

  group('the deadline is the request\'s own', () {
    Future<AlbumAddResponse> add(
      SdkAlbums albums,
      int n,
      bool Function() past,
    ) => albums.add(
      albumGlobal,
      [assetOf(n)],
      idempotencyKey: 'key-$n',
      pastDeadline: past,
    );

    test('overlapping adds on one adapter do not share it', () async {
      for (final firstPast in [true, false]) {
        final world = await AlbumWorld.open();
        addTearDown(world.close);
        final albums = world.albums();
        final release = Completer<void>();
        world.wire.onRequest = (_, _) => release.future;

        final first = add(albums, 1, () => firstPast);
        final second = add(albums, 2, () => !firstPast);
        await Future<void>.delayed(const Duration(milliseconds: 10));
        release.complete();
        final answers = await Future.wait([first, second]);

        expect(answers[firstPast ? 0 : 1], isA<AlbumAddPastDeadline>());
        expect(answers[firstPast ? 1 : 0], isA<AlbumAdded>());
        final sent = [
          for (final r in world.wire.seen)
            if (r.method == 'POST') r,
        ];
        expect(sent, hasLength(1));
        expect((jsonDecode(utf8.decode(sent.single.body)) as Map)['assets'], [
          assetOf(firstPast ? 2 : 1),
        ]);
      }
    });

    test('a deadline that cannot be read sends nothing', () async {
      final albums = w.albums();

      final answer = await albums.add(
        albumGlobal,
        [assetOf(1)],
        idempotencyKey: 'key-1',
        pastDeadline: () => throw StateError(albumSecret),
      );

      expect(answer, isA<AlbumAddRejected>());
      final failure = (answer as AlbumAddRejected).failure;
      expect((failure as UploadFailed).kind, UploadFailureKind.network);
      expect(w.wire.seen, isEmpty);
    });

    test('an add without one is sent as before', () async {
      final answer = await w.albums().add(albumGlobal, [
        assetOf(1),
      ], idempotencyKey: 'key-1');

      expect(answer, isA<AlbumAdded>());
      expect(posts(), hasLength(1));
    });
  });
}

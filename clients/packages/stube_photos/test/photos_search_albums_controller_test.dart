import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

const _own = '018f0f3e-8b2a-7c11-9a4d-000000000001';
const _theirs = '018f0f3e-8b2a-7c11-9a4d-000000000002';
const _unknown = '018f0f3e-8b2a-7c11-9a4d-000000000003';
const _cover = '018f0f3e-8b2a-7c11-9a4d-0000000000c1';
const _anna = 'stube:core:account:018f0f3e-8b2a-7c11-9a4d-00000000a001';

PhotosAlbumSummary _album(
  String id,
  String title, {
  int count = 12,
  String? cover,
  String role = 'owner',
  String? owner,
}) => PhotosAlbumSummary(
  count: count,
  cover: cover,
  description: '',
  id: id,
  owner: owner,
  role: role,
  shared: role != 'owner',
  title: title,
  updatedAt: DateTime.utc(2026),
);

void main() {
  late List<String> asked;
  late int listReads;
  late int nameReads;
  late Future<List<PhotosAlbumHit>> Function(String query) answer;
  late List<PhotosAlbumSummary> lists;
  late Future<Map<String, String>> Function() namesAnswer;
  late PhotosSearchAlbumsController albums;

  setUp(() {
    asked = [];
    listReads = 0;
    nameReads = 0;
    lists = [
      _album(_own, 'Urlaub in Ligurien', cover: 'stube:photos:asset:$_cover'),
      _album(_theirs, 'Urlaub am Meer', count: 1, role: 'viewer', owner: _anna),
    ];
    answer = (query) async => [
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
      const PhotosAlbumHit(albumId: _theirs, title: 'Urlaub am Meer'),
    ];
    namesAnswer = () async => {_anna: 'Anna'};
    albums = PhotosSearchAlbumsController(
      search: (query) {
        asked.add(query);
        return answer(query);
      },
      lists: () async {
        listReads++;
        return lists;
      },
      names: () {
        nameReads++;
        return namesAnswer();
      },
    );
  });

  tearDown(() => albums.dispose());

  test('a_hit_becomes_a_row_with_count_cover_and_sharer', () async {
    await albums.ask('urlaub');

    expect(albums.query, 'urlaub');
    final [first, second] = albums.rows;
    expect(first.id, _own);
    expect(first.title, 'Urlaub in Ligurien');
    expect(first.count, 12);
    expect(first.coverAssetId, _cover);
    expect(first.sharedBy, isNull);
    expect(second.count, 1);
    expect(second.coverAssetId, isNull);
    expect(second.sharedBy, 'Anna');
  });

  test('a_hit_in_neither_list_is_not_shown', () async {
    answer = (_) async => [
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
      const PhotosAlbumHit(albumId: _unknown, title: 'Not mine'),
    ];

    await albums.ask('urlaub');

    expect([for (final row in albums.rows) row.id], [_own]);
  });

  test('a_cover_that_is_not_a_photos_asset_id_is_left_out', () async {
    lists = [_album(_own, 'Urlaub', cover: 'stube:files:file:$_cover')];

    await albums.ask('urlaub');

    expect(albums.rows.single.coverAssetId, isNull);
  });

  test('the_lists_are_read_once_for_many_queries', () async {
    await albums.ask('urlaub');
    await albums.ask('urlaub in');
    await albums.ask('urlaub in lig');

    expect(listReads, 1);
    expect(nameReads, 1);
    expect(asked, ['urlaub', 'urlaub in', 'urlaub in lig']);
  });

  test('a_hit_the_lists_did_not_hold_reads_them_again_once', () async {
    await albums.ask('urlaub');
    lists = [...lists, _album(_unknown, 'Urlaub neu')];
    answer = (_) async => [
      const PhotosAlbumHit(albumId: _unknown, title: 'Urlaub neu'),
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ];

    await albums.ask('urlaub n');

    expect(listReads, 2);
    expect([for (final row in albums.rows) row.id], [_unknown, _own]);
  });

  test('no_names_are_read_for_an_album_of_the_persons_own', () async {
    answer = (_) async => [
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ];

    await albums.ask('urlaub');

    expect(nameReads, 0);
  });

  test('a_name_that_cannot_be_read_only_leaves_the_sharer_out', () async {
    namesAnswer = () async => throw StateError('offline');

    await albums.ask('urlaub');

    expect(albums.rows, hasLength(2));
    expect(albums.rows.last.sharedBy, isNull);
  });

  test('a_failed_part_shows_no_albums_and_says_nothing', () async {
    await albums.ask('urlaub');
    expect(albums.rows, isNotEmpty);
    answer = (_) async => throw const PhotosSearchFailure(
      PhotosSearchFailureKind.unavailable,
      'offline',
    );

    await albums.ask('urlaub in');

    expect(albums.rows, isEmpty);
    expect(albums.query, 'urlaub in');

    answer = (_) async => [
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ];
    lists = const [];
    listReads = 0;
    final failing = PhotosSearchAlbumsController(
      search: (_) async => answer(''),
      lists: () async => throw StateError('lists failed'),
      names: () async => const {},
    );
    addTearDown(failing.dispose);
    await failing.ask('urlaub');
    expect(failing.rows, isEmpty);
  });

  test('the_rows_of_the_last_query_stay_while_the_next_one_loads', () async {
    await albums.ask('urlaub');
    final gate = Completer<List<PhotosAlbumHit>>();
    answer = (_) => gate.future;

    final next = albums.ask('urlaub in');

    expect(albums.rows, hasLength(2));
    expect(albums.loading, isTrue);
    gate.complete([
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ]);
    await next;
    expect(albums.rows, hasLength(1));
    expect(albums.loading, isFalse);
  });

  test('a_late_answer_for_an_older_query_is_dropped', () async {
    final older = Completer<List<PhotosAlbumHit>>();
    final newer = Completer<List<PhotosAlbumHit>>();
    answer = (query) => query == 'urlaub' ? older.future : newer.future;

    final first = albums.ask('urlaub');
    final second = albums.ask('urlaub in');
    newer.complete([
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ]);
    await second;
    older.complete([
      const PhotosAlbumHit(albumId: _theirs, title: 'Urlaub am Meer'),
    ]);
    await first;

    expect([for (final row in albums.rows) row.id], [_own]);
    expect(albums.query, 'urlaub in');
    expect(albums.loading, isFalse);
  });

  test('a_query_that_stale_failed_does_not_clear_a_newer_answer', () async {
    final older = Completer<List<PhotosAlbumHit>>();
    answer = (query) => query == 'urlaub'
        ? older.future
        : Future.value([
            const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
          ]);

    final first = albums.ask('urlaub');
    await albums.ask('urlaub in');
    older.completeError(StateError('closed'));
    await first;

    expect(albums.rows, hasLength(1));
  });

  test(
    'clearing_the_query_clears_the_rows_and_drops_an_answer_on_its_way',
    () async {
      await albums.ask('urlaub');
      final gate = Completer<List<PhotosAlbumHit>>();
      answer = (_) => gate.future;
      final pending = albums.ask('urlaub in');

      albums.clear();
      gate.complete([
        const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
      ]);
      await pending;

      expect(albums.rows, isEmpty);
      expect(albums.query, isEmpty);
      expect(albums.loading, isFalse);
    },
  );

  test('asking_the_same_query_again_sends_nothing', () async {
    await albums.ask('urlaub');
    await albums.ask('urlaub');

    expect(asked, ['urlaub']);
  });

  test('refreshing_reads_the_lists_again_for_the_same_query', () async {
    await albums.ask('urlaub');
    lists = [lists.first];

    await albums.refresh();

    expect(asked, ['urlaub', 'urlaub']);
    expect(listReads, 2);
    expect([for (final row in albums.rows) row.id], [_own]);
  });

  test('refreshing_without_a_query_does_nothing', () async {
    await albums.refresh();

    expect(asked, isEmpty);
    expect(albums.rows, isEmpty);
  });

  test('a_disposed_controller_ignores_a_late_answer', () async {
    final gate = Completer<List<PhotosAlbumHit>>();
    final own = PhotosSearchAlbumsController(
      search: (_) => gate.future,
      lists: () async => lists,
      names: () async => const {},
    );
    final pending = own.ask('urlaub');

    own.dispose();
    gate.complete([
      const PhotosAlbumHit(albumId: _own, title: 'Urlaub in Ligurien'),
    ]);
    await pending;

    expect(own.rows, isEmpty);
  });
}

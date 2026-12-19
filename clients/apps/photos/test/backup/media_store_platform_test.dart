// The MediaStore bridge's Dart half: per-volume enumeration merged newest
// first, identities that carry the volume and its version, and what a volume
// that goes away, changes version or shows a selection does to a scan. The
// bridge is a fake that behaves like the Kotlin side's contract; the real
// channel's messages are pinned in media_store_bridge_test.dart.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_platform.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'support/fake_photo_library_platform.dart';

MediaStoreRow row(
  int id,
  String name, {
  required int added,
  bool video = false,
  int modified = 1772409600,
  int? taken,
}) => MediaStoreRow(
  mediaId: id,
  isVideo: video,
  displayName: name,
  dateAddedSeconds: added,
  dateModifiedSeconds: modified,
  dateTakenMillis: taken,
);

/// What the Kotlin side promises: rows of one volume under the version it was
/// asked about, newest first (`date_added DESC, _id DESC`), or "changed".
final class FakeMediaStore implements MediaStoreBridge {
  FakeMediaStore(this.volumeList, this.rows);

  List<MediaStoreVolume> volumeList;
  final Map<String, List<MediaStoreRow>> rows;
  final List<String> calls = [];

  /// Volume name → how many page calls it answers before its version moves on.
  final Map<String, int> versionChangesAfter = {};
  Object? volumesFailure;

  @override
  Future<List<MediaStoreVolume>> volumes() async {
    calls.add('volumes');
    final failure = volumesFailure;
    if (failure != null) throw failure;
    return volumeList;
  }

  @override
  Future<MediaStorePage> page({
    required String volume,
    required String version,
    required int offset,
    required int limit,
  }) async {
    calls.add('page:$volume:$version:$offset:$limit');
    final left = versionChangesAfter[volume];
    if (left != null) {
      if (left <= 0) return const MediaStoreVolumeChanged();
      versionChangesAfter[volume] = left - 1;
    }
    final listed = volumeList.where((v) => v.name == volume).toList();
    if (listed.isEmpty || listed.single.version != version) {
      return const MediaStoreVolumeChanged();
    }
    final all = [...?rows[volume]]
      ..sort((a, b) {
        final byDate = b.dateAddedSeconds.compareTo(a.dateAddedSeconds);
        return byDate != 0 ? byDate : b.mediaId.compareTo(a.mediaId);
      });
    final end = offset + limit > all.length ? all.length : offset + limit;
    return MediaStoreRows(
      offset >= all.length ? const [] : all.sublist(offset, end),
    );
  }
}

const primary = MediaStoreVolume(name: 'external_primary', version: '1337');
const card = MediaStoreVolume(name: '0A1B-2C3D', version: '77');

String idOf(MediaStoreVolume v, int id) => AndroidMediaIdentity(
  volume: v.name,
  version: v.version,
  mediaId: '$id',
).canonical;

Future<List<PlatformAsset>> all(MediaStorePlatform p, {int size = 2}) async {
  final out = <PlatformAsset>[];
  for (var page = 0; ; page++) {
    final batch = await p.assetPage(page: page, size: size);
    out.addAll(batch);
    if (batch.length < size) return out;
  }
}

void main() {
  late FakePhotoLibraryPlatform permission;

  setUp(() => permission = FakePhotoLibraryPlatform(const []));

  MediaStorePlatform platformOver(FakeMediaStore store) =>
      MediaStorePlatform(store, permissionSource: permission);

  test('volumes_are_merged_newest_first', () async {
    final store = FakeMediaStore(
      [primary, card],
      {
        'external_primary': [
          row(5, 'a.jpg', added: 500),
          row(3, 'c.jpg', added: 300),
          row(1, 'e.jpg', added: 100),
        ],
        '0A1B-2C3D': [row(9, 'b.jpg', added: 400), row(7, 'd.jpg', added: 200)],
      },
    );

    final titles = (await all(platformOver(store))).map((a) => a.title);

    expect(titles, ['a.jpg', 'b.jpg', 'c.jpg', 'd.jpg', 'e.jpg']);
  });

  test('same_media_id_on_two_volumes_has_two_identities', () async {
    final store = FakeMediaStore(
      [primary, card],
      {
        'external_primary': [row(42, 'one.jpg', added: 200)],
        '0A1B-2C3D': [row(42, 'two.jpg', added: 100)],
      },
    );

    final ids = (await all(platformOver(store))).map((a) => a.id).toList();

    expect(ids, [idOf(primary, 42), idOf(card, 42)]);
    expect(ids.toSet(), hasLength(2));
    for (final id in ids) {
      expect(
        LibraryIdentity.parse(id, platform: LibraryPlatform.android),
        isA<AndroidMediaIdentity>(),
      );
    }
  });

  test('identities_are_the_same_on_every_scan', () async {
    final store = FakeMediaStore(
      [card, primary],
      {
        'external_primary': [
          row(2, 'a.jpg', added: 100),
          row(1, 'b.jpg', added: 100),
        ],
        '0A1B-2C3D': [row(2, 'c.jpg', added: 100)],
      },
    );
    final p = platformOver(store);

    final first = (await all(p)).map((a) => a.id).toList();
    final second = (await all(p)).map((a) => a.id).toList();

    expect(second, first);
    expect(first, [idOf(card, 2), idOf(primary, 2), idOf(primary, 1)]);
  });

  test('a_volume_that_is_not_listed_is_not_read', () async {
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [row(1, 'a.jpg', added: 100)],
        '0A1B-2C3D': [row(2, 'gone.jpg', added: 900)],
      },
    );

    final out = await all(platformOver(store));

    expect(out.map((a) => a.title), ['a.jpg']);
    expect(store.calls.where((c) => c.contains('0A1B')), isEmpty);
  });

  test('a_volume_without_a_readable_version_is_unavailable', () async {
    final store = FakeMediaStore(
      [primary, const MediaStoreVolume(name: '0A1B-2C3D', version: '')],
      {
        'external_primary': [row(1, 'a.jpg', added: 100)],
        '0A1B-2C3D': [row(2, 'b.jpg', added: 900)],
      },
    );

    expect((await all(platformOver(store))).map((a) => a.title), ['a.jpg']);
    expect(store.calls.where((c) => c.contains('0A1B')), isEmpty);
  });

  test('a_volume_whose_version_changes_mid_scan_is_abandoned', () async {
    final store = FakeMediaStore(
      [primary, card],
      {
        'external_primary': [
          for (var i = 6; i >= 1; i--) row(i, 'p$i.jpg', added: i * 10),
        ],
        '0A1B-2C3D': [
          for (var i = 6; i >= 1; i--)
            row(100 + i, 'c$i.jpg', added: i * 10 + 5),
        ],
      },
    )..versionChangesAfter['0A1B-2C3D'] = 1;

    final out = await all(platformOver(store), size: 2);

    // The card answered its first page under version 77 only. Rows read under
    // that version stay as they were identified; nothing is read from it
    // after the change, and the other volume carries on to its end.
    final fromCard = out.where((a) => a.id.startsWith('a1:0A1B-2C3D')).length;
    expect(fromCard, 2);
    expect(
      out.where((a) => a.id.startsWith('a1:external_primary:1337')),
      hasLength(6),
    );
  });

  test('a_selection_lists_only_what_the_store_returns', () async {
    // Limited access: the store itself returns only the selected items, so the
    // platform has nothing to filter and nothing to widen.
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [row(8, 'picked.jpg', added: 100)],
      },
    );

    expect((await all(platformOver(store))).map((a) => a.title), [
      'picked.jpg',
    ]);
  });

  test('rows_without_a_usable_id_are_left_out', () async {
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [
          row(0, 'zero.jpg', added: 300),
          row(-4, 'negative.jpg', added: 200),
          row(1, 'ok.jpg', added: 100),
        ],
      },
    );

    expect((await all(platformOver(store), size: 5)).map((a) => a.title), [
      'ok.jpg',
    ]);
  });

  test('fields_map_to_the_platform_asset', () async {
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [
          row(
            1,
            'clip.mp4',
            added: 1772323200,
            video: true,
            modified: 1772409600,
            taken: 1772300000000,
          ),
          row(2, 'still.jpg', added: 1772000000, modified: 0),
        ],
      },
    );

    final out = await all(platformOver(store), size: 5);

    expect(out[0].kind, LibraryKind.video);
    expect(out[0].modifiedAt, DateTime.utc(2026, 3, 2));
    expect(
      out[0].createdAt,
      DateTime.fromMillisecondsSinceEpoch(1772300000000, isUtc: true),
    );
    expect(out[0].isLivePhoto, isFalse);
    expect(out[1].kind, LibraryKind.photo);
    expect(
      out[1].modifiedAt,
      DateTime.fromMillisecondsSinceEpoch(0, isUtc: true),
    );
    expect(
      out[1].createdAt,
      DateTime.fromMillisecondsSinceEpoch(1772000000 * 1000, isUtc: true),
    );
  });

  test('pages_continue_in_order_and_an_earlier_page_restarts', () async {
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [
          for (var i = 5; i >= 1; i--) row(i, 'p$i.jpg', added: i),
        ],
      },
    );
    final p = platformOver(store);

    expect((await p.assetPage(page: 0, size: 2)).map((a) => a.title), [
      'p5.jpg',
      'p4.jpg',
    ]);
    expect((await p.assetPage(page: 1, size: 2)).map((a) => a.title), [
      'p3.jpg',
      'p2.jpg',
    ]);
    expect((await p.assetPage(page: 0, size: 2)).map((a) => a.title), [
      'p5.jpg',
      'p4.jpg',
    ]);
    expect((await p.assetPage(page: 2, size: 2)).map((a) => a.title), [
      'p1.jpg',
    ]);
    expect(await p.assetPage(page: 3, size: 2), isEmpty);
  });

  test('a_resumed_scan_does_not_re_read_pages_it_already_has', () async {
    final store = FakeMediaStore(
      [primary],
      {
        'external_primary': [
          for (var i = 6; i >= 1; i--) row(i, 'p$i.jpg', added: i),
        ],
      },
    );
    final p = platformOver(store);

    await p.assetPage(page: 0, size: 3);
    await p.assetPage(page: 1, size: 3);

    expect(store.calls.where((c) => c == 'volumes'), hasLength(1));
    expect(store.calls, [
      'volumes',
      'page:external_primary:1337:0:3',
      'page:external_primary:1337:3:3',
    ]);
  });

  test('the_permission_is_the_permission_sources_and_never_prompts', () async {
    permission.state = PlatformPermission.limited;
    final p = platformOver(FakeMediaStore([primary], const {}));

    expect(await p.permission(), PlatformPermission.limited);
    expect(permission.calls, ['permission']);
  });

  test('a_bridge_failure_reaches_the_source_as_a_platform_failure', () async {
    permission.state = PlatformPermission.authorized;
    final store = FakeMediaStore([primary], const {})
      ..volumesFailure = StateError('/storage/emulated/0/DCIM/private.jpg');
    final source = PhotoManagerLibrarySource(platformOver(store));

    await expectLater(
      source.assets().toList(),
      throwsA(
        isA<LibraryPlatformFailed>()
            .having((e) => e.causeType, 'causeType', 'StateError')
            .having((e) => e.toString(), 'text', isNot(contains('private'))),
      ),
    );
  });

  test(
    'assets_arrive_through_the_library_source_with_the_identity_as_local_id',
    () async {
      permission.state = PlatformPermission.authorized;
      final store = FakeMediaStore(
        [primary, card],
        {
          'external_primary': [row(1, 'IMG_1.jpg', added: 100)],
          '0A1B-2C3D': [row(1, 'IMG_2.jpg', added: 200)],
        },
      );
      final source = PhotoManagerLibrarySource(
        platformOver(store),
        pageSize: 1,
      );

      final assets = await source.assets().toList();

      expect(assets.map((a) => a.originalName), ['IMG_2.jpg', 'IMG_1.jpg']);
      expect(assets.map((a) => a.localId), [idOf(card, 1), idOf(primary, 1)]);
    },
  );
}

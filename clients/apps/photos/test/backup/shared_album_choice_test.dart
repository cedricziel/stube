// Ticked iCloud Shared Albums (mobile-apps 46.1, A37): saved beside the albums, listed after the
// library, and nothing at all while none is ticked.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/covered_library.dart';
import 'package:photos/backup/library_source.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');

LibraryAsset _asset(String id, [DateTime? takenAt]) => LibraryAsset(
  localId: id,
  kind: LibraryKind.photo,
  originalName: '$id.jpg',
  modifiedAt: DateTime.utc(2026, 1, 1),
  takenAt: takenAt,
);

final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  _Library({this.shared = const {}, this.level = LibraryAccess.full});

  final LibraryAccess level;

  final library = [_asset('b'), _asset('a')];
  final Map<String, List<LibraryAsset>> shared;
  int sharedAsked = 0;

  @override
  Future<LibraryAccess> access() async => level;

  @override
  Stream<LibraryAsset> assets() => Stream.fromIterable(library);

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  Future<LibraryAsset?> named(String localId) async => null;

  @override
  Stream<List<int>> open(String localId, String resource) =>
      const Stream.empty();

  @override
  Future<List<LibraryAlbum>> albums() async => const [];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {
    if (albumIds.contains('camera')) 'a',
  };

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async {
    sharedAsked++;
    return [
      for (final MapEntry(:key, :value) in shared.entries)
        LibraryAlbum(id: key, name: key, count: value.length),
    ];
  }

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) {
    sharedAsked++;
    final seen = <String>{};
    return Stream.fromIterable([
      for (final id in albumIds)
        for (final asset in shared[id] ?? const <LibraryAsset>[])
          if (seen.add(asset.localId)) LibraryListing.of(asset),
    ]);
  }
}

void main() {
  late Directory dir;

  Map<String, Object?> saved() =>
      jsonDecode(File('${dir.path}/backup-setup.json').readAsStringSync())
          as Map<String, Object?>;

  Future<List<String>> listed(LibrarySource source) =>
      source.listing().map((a) => a.localId).toList();

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('shared');
    await File('${dir.path}/backup-setup.json').writeAsString(
      jsonEncode({
        'version': 1,
        'state': 'complete',
        'server': _scope.server,
        'account': _scope.account,
        'deviceId': 'dev-1',
        'deviceName': 'Phone',
        'household': 'h1',
        'policy': {
          'cellular': 'never',
          'pauseOnBatterySaver': true,
          'onlyWhileCharging': false,
          'includeVideos': true,
        },
        'since': null,
        'confirmedAt': 0,
      }),
    );
  });
  tearDown(() => dir.delete(recursive: true));

  test('no_shared_album_ticked_changes_nothing', () async {
    final library = _Library(
      shared: {
        'trip': [_asset('s')],
      },
    );

    for (final shared in [null, <String>{}]) {
      final setup = await writeAlbumChoice(
        dir,
        _scope,
        null,
        sharedAlbums: shared,
      );
      expect(setup.sharedAlbums, isNull);
      expect(saved(), isNot(contains('sharedAlbums')));
      expect(saved()['version'], 1);
      expect(
        identical(coveredLibrary(library, sharedAlbums: shared), library),
        isTrue,
      );
    }
    final picked = coveredLibrary(library, albums: {'camera'});
    expect(await listed(picked), ['a']);
    expect(await assetsOfAlbums(library, {'camera'}), {'a'});
    expect(library.sharedAsked, 0);
  });

  test('shared_items_follow_the_library', () async {
    final library = _Library(
      shared: {
        'trip': [_asset('s2'), _asset('s1', DateTime.utc(2020))],
        'other': [_asset('x')],
      },
    );

    expect(await listed(coveredLibrary(library, sharedAlbums: {'trip'})), [
      'b',
      'a',
      's2',
      's1',
    ]);
    expect(
      await listed(
        coveredLibrary(library, albums: {'camera'}, sharedAlbums: {'trip'}),
      ),
      ['a', 's2', 's1'],
    );
    // Only a shared album: nothing of the library.
    expect(
      await listed(coveredLibrary(library, albums: {}, sharedAlbums: {'trip'})),
      ['s2', 's1'],
    );
    // The start day holds for them as for anything else.
    expect(
      await listed(
        coveredLibrary(
          library,
          since: DateTime.utc(2025),
          albums: {},
          sharedAlbums: {'trip'},
        ),
      ),
      ['s2'],
    );
    expect(await assetsOfAlbums(library, {'camera'}, sharedAlbums: {'trip'}), {
      'a',
      's2',
      's1',
    });
  });

  test('all_photos_covers_every_shared_album', () async {
    final library = _Library(
      shared: {
        'trip': [_asset('s1')],
      },
    );
    final setup = await writeAlbumChoice(dir, _scope, null);
    expect(setup.coveredShared, everySharedAlbum);
    final covered = coveredLibrary(library, sharedAlbums: setup.coveredShared);
    expect(await listed(covered), ['b', 'a', 's1']);

    // One the person joins later needs no new choice.
    library.shared['party'] = [_asset('p1')];
    expect(await listed(covered), ['b', 'a', 's1', 'p1']);
    expect(await assetsStillShared(library, setup.coveredShared!), {
      's1',
      'p1',
    });
  });

  test('selected_albums_cover_only_the_ticked_shared_ones', () async {
    final none = await writeAlbumChoice(dir, _scope, {'camera'});
    expect(none.coveredShared, isNull);
    final one = await writeAlbumChoice(
      dir,
      _scope,
      {'camera'},
      sharedAlbums: {'trip'},
    );
    expect(one.coveredShared, {'trip'});
  });

  test('an_older_reader_never_backs_up_more', () async {
    // An older build ignores 'sharedAlbums' and reads the rest as below.
    await writeAlbumChoice(dir, _scope, null, sharedAlbums: {'trip'});
    expect(saved()['version'], 1);
    expect(saved(), isNot(contains('albums')));

    await writeAlbumChoice(dir, _scope, {'camera'}, sharedAlbums: {'trip'});
    expect(saved()['version'], 3);
    expect(saved()['albums'], ['camera']);

    // Version 3 with no album is one it refuses, so it backs up nothing.
    final only = await writeAlbumChoice(
      dir,
      _scope,
      {},
      sharedAlbums: {'trip'},
    );
    expect(saved()['version'], 3);
    expect(saved()['albums'], isEmpty);
    expect(only.albums, isEmpty);
    expect(only.sharedAlbums, {'trip'});

    // Other changes keep the ticks.
    final off = await writeBackupOff(dir, _scope, off: true);
    expect(off.sharedAlbums, {'trip'});
  });

  test('shared_albums_that_cannot_be_read_are_not_empty', () async {
    final trip = {
      'trip': [_asset('s')],
    };
    for (final library in [
      _Library(shared: trip, level: LibraryAccess.denied),
      _Library(shared: trip, level: LibraryAccess.limited),
      // The phone answers with no shared album at all.
      _Library(),
    ]) {
      await expectLater(
        assetsOfSharedAlbums(library, {'trip'}),
        throwsA(isA<LibraryPlatformFailed>()),
      );
      // What is only left out of a run is not an error.
      expect(await assetsOfAlbums(library, {}, sharedAlbums: {'x'}), isEmpty);
    }
    // One of two is gone and the other answers: that is a listing.
    expect(await assetsOfSharedAlbums(_Library(shared: trip), {'trip', 'x'}), {
      's',
    });
  });

  test('a_choice_of_nothing_is_refused', () async {
    await expectLater(writeAlbumChoice(dir, _scope, {}), throwsArgumentError);
    final json = saved()
      ..['version'] = 3
      ..['albums'] = <String>[];
    await File('${dir.path}/backup-setup.json').writeAsString(jsonEncode(json));
    await expectLater(
      readBackupSetup(dir, _scope),
      throwsA(isA<BackupSetupUnreadable>()),
    );
  });
}

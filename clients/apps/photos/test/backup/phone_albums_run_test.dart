// Which phone albums go to Stube after a backup (mobile-apps A36, 44.6), as the saved choices say.
// No platform and no server.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:photos/backup/foreground_backup.dart' show backupLockFile;
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/phone_albums_run.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');

final class _Library implements LibraryAlbumSource, SharedAlbumSource {
  final contents = <String, Set<String>>{
    'camera': {'l1'},
    'trips': {'l2'},
    'empty': {},
  };

  /// The groups the phone puts together by itself.
  var automatic = <String>{};

  @override
  Future<List<LibraryAlbum>> albums() async => [
    for (final MapEntry(:key, :value) in contents.entries)
      LibraryAlbum(
        id: key,
        name: key,
        count: value.length,
        automatic: automatic.contains(key),
      ),
  ];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {
    for (final id in albumIds) ...?contents[id],
  };

  @override
  Future<LibraryAccess> access() async => LibraryAccess.full;

  /// The phone's ids of the shared album and of the photo in it.
  var partyId = 'party';
  var partyPhoto = 's1';

  @override
  Future<List<LibraryAlbum>> sharedAlbums() async => [
    LibraryAlbum(id: partyId, name: 'party', count: 1),
    const LibraryAlbum(id: 'other', name: 'other', count: 1),
  ];

  @override
  Stream<LibraryListing> sharedListing(Set<String> albumIds) =>
      Stream.fromIterable([
        if (albumIds.contains(partyId))
          LibraryListing(
            localId: partyPhoto,
            kind: LibraryKind.photo,
            modifiedAt: DateTime.utc(2026),
            resources: const ['photo'],
          ),
      ]);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _Stube implements PhoneAlbumRemote {
  final albums = <String, Set<String>>{};
  var requests = 0;

  /// How many lookups answer that the server has not processed anything.
  var unprocessed = 0;

  @override
  Future<Set<String>> ownedIds() async => {...albums.keys};

  @override
  Future<Set<String>> ownedTitles() async {
    requests++;
    return albums.keys.toSet();
  }

  @override
  Future<String> create(String title, {required String key}) async {
    requests++;
    albums[title] = {};
    return title;
  }

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async {
    requests++;
    if (unprocessed > 0) {
      unprocessed--;
      return {};
    }
    return {for (final hash in blake3) hash: 'asset-$hash'};
  }

  @override
  Future<Set<String>?> add(String albumId, List<String> assetIds) async {
    requests++;
    albums[albumId]!.addAll(assetIds);
    return assetIds.toSet();
  }
}

void main() {
  late Directory dir;
  late _Library library;
  late _Stube stube;
  late Map<String, String> uploaded;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('phone-albums-run');
    library = _Library();
    stube = _Stube();
    uploaded = {'l1': 'h1', 'l2': 'h2'};
  });
  tearDown(() => dir.deleteSync(recursive: true));

  void chosen(List<String>? albums, {bool off = false, List<String>? shared}) =>
      File('${dir.path}/backup-setup.json').writeAsStringSync(
        jsonEncode({
          'version': off ? 4 : (albums == null ? 1 : 3),
          'state': 'complete',
          'server': _scope.server,
          'account': _scope.account,
          'deviceId': 'dev-1',
          'deviceName': 'Pixel',
          'household': 'h1',
          'policy': {
            'cellular': 'never',
            'pauseOnBatterySaver': true,
            'onlyWhileCharging': false,
            'includeVideos': true,
          },
          'since': null,
          'confirmedAt': 0,
          'albums': ?albums,
          'sharedAlbums': ?shared,
          if (off) 'off': true,
          if (off) 'resumeAutomatic': false,
        }),
      );

  Future<void> appear({bool Function()? stopped}) => appearPhoneAlbums(
    durable: dir,
    scope: _scope,
    source: library,
    uploaded: () async => uploaded,
    deviceName: 'Pixel',
    remote: stube,
    stopped: stopped ?? () => false,
  );

  Future<void> choose({required bool on}) =>
      PhoneAlbumRecord.of(dir).setEnabled(on: on);

  test('names the albums that backup fills', () async {
    void made() => File('${dir.path}/phone-albums.json').writeAsStringSync(
      jsonEncode({
        'version': 1,
        'albums': {
          for (final (phone, album, gone) in [
            ('camera', 'stube:photos:album:1', false),
            ('trips', 'stube:photos:album:2', false),
            ('lost', 'stube:photos:album:3', true),
          ])
            phone: {
              'key': phone,
              'title': phone,
              'album': album,
              'gone': gone,
              'added': <String>[],
              'assets': <String>[],
            },
        },
      }),
    );
    Future<Set<String>> fed() =>
        albumsFedByBackup(dir, _scope, source: library);

    made();
    expect(await fed(), isEmpty, reason: 'no backup set up');

    chosen(['camera', 'lost']);
    expect(await fed(), {'stube:photos:album:1'});

    chosen(null);
    expect(await fed(), isEmpty, reason: 'all photos: off unless chosen');
    await choose(on: true);
    expect(await fed(), {'stube:photos:album:1', 'stube:photos:album:2'});

    chosen(null, off: true);
    expect(await fed(), isEmpty, reason: 'backup is off');
  });

  test('unreadable_album_record_is_not_an_empty_result', () async {
    chosen(['camera']);
    File('${dir.path}/phone-albums.json').writeAsStringSync('not json');
    await expectLater(
      albumsFedByBackup(dir, _scope, source: library),
      throwsA(isA<PhoneAlbumsUnreadable>()),
    );
  });

  test(
    'with all photos a shared album gone from the phone is not filled',
    () async {
      File('${dir.path}/phone-albums.json').writeAsStringSync(
        jsonEncode({
          'version': 1,
          'albums': {
            for (final (phone, album) in [
              ('camera', 'stube:photos:album:1'),
              ('party', 'stube:photos:album:2'),
              ('other', 'stube:photos:album:3'),
              ('left', 'stube:photos:album:4'),
            ])
              phone: {
                'key': phone,
                'title': phone,
                'album': album,
                'gone': false,
                'added': <String>[],
                'assets': <String>[],
              },
          },
        }),
      );
      await choose(on: true);
      chosen(null);

      expect(await albumsFedByBackup(dir, _scope, source: library), {
        'stube:photos:album:1',
        'stube:photos:album:2',
        'stube:photos:album:3',
      });
    },
  );

  test('only the selected albums appear', () async {
    chosen(['camera']);

    await appear();

    expect(stube.albums, {
      'camera': {'asset-h1'},
    });
  });

  test('all_photos_creates_every_album_shared_ones_too', () async {
    chosen(null);
    uploaded['s1'] = 'h3';

    await appear();
    expect(stube.requests, 0, reason: 'off with all photos');

    await choose(on: true);
    await appear();

    expect(stube.albums.keys, ['camera', 'trips', 'party']);
  });

  test('a ticked shared album appears like a selected one', () async {
    chosen([], shared: ['party']);

    await appearPhoneAlbums(
      durable: dir,
      scope: _scope,
      source: library,
      uploaded: () async => {'s1': 'h3'},
      deviceName: 'Pixel',
      remote: stube,
      stopped: () => false,
    );

    expect(stube.albums, {
      'party': {'asset-h3'},
    });
  });

  test('a shared album with a new id fills the album it had', () async {
    chosen(null);
    await choose(on: true);
    uploaded['s1'] = 'h3';
    await appear();

    library
      ..partyId = 'party-again'
      ..partyPhoto = 's1-again';
    uploaded['s1-again'] = 'h3';
    await appear();

    expect(stube.albums.keys, ['camera', 'trips', 'party']);
  });

  test('an automatic group never becomes an album', () async {
    library.automatic = {'trips'};
    chosen(null);
    await choose(on: true);
    await appear();
    expect(stube.albums.keys, ['camera']);

    // Not when it is picked either.
    chosen(['trips']);
    await appear();
    expect(stube.albums.keys, ['camera']);
  });

  test('turning_it_off_deletes_nothing', () async {
    chosen(['camera']);
    await appear();
    final requests = stube.requests;

    await choose(on: false);
    library.contents['camera'] = {'l1', 'l2'};
    await appear();

    expect(stube.requests, requests);
    expect(stube.albums, {
      'camera': {'asset-h1'},
    });
  });

  test('a backup that is turned off or stopped sends nothing', () async {
    chosen(['camera'], off: true);
    await appear();
    chosen(['camera']);
    await appear(stopped: () => true);
    File('${dir.path}/backup-setup.json').deleteSync();
    await appear();

    expect(stube.requests, 0);
  });

  group('looking again for what the server had not processed', () {
    final waits = <Duration>[];
    setUp(() {
      waits.clear();
      chosen(['camera']);
    });

    Future<void> look({
      Map<String, String> missing = const {'l1': 'h1'},
      Completer<void>? stop,
      Future<void> Function(Duration)? sleep,
    }) => lookAgainForPhoneAlbums(
      durable: dir,
      scope: _scope,
      source: library,
      missing: missing,
      chosen: const {'camera'},
      deviceName: 'Pixel',
      remote: stube,
      stop: (stop ?? Completer<void>()).future,
      stopped: () => false,
      sleep: sleep ?? (wait) async => waits.add(wait),
    );

    test('found at the second look', () async {
      stube.unprocessed = 1;

      await look();

      expect(waits.map((w) => w.inSeconds), [5, 10]);
      expect(stube.albums, {
        'camera': {'asset-h1'},
      });
    });

    test('never found: it ends and the next run adds it', () async {
      stube.unprocessed = 3;

      await look();

      expect(waits.map((w) => w.inSeconds), [5, 10, 20]);
      expect(stube.albums, isEmpty);

      await appear();
      expect(stube.albums['camera'], {'asset-h1'});
    });

    test('nothing missing: no wait and no request', () async {
      await look(missing: const {});

      expect(waits, isEmpty);
      expect(stube.requests, 0);
    });

    test('stopped while waiting: no request after it', () async {
      final stop = Completer<void>();

      await look(
        stop: stop,
        sleep: (_) {
          stop.complete();
          return Completer<void>().future;
        },
      );

      expect(stube.requests, 0);
    });

    test('a changed album choice ends it', () async {
      chosen(['trips']);

      await look();

      expect((waits.length, stube.requests), (1, 0));
    });

    test('another run holds the lock: it is left to that run', () async {
      final run = (await BackupRun.tryStart(backupLockFile(dir)))!;
      addTearDown(run.finish);

      await look();

      expect(stube.requests, 0);
    });
  });
}

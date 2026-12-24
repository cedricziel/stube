// Which phone albums go to Stube after a backup (mobile-apps A36, 44.6), as the saved choices say.
// No platform and no server.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/phone_albums.dart';
import 'package:photos/backup/phone_albums_run.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');

final class _Library implements LibraryAlbumSource {
  final contents = <String, Set<String>>{
    'camera': {'l1'},
    'trips': {'l2'},
    'empty': {},
  };

  @override
  Future<List<LibraryAlbum>> albums() async => [
    for (final MapEntry(:key, :value) in contents.entries)
      LibraryAlbum(id: key, name: key, count: value.length),
  ];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {
    for (final id in albumIds) ...?contents[id],
  };

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _Stube implements PhoneAlbumRemote {
  final albums = <String, Set<String>>{};
  var requests = 0;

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

  setUp(() {
    dir = Directory.systemTemp.createTempSync('phone-albums-run');
    library = _Library();
    stube = _Stube();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  void chosen(List<String>? albums, {bool off = false}) =>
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
          if (off) 'off': true,
          if (off) 'resumeAutomatic': false,
        }),
      );

  Future<void> appear({bool Function()? stopped}) => appearPhoneAlbums(
    durable: dir,
    scope: _scope,
    source: library,
    uploaded: () async => {'l1': 'h1', 'l2': 'h2'},
    deviceName: 'Pixel',
    remote: stube,
    stopped: stopped ?? () => false,
  );

  Future<void> choose({required bool on}) =>
      PhoneAlbumRecord.of(dir).setEnabled(on: on);

  test('only the selected albums appear', () async {
    chosen(['camera']);

    await appear();

    expect(stube.albums, {
      'camera': {'asset-h1'},
    });
  });

  test('all_photos_creates_every_album_that_is_not_shared', () async {
    // Cloud-shared albums are not listed by the phone's library source at all.
    chosen(null);

    await appear();
    expect(stube.requests, 0, reason: 'off with all photos');

    await choose(on: true);
    await appear();

    expect(stube.albums.keys, ['camera', 'trips']);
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
}

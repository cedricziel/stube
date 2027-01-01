// Phone albums as albums in Stube (mobile-apps A36, 44.6): created once, only added to, never
// renamed, and not made again after the person deletes one. No platform and no server.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/phone_albums.dart';

final class _Stube implements PhoneAlbumRemote {
  final albums = <String, ({String title, Set<String> assets})>{};
  final held = <String, String>{'h1': 'a1', 'h2': 'a2', 'h3': 'a3'};
  final created = <String>[];
  final _byKey = <String, String>{};
  var loseNextAnswer = false;

  /// The next creation never arrives.
  var failNextCreation = false;

  /// Run inside the next creation, as a press in the settings during a sync.
  Future<void> Function()? whileCreating;
  var adds = 0;
  final keys = <String>[];

  @override
  Future<Set<String>> ownedIds() async => {...albums.keys};

  @override
  Future<Set<String>> ownedTitles() async => {
    for (final album in albums.values) album.title,
  };

  @override
  Future<String> create(String title, {required String key}) async {
    keys.add(key);
    if (failNextCreation) {
      failNextCreation = false;
      throw const SocketException('unreachable');
    }
    final id = _byKey.putIfAbsent(key, () {
      final id = 'album-${albums.length + 1}';
      albums[id] = (title: title, assets: <String>{});
      created.add(title);
      return id;
    });
    if (loseNextAnswer) {
      loseNextAnswer = false;
      throw const SocketException('lost');
    }
    await whileCreating?.call();
    return id;
  }

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async => {
    for (final hash in blake3) hash: ?held[hash],
  };

  @override
  Future<Set<String>?> add(String albumId, List<String> assetIds) async {
    adds++;
    final album = albums[albumId];
    if (album == null) return null;
    album.assets.addAll(assetIds);
    return assetIds.toSet();
  }
}

PhoneAlbumContents _camera(Set<String> assets, {String name = 'Camera'}) =>
    PhoneAlbumContents(id: 'p-camera', name: name, assetIds: assets);

void main() {
  late Directory dir;
  late _Stube stube;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('phone-albums');
    stube = _Stube();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  PhoneAlbumRecord record() =>
      PhoneAlbumRecord(File('${dir.path}/phone-albums.json'));

  Future<void> sync(
    List<PhoneAlbumContents> albums, {
    Map<String, String> uploaded = const {'l1': 'h1', 'l2': 'h2'},
    Set<String>? onPhone,
  }) => PhoneAlbumSync(
    record: record(),
    remote: stube,
    deviceName: 'Test phone',
    wanted: () => record().enabled(selected: true),
  ).sync(albums, uploaded, onPhone: onPhone);

  test('setting_is_on_for_selected_and_off_for_all', () async {
    expect(await record().enabled(selected: true), isTrue);
    expect(await record().enabled(selected: false), isFalse);

    await record().setEnabled(on: false);
    expect(await record().enabled(selected: true), isFalse);
    await record().setEnabled(on: true);
    expect(await record().enabled(selected: false), isTrue);
  });

  test(
    'switched off during a sync it stays off and nothing more is sent',
    () async {
      stube.whileCreating = () => record().setEnabled(on: false);

      await sync([
        _camera({'l1'}),
      ]);

      expect(await record().enabled(selected: true), isFalse);
      expect(stube.adds, 0);

      // On again, it goes on with the album it made.
      stube.whileCreating = null;
      await record().setEnabled(on: true);
      await sync([
        _camera({'l1'}),
      ]);
      expect(stube.created, ['Camera']);
      expect(stube.albums['album-1']!.assets, {'a1'});
    },
  );

  test('album_is_created_once_and_only_added_to', () async {
    await sync([
      _camera({'l1'}),
    ]);
    await sync([
      _camera({'l2'}),
    ]);

    expect(stube.created, ['Camera']);
    expect(stube.albums['album-1']!.assets, {'a1', 'a2'});
  });

  test('an album without a backed-up photo is not created', () async {
    await sync([
      _camera({'not-uploaded'}),
    ]);

    expect(stube.created, isEmpty);
  });

  test('a lost answer to the creation makes no second album', () async {
    stube.loseNextAnswer = true;
    await expectLater(
      sync([
        _camera({'l1'}),
      ]),
      throwsA(isA<SocketException>()),
    );

    await sync([
      _camera({'l1'}),
    ]);

    expect(stube.created, ['Camera']);
    expect(stube.albums['album-1']!.assets, {'a1'});
  });

  test('a record still waiting for its album goes on with its key', () async {
    File('${dir.path}/phone-albums.json').writeAsStringSync(
      '{"version":1,"albums":{"p-camera":{"key":"kept-key","title":"Camera",'
      '"album":null,"gone":false,"added":[],"assets":[]}}}',
    );

    await sync([
      _camera({'l1'}),
    ]);

    expect(stube.keys, ['kept-key']);
    expect(stube.albums['album-1']!.assets, {'a1'});
  });

  test('taken_name_gets_the_device_in_brackets', () async {
    stube.albums['theirs'] = (title: 'Camera', assets: <String>{});

    await sync([
      _camera({'l1'}),
    ]);

    expect(stube.created, ['Camera (Test phone)']);
    expect(stube.albums['theirs']!.assets, isEmpty);
  });

  PhoneAlbumContents holiday(String id, String asset) =>
      PhoneAlbumContents(id: id, name: 'Holiday', assetIds: {asset});

  test('two phone albums with one name: the second ends in (2)', () async {
    await sync([holiday('p1', 'l1'), holiday('p2', 'l2')]);

    expect(stube.created, ['Holiday', 'Holiday (2)']);
  });

  test('one name, taken on Stube too: two different titles', () async {
    stube.albums['theirs'] = (title: 'Holiday', assets: <String>{});

    await sync([holiday('p1', 'l1'), holiday('p2', 'l2')]);

    expect(stube.created, ['Holiday (Test phone)', 'Holiday (Test phone) (2)']);
  });

  test('a title waiting for its album is not given away', () async {
    stube.failNextCreation = true;
    await expectLater(
      sync([holiday('p1', 'l1')]),
      throwsA(isA<SocketException>()),
    );

    await sync([holiday('p2', 'l2'), holiday('p1', 'l1')]);

    expect(stube.created, ['Holiday (2)', 'Holiday']);
  });

  test('a name too long for Stube is cut, the device kept', () async {
    final long = 'x' * 300;
    stube.albums['theirs'] = (title: 'x' * 200, assets: <String>{});

    await sync([
      _camera({'l1'}, name: long),
    ]);

    expect(stube.created.single, '${'x' * 187} (Test phone)');
  });

  test('a copy of a removed photo does not bring it back', () async {
    await sync([
      _camera({'l1'}),
    ]);
    stube.albums['album-1']!.assets.clear();
    final adds = stube.adds;

    // l3 has the bytes of l1: the same photo in Stube.
    await sync(
      [
        _camera({'l1', 'l3'}),
      ],
      uploaded: const {'l1': 'h1', 'l3': 'h1'},
    );
    await sync(
      [
        _camera({'l1', 'l3'}),
      ],
      uploaded: const {'l1': 'h1', 'l3': 'h1'},
    );

    expect(stube.albums['album-1']!.assets, isEmpty);
    expect(stube.adds, adds);
  });

  test('a record with an entry that is not text is unreadable', () async {
    await sync([
      _camera({'l1'}),
    ]);
    final file = File('${dir.path}/phone-albums.json');
    file.writeAsStringSync(
      file.readAsStringSync().replaceFirst('["l1"]', '[123]'),
    );

    await expectLater(
      sync([
        _camera({'l1'}),
      ]),
      throwsA(isA<PhoneAlbumsUnreadable>()),
    );
  });

  test('renamed_album_keeps_its_name', () async {
    await sync([
      _camera({'l1'}),
    ]);
    stube.albums['album-1'] = (
      title: 'Holiday',
      assets: stube.albums['album-1']!.assets,
    );

    await sync([
      _camera({'l1', 'l2'}, name: 'Renamed on the phone'),
    ]);

    expect(stube.created, ['Camera']);
    expect(stube.albums['album-1']!.title, 'Holiday');
    expect(stube.albums['album-1']!.assets, {'a1', 'a2'});
  });

  test('deleted_album_is_not_created_again', () async {
    await sync([
      _camera({'l1'}),
    ]);
    stube.albums.clear();

    await sync([
      _camera({'l1', 'l2'}),
    ]);
    await sync([
      _camera({'l1', 'l2'}),
    ]);

    expect(stube.created, ['Camera']);
    expect(stube.albums, isEmpty);
  });

  // Turning Shared Albums off and on again gives the album and its items new ids on the phone.
  group('a shared album that comes back under another id', () {
    PhoneAlbumContents shared(String id, Set<String> assets, [String? name]) =>
        PhoneAlbumContents(
          id: id,
          name: name ?? 'Trip',
          assetIds: assets,
          shared: true,
        );

    setUp(
      () => sync([
        shared('before', {'l1', 'l2'}),
      ]),
    );

    Future<void> comeBack({
      Set<String> photos = const {'n1', 'n2', 'n3'},
      Set<String> onPhone = const {'after'},
      String? name,
      Map<String, String> uploaded = const {'n1': 'h1', 'n2': 'h2', 'n3': 'h3'},
    }) => sync(
      [shared('after', photos, name)],
      uploaded: {'l1': 'h1', 'l2': 'h2', ...uploaded},
      onPhone: onPhone,
    );

    test('goes_on_with_the_album_it_had', () async {
      await comeBack();
      await comeBack();

      expect(stube.created, ['Trip']);
      expect(stube.albums['album-1']!.assets, {'a1', 'a2', 'a3'});
    });

    test('does_not_bring_back_what_was_taken_out', () async {
      stube.albums['album-1']!.assets.clear();

      await comeBack();

      expect(stube.albums['album-1']!.assets, {'a3'});
    });

    test('is_not_made_again_after_it_was_deleted', () async {
      stube.albums.clear();
      await sync(
        [
          shared('before', {'l1', 'l2', 'l3'}),
        ],
        uploaded: {'l1': 'h1', 'l2': 'h2', 'l3': 'h3'},
      );

      await comeBack();

      expect(stube.created, ['Trip']);
    });

    test('is_another_album_while_the_first_is_still_there', () async {
      await comeBack(onPhone: {'before', 'after'});

      expect(stube.created, ['Trip', 'Trip (2)']);
    });

    test('is_another_album_when_it_has_only_one_photo_of_it', () async {
      await comeBack(photos: {'n1', 'n3'});

      expect(stube.created, ['Trip', 'Trip (2)']);
    });

    test('is_another_album_when_its_name_is_another', () async {
      await comeBack(name: 'Party');

      expect(stube.created, ['Trip', 'Party']);
    });

    test('is_not_made_while_its_photos_are_still_being_sent', () async {
      await comeBack(uploaded: {'n1': 'h1'});
      expect(stube.created, ['Trip']);

      await comeBack();
      expect(stube.created, ['Trip']);
      expect(stube.albums['album-1']!.assets, {'a1', 'a2', 'a3'});
    });

    test('takes_no_album_with_words_of_its_own_behind_the_name', () async {
      await sync(
        [
          shared('paris', {'l1', 'l2'}, 'Trip (Paris)'),
        ],
        onPhone: {'before', 'paris'},
      );

      await comeBack(onPhone: {'before', 'after'});

      expect(stube.created, ['Trip', 'Trip (Paris)', 'Trip (2)']);
    });

    test('takes_none_when_two_would_do', () async {
      await sync(
        [
          shared('second', {'l1', 'l2'}),
        ],
        onPhone: {'before', 'second'},
      );

      await comeBack();

      expect(stube.created, ['Trip', 'Trip (2)', 'Trip (3)']);
    });
  });

  test('a shared album never takes the album of an own one', () async {
    await sync([
      _camera({'l1', 'l2'}, name: 'Trip'),
    ]);

    await sync(
      [
        const PhoneAlbumContents(
          id: 'shared',
          name: 'Trip',
          assetIds: {'l1', 'l2'},
          shared: true,
        ),
      ],
      onPhone: {'shared'},
    );

    expect(stube.created, ['Trip', 'Trip (2)']);
  });

  test('removed_photo_is_not_added_again', () async {
    await sync([
      _camera({'l1'}),
    ]);
    stube.albums['album-1']!.assets.clear();

    await sync([
      _camera({'l1', 'l2'}),
    ]);

    expect(stube.albums['album-1']!.assets, {'a2'});
  });

  test('a record that cannot be read creates nothing', () async {
    File('${dir.path}/phone-albums.json').writeAsStringSync('not json');

    await expectLater(
      sync([
        _camera({'l1'}),
      ]),
      throwsA(isA<PhoneAlbumsUnreadable>()),
    );

    expect(stube.created, isEmpty);
  });

  test('what_is_sent_again_is_added_again', () async {
    final albums = [
      _camera({'l1', 'l2'}),
    ];
    await sync(albums);
    stube.albums['album-1']!.assets.clear();
    stube.held['h1'] = 'a9';

    await record().unsent({'l1'});
    await sync(albums);

    expect(stube.albums['album-1']!.assets, {'a9'});
  });

  test('an_album_made_after_the_backup_and_lost_is_made_again', () async {
    final albums = [
      _camera({'l1'}),
    ];
    await sync(albums);
    stube.albums.clear();

    await record().forgetLost(DateTime.utc(2026), stube.ownedIds);
    await sync(albums);

    expect(stube.created, ['Camera', 'Camera']);
    expect(stube.albums.values.single.assets, {'a1'});
  });

  test('an_album_the_server_still_has_is_kept', () async {
    final albums = [
      _camera({'l1'}),
    ];
    await sync(albums);

    await record().forgetLost(DateTime.utc(2026), stube.ownedIds);
    await sync(albums);

    expect(stube.created, ['Camera']);
    expect(stube.adds, 1);
  });

  test('an_album_from_before_the_backup_is_not_asked_about', () async {
    // Made in 2025: what is gone of it was deleted by the person.
    const old = 'stube:photos:album:019463bd-4000-7000-8000-000000000001';
    File('${dir.path}/phone-albums.json').writeAsStringSync(
      '{"version":1,"albums":{"p-camera":{"key":"k","title":"Camera",'
      '"album":"$old","gone":true,"added":[],"assets":[]}}}',
    );

    await record().forgetLost(
      DateTime.utc(2026),
      () => fail('nothing was made since the backup'),
    );
    await sync([
      _camera({'l1'}),
    ]);

    expect(stube.created, isEmpty);
  });
}

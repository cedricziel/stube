// Drives the real PhotoManagerPlatform through photo_manager's own method
// channel, mocked at the binary messenger, so what is asserted is what the
// plugin would send to the platform: the filter maps, the call order and the
// absence of any prompt.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photo_manager/photo_manager.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/photo_manager_platform.dart';

const _channel = MethodChannel('com.fluttercandies/photo_manager');

/// Methods that would prompt, change settings or bypass the permission check.
const _forbidden = {
  'requestPermissionExtend',
  'presentLimited',
  'openSetting',
  'ignorePermissionCheck',
};

// PermissionState.index: notDetermined, restricted, denied, authorized, limited.
const _notDetermined = 0, _restricted = 1, _denied = 2, _authorized = 3;
const _limited = 4;

final class _Call {
  _Call(this.method, this.arguments);
  final String method;
  final Map<Object?, Object?> arguments;
}

Map<String, Object?> _asset(
  String id, {
  String? title,
  int type = 1,
  int subtype = 0,
  int? createdAt = 1772323200,
  int? modifiedAt = 1772409600,
}) => {
  'id': id,
  'type': type,
  'width': 4000,
  'height': 3000,
  'duration': type == 2 ? 12 : 0,
  'subtype': subtype,
  'title': ?title,
  'createDt': createdAt,
  'modifiedDt': modifiedAt,
};

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  late List<_Call> calls;
  late List<Map<String, Object?>> library;
  late int permission;
  late Object? permissionFailure;
  late Map<String, List<Map<String, Object?>>> albums;

  List<String> methods() => [for (final c in calls) c.method];

  Map<Object?, Object?> childOf(String method, [int index = 0]) {
    final call = calls.where((c) => c.method == method).elementAt(index);
    final option = call.arguments['option']! as Map<Object?, Object?>;
    return option['child']! as Map<Object?, Object?>;
  }

  setUp(() {
    calls = [];
    library = [];
    permission = _authorized;
    permissionFailure = null;
    albums = {};
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(
        _Call(call.method, Map<Object?, Object?>.from(call.arguments as Map)),
      );
      switch (call.method) {
        case 'getPermissionState':
          final failure = permissionFailure;
          if (failure != null) throw failure;
          return permission;
        case 'getAssetPathList':
          if ((call.arguments as Map)['onlyAll'] == false) {
            return {
              'data': [
                for (final key in albums.keys)
                  {
                    'id': key,
                    'name': 'Album $key',
                    'isAll': false,
                    'albumType': 1,
                    // As on an iPhone: no count unless modification dates are asked for, and
                    // the plugin drops a listed path only when it says 0.
                  },
              ],
            };
          }
          return {
            'data': [
              {
                'id': 'all',
                'name': 'Recent',
                'isAll': true,
                'albumType': 1,
                'assetCount': library.length,
              },
            ],
          };
        case 'getAssetCountFromPath':
          return albums[(call.arguments as Map)['id']]!.length;
        case 'getAssetListRange':
          final range = call.arguments as Map<Object?, Object?>;
          return {
            'data': albums[range['id']]!.sublist(
              range['start']! as int,
              range['end']! as int,
            ),
          };
        case 'getAssetListPaged':
          final arguments = call.arguments as Map<Object?, Object?>;
          final of = albums[arguments['id']] ?? library;
          final page = arguments['page']! as int;
          final size = arguments['size']! as int;
          final start = page * size;
          final end = (start + size).clamp(0, of.length);
          return {
            'data': start >= of.length ? <Object?>[] : of.sublist(start, end),
          };
      }
      return null;
    });
  });

  tearDown(() {
    messenger.setMockMethodCallHandler(_channel, null);
    expect(
      methods().toSet().intersection(_forbidden),
      isEmpty,
      reason: 'a scan must never prompt or bypass the permission check',
    );
  });

  Future<List<LibraryAsset>> scan() =>
      PhotoManagerLibrarySource(const PhotoManagerPlatform()).assets().toList();

  group('albums', () {
    PhotoManagerLibrarySource source() =>
        PhotoManagerLibrarySource(const PhotoManagerPlatform(), pageSize: 2);

    test(
      'albums_have_name_cover_and_count_and_empty_ones_are_listed_as_such',
      () async {
        albums = {
          'a': [_asset('1'), _asset('2')],
          'empty': [],
        };

        final found = await source().albums();

        expect([for (final a in found) a.id], ['a', 'empty']);
        expect(found.first.name, 'Album a');
        expect(found.first.count, 2);
        expect(found.first.coverId, '1');
        expect((found.last.count, found.last.coverId), (0, null));
      },
    );

    test('assets_of_several_albums_are_read_to_the_last_page', () async {
      albums = {
        'a': [_asset('1'), _asset('2'), _asset('3')],
        'b': [_asset('3'), _asset('4')],
        'c': [_asset('5')],
      };

      expect(await source().assetsInAlbums({'a', 'b', 'gone'}), {
        '1',
        '2',
        '3',
        '4',
      });
    });

    test('the iPhone\'s smart albums are automatic groups', () {
      bool automatic(PMDarwinAssetCollectionType? type) =>
          PhotoManagerPlatform.isAutomaticGroup(
            AssetPathEntity(
              id: 'a',
              name: 'A',
              albumTypeEx: type == null
                  ? null
                  : AlbumType(darwin: DarwinAlbumType(type: type)),
            ),
          );

      expect(automatic(PMDarwinAssetCollectionType.smartAlbum), isTrue);
      expect(automatic(PMDarwinAssetCollectionType.album), isFalse);
      // An Android folder has no such type.
      expect(automatic(null), isFalse);
    });

    test('shared_albums_are_told_apart', () async {
      Future<bool> told() => PhotoManagerPlatform.mayHaveSharedAlbums();

      expect(await told(), isFalse);
      final darwin =
          (calls.last.arguments['pathOption']! as Map)['darwin'] as Map;
      expect(darwin['subType'], [
        PMDarwinAssetCollectionSubtype.albumCloudShared.value,
      ]);

      albums['shared'] = [];
      expect(await told(), isTrue);

      // With limited access the phone shows no shared album, so it cannot be told.
      albums.clear();
      permission = _limited;
      expect(await told(), isTrue);

      permissionFailure = PlatformException(code: 'gone');
      expect(await told(), isTrue);
    });

    test('cloud_shared_albums_are_not_offered', () async {
      await source().albums();

      final call = calls.singleWhere((c) => c.method == 'getAssetPathList');
      final darwin = (call.arguments['pathOption']! as Map)['darwin'] as Map;
      final offered = (darwin['subType'] as List).toSet();
      expect(call.arguments['hasAll'], isFalse);
      for (final left in [
        PMDarwinAssetCollectionSubtype.any,
        PMDarwinAssetCollectionSubtype.albumCloudShared,
        PMDarwinAssetCollectionSubtype.albumMyPhotoStream,
        PMDarwinAssetCollectionSubtype.smartAlbumAllHidden,
        PMDarwinAssetCollectionSubtype.smartAlbumUserLibrary,
      ]) {
        expect(offered, isNot(contains(left.value)), reason: left.name);
      }
      expect(
        offered,
        containsAll([
          PMDarwinAssetCollectionSubtype.albumRegular.value,
          PMDarwinAssetCollectionSubtype.smartAlbumFavorites.value,
          PMDarwinAssetCollectionSubtype.smartAlbumScreenshots.value,
          PMDarwinAssetCollectionSubtype.smartAlbumVideos.value,
        ]),
      );
    });

    test('without_access_there_are_no_albums', () async {
      permission = _denied;
      albums = {
        'a': [_asset('1')],
      };

      expect(await source().albums(), isEmpty);
      expect(await source().assetsInAlbums({'a'}), isEmpty);
      expect(methods().toSet(), {'getPermissionState'});
    });
  });

  group('filter', () {
    test('filter_keeps_undated_and_later_assets', () async {
      library = [_asset('1', title: 'IMG_1.JPG', createdAt: null)];
      final assets = await scan();

      expect(assets, hasLength(1));
      for (final method in ['getAssetPathList', 'getAssetListPaged']) {
        final child = childOf(method);
        expect((child['createDate']! as Map)['ignore'], isTrue, reason: method);
        expect((child['updateDate']! as Map)['ignore'], isTrue, reason: method);
      }
    });

    test('filter_keeps_unknown_dimensions_and_any_duration', () async {
      library = [_asset('1', title: 'IMG_1.JPG')];
      await scan();

      for (final method in ['getAssetPathList', 'getAssetListPaged']) {
        final child = childOf(method);
        final image = child['image']! as Map;
        final video = child['video']! as Map;
        expect((image['size']! as Map)['ignoreSize'], isTrue, reason: method);
        expect((video['size']! as Map)['ignoreSize'], isTrue, reason: method);
        expect(image['title'], isTrue);
        expect(video['title'], isTrue);
        final duration = video['duration']! as Map;
        expect(duration['allowNullable'], isTrue);
        expect(duration['min'], 0);
        expect(duration['max'], const Duration(days: 36500).inMilliseconds);
        expect(child['containsLivePhotos'], isTrue);
        expect(child['onlyLivePhotos'], isFalse);
        expect(child['containsPathModified'], isFalse);
        expect(child['orders'], [
          {'type': 0, 'asc': false},
        ]);
      }
    });

    test('filter_is_built_per_call', () async {
      library = [_asset('1', title: 'IMG_1.JPG')];
      await scan();
      await Future<void>.delayed(const Duration(milliseconds: 25));
      await scan();

      final first = childOf('getAssetPathList')['createDate']! as Map;
      final second = childOf('getAssetPathList', 1)['createDate']! as Map;
      expect(
        second['max']! as int,
        greaterThan(first['max']! as int),
        reason: 'a frozen filter would send the first call\'s bound again',
      );
      expect(first['ignore'], isTrue);
      expect(second['ignore'], isTrue);
    });
  });

  group('titles', () {
    test('populated_title_skips_the_async_lookup', () async {
      var lookups = 0;
      library = [
        _asset('1', title: 'IMG_1.JPG'),
        _asset('2'),
        _asset('3', title: ''),
      ];
      final platform = PhotoManagerPlatform(
        titleLookup: (entity) async {
          lookups++;
          return 'LOOKED_UP_${entity.id}.HEIC';
        },
      );
      final assets = await PhotoManagerLibrarySource(platform)
          .assets()
          .toList();

      expect(assets.map((a) => a.originalName), [
        'IMG_1.JPG',
        'LOOKED_UP_2.HEIC',
        'LOOKED_UP_3.HEIC',
      ]);
      expect(lookups, 2, reason: 'only the assets without a title');
    });

    test('a_listing_asks_for_no_title_and_keeps_every_other_filter', () async {
      var lookups = 0;
      library = [_asset('1', title: 'IMG_1.JPG'), _asset('2', subtype: 8)];
      final platform = PhotoManagerPlatform(
        titleLookup: (entity) async {
          lookups++;
          return 'LOOKED_UP.HEIC';
        },
      );

      final listed = await PhotoManagerLibrarySource(platform)
          .listing()
          .toList();

      expect(listed.map((l) => l.localId), ['1', '2']);
      expect(lookups, 0, reason: 'a name costs a call an asset on a phone');
      expect(methods().where((m) => m == 'hasAdjustments'), isEmpty);
      for (final method in ['getAssetPathList', 'getAssetListPaged']) {
        final child = childOf(method);
        expect((child['image']! as Map)['title'], isFalse, reason: method);
        expect((child['video']! as Map)['title'], isFalse, reason: method);
        expect(
          ((child['image']! as Map)['size']! as Map)['ignoreSize'],
          isTrue,
          reason: method,
        );
        expect((child['createDate']! as Map)['ignore'], isTrue, reason: method);
      }
    });
  });

  group('access', () {
    test('no_enumeration_without_access', () async {
      library = [_asset('1', title: 'IMG_1.JPG')];
      for (final state in [_denied, _restricted, _notDetermined]) {
        calls.clear();
        permission = state;
        expect(await scan(), isEmpty, reason: 'state $state');
        expect(methods(), ['getPermissionState'], reason: 'state $state');
      }

      calls.clear();
      permissionFailure = PlatformException(
        code: 'SENTINEL-CODE',
        message: 'SENTINEL-ACTIVITY-MISSING /storage/SENTINEL',
      );
      Object? thrown;
      try {
        await scan();
      } on Object catch (e) {
        thrown = e;
      }
      expect(thrown, isA<LibraryPlatformFailed>());
      expect((thrown! as LibraryPlatformFailed).causeType, 'PlatformException');
      expect('$thrown', isNot(contains('SENTINEL')));
      expect(methods(), ['getPermissionState']);
    });

    test('limited_access_enumerates_and_full_access_does_too', () async {
      library = [_asset('1', title: 'IMG_1.JPG')];
      for (final state in [_limited, _authorized]) {
        calls.clear();
        permission = state;
        expect(await scan(), hasLength(1));
        expect(methods().first, 'getPermissionState');
        expect(methods(), contains('getAssetPathList'));
      }
    });

    test('permission_is_read_for_reading_only_and_without_location', () async {
      await PhotoManagerLibrarySource(const PhotoManagerPlatform()).access();

      final args = calls.single.arguments;
      expect(args['iosAccessLevel'], 2, reason: 'readWrite is the read level');
      final android = args['androidPermission']! as Map;
      expect(android['mediaLocation'], isFalse);
    });
  });

  group('mapping', () {
    test('pre_1970_dates_are_kept', () async {
      // 1960-06-15T00:00:00Z and 1960-06-16T00:00:00Z: PhotoKit and MediaStore
      // send a pre-1970 date as a negative number of seconds.
      library = [
        _asset(
          '1',
          title: 'SCAN_0001.JPG',
          createdAt: -301276800,
          modifiedAt: -301190400,
        ),
      ];
      final assets = await scan();

      expect(assets.single.takenAt, DateTime.utc(1960, 6, 15));
      expect(assets.single.modifiedAt, DateTime.utc(1960, 6, 16));
      expect(assets.single.takenAt!.isUtc, isTrue);
    });

    test('zero_or_null_dates_are_missing', () async {
      library = [
        _asset('1', title: 'A.JPG', createdAt: 0, modifiedAt: 0),
        _asset('2', title: 'B.JPG', createdAt: null, modifiedAt: null),
      ];
      final assets = await scan();

      for (final asset in assets) {
        expect(asset.takenAt, isNull, reason: asset.localId);
        expect(asset.modifiedAt, DateTime.utc(1970), reason: asset.localId);
      }
    });

    test('the_real_platform_maps_plugin_fields_to_library_assets', () async {
      library = [
        _asset('7', title: 'IMG_0007.HEIC', subtype: 1 << 3),
        _asset('8', title: 'MOV_0008.MP4', type: 2, createdAt: null),
        _asset('9', title: 'IMG_0009.JPG', modifiedAt: null),
      ];
      final assets = await scan();

      expect(assets.map((a) => a.localId), ['7', '8', '9']);
      expect(assets[0].kind, LibraryKind.photo);
      expect(assets[0].pairedVideoName, 'IMG_0007.MOV');
      expect(assets[0].takenAt, DateTime.utc(2026, 3, 1));
      expect(assets[0].modifiedAt, DateTime.utc(2026, 3, 2));
      expect(assets[1].kind, LibraryKind.video);
      expect(assets[1].takenAt, isNull);
      expect(assets[2].modifiedAt, DateTime.utc(1970));
    });
  });
}

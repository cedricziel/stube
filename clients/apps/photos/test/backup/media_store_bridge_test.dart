// Pins what the Dart side sends the Kotlin MediaStore bridge and how it reads
// the answer, at the binary messenger, the way photo_manager_platform_test.dart
// does for the plugin. What MediaStore then returns is a device check.

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/photo_library_platform.dart';

const _channel = MethodChannel('dev.stube.photos/media_store');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late Future<Object?> Function(MethodCall) answer;

  setUp(() {
    calls = [];
    answer = (_) async => null;
    messenger.setMockMethodCallHandler(_channel, (call) {
      calls.add(call);
      return answer(call);
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(_channel, null));

  const bridge = MethodChannelMediaStoreBridge();

  test('volumes_are_read_with_their_versions', () async {
    answer = (_) async => [
      {'name': 'external_primary', 'version': '1337'},
      {'name': '0A1B-2C3D', 'version': '77'},
    ];

    final volumes = await bridge.volumes();

    expect(calls.single.method, 'volumes');
    expect(calls.single.arguments, isNull);
    expect(volumes.map((v) => '${v.name}/${v.version}'), [
      'external_primary/1337',
      '0A1B-2C3D/77',
    ]);
  });

  test('a_volume_with_no_version_comes_back_with_an_empty_one', () async {
    answer = (_) async => [
      {'name': 'external_primary'},
    ];

    expect((await bridge.volumes()).single.version, isEmpty);
  });

  test('a_real_empty_list_of_volumes_is_empty', () async {
    answer = (_) async => <Object?>[];

    expect(await bridge.volumes(), isEmpty);
  });

  test('no_volumes_reply_fails_instead_of_listing_nothing', () async {
    await expectLater(
      bridge.volumes(),
      throwsA(isA<MediaStoreBridgeFailure>()),
    );
  });

  test('a_malformed_volume_entry_fails_the_list', () async {
    for (final entry in <Object?>[
      'external_primary',
      <String, Object?>{'version': '1'},
      <String, Object?>{'name': '', 'version': '1'},
      <String, Object?>{'name': 'v', 'version': 7},
    ]) {
      answer = (_) async => [entry];

      await expectLater(
        bridge.volumes(),
        throwsA(isA<MediaStoreBridgeFailure>()),
        reason: '$entry',
      );
    }
  });

  test('a_page_asks_for_one_volume_under_its_version', () async {
    answer = (_) async => {'rows': <Object?>[]};

    await bridge.page(
      volume: 'external_primary',
      version: '1337',
      offset: 200,
      limit: 100,
    );

    expect(calls.single.method, 'page');
    expect(calls.single.arguments, {
      'volume': 'external_primary',
      'version': '1337',
      'offset': 200,
      'limit': 100,
    });
  });

  test('page_rows_map_to_media_store_rows', () async {
    answer = (_) async => {
      'rows': [
        {
          'id': 9223372036854775807,
          'video': true,
          'name': 'clip.mp4',
          'added': 1772323200,
          'modified': 1772409600,
          'taken': 1772300000000,
          'bucket': '-1739773001',
          'bucketName': 'Camera',
        },
        {'id': 2, 'video': false, 'name': 'a.jpg', 'added': 5, 'modified': 6},
      ],
    };

    final page = await bridge.page(
      volume: 'v',
      version: '1',
      offset: 0,
      limit: 2,
    );

    final rows = (page as MediaStoreRows).rows;
    expect(rows[0].mediaId, 9223372036854775807);
    expect(rows[0].isVideo, isTrue);
    expect(rows[0].displayName, 'clip.mp4');
    expect(rows[0].dateTakenMillis, 1772300000000);
    expect(rows[1].isVideo, isFalse);
    expect(rows[1].dateTakenMillis, isNull);
    expect((rows[0].bucketId, rows[0].bucketName), ('-1739773001', 'Camera'));
    expect((rows[1].bucketId, rows[1].bucketName), (null, null));
  });

  test('a_changed_volume_is_not_an_error', () async {
    answer = (_) async => {'changed': true};

    expect(
      await bridge.page(volume: 'v', version: '1', offset: 0, limit: 2),
      isA<MediaStoreVolumeChanged>(),
    );
  });

  test('a_real_empty_page_is_the_end', () async {
    answer = (_) async => {'rows': <Object?>[]};

    final page = await bridge.page(
      volume: 'v',
      version: '1',
      offset: 0,
      limit: 2,
    );

    expect((page as MediaStoreRows).rows, isEmpty);
  });

  test('no_page_reply_fails_instead_of_ending_the_scan', () async {
    await expectLater(
      bridge.page(volume: 'v', version: '1', offset: 0, limit: 2),
      throwsA(isA<MediaStoreBridgeFailure>()),
    );
  });

  test('a_reply_with_neither_rows_nor_changed_fails', () async {
    for (final reply in <Map<String, Object?>>[
      {},
      {'rows': 'x'},
      {'changed': false},
    ]) {
      answer = (_) async => reply;

      await expectLater(
        bridge.page(volume: 'v', version: '1', offset: 0, limit: 2),
        throwsA(isA<MediaStoreBridgeFailure>()),
        reason: '$reply',
      );
    }
  });

  test('a_malformed_row_fails_the_page_instead_of_shortening_it', () async {
    final good = {
      'id': 3,
      'video': false,
      'name': 'ok.jpg',
      'added': 1,
      'modified': 1,
    };
    for (final bad in <Map<String, Object?>>[
      {...good, 'id': 'x'},
      {...good, 'id': null},
      {...good, 'video': 'no'},
      {...good, 'name': null},
      {...good, 'added': 1.5},
      {...good, 'modified': null},
      {...good, 'taken': 'soon'},
      {...good, 'bucket': 7},
      {...good, 'bucketName': 7},
    ]) {
      answer = (_) async => {
        'rows': [good, bad],
      };

      await expectLater(
        bridge.page(volume: 'v', version: '1', offset: 0, limit: 2),
        throwsA(
          isA<MediaStoreBridgeFailure>().having(
            (e) => '$e',
            'text',
            isNot(contains('ok.jpg')),
          ),
        ),
        reason: '$bad',
      );
    }
    await expectLater(
      (() async {
        answer = (_) async => {
          'rows': ['not a row'],
        };
        return bridge.page(volume: 'v', version: '1', offset: 0, limit: 2);
      })(),
      throwsA(isA<MediaStoreBridgeFailure>()),
    );
  });

  test('a_native_failure_keeps_its_type_and_names_nothing', () async {
    answer = (_) async => throw PlatformException(
      code: 'permission',
      message: '/storage/emulated/0/DCIM/private.jpg',
    );

    await expectLater(
      bridge.page(volume: 'v', version: '1', offset: 0, limit: 2),
      throwsA(isA<PlatformException>()),
    );
  });

  test('nothing_here_can_ask_for_access', () async {
    answer = (call) async =>
        call.method == 'volumes' ? <Object?>[] : {'rows': <Object?>[]};

    await bridge.volumes();
    await bridge.page(volume: 'v', version: '1', offset: 0, limit: 1);

    expect(calls.map((c) => c.method).toSet(), {'volumes', 'page'});
  });

  test('open_names_the_volume_its_version_and_the_kind', () async {
    answer = (_) async => {'handle': 5};

    final opened = await bridge.open(
      volume: '0A1B-2C3D',
      version: '77',
      mediaId: 42,
      video: true,
    );

    expect((opened as MediaStoreOpened).handle, 5);
    expect(calls.single.method, 'open');
    expect(calls.single.arguments, {
      'volume': '0A1B-2C3D',
      'version': '77',
      'id': 42,
      'video': true,
    });
  });

  test('open_answers_changed_and_original_unavailable_apart', () async {
    answer = (_) async => {'changed': true};
    expect(
      await bridge.open(volume: 'v', version: '1', mediaId: 1, video: false),
      isA<MediaStoreOpenVolumeChanged>(),
    );
    answer = (_) async => {'original': false};
    expect(
      await bridge.open(volume: 'v', version: '1', mediaId: 1, video: false),
      isA<MediaStoreOriginalUnavailable>(),
    );
  });

  test('read_returns_the_bytes_and_null_when_the_volume_changed', () async {
    answer = (_) async => {
      'bytes': Uint8List.fromList([0, 255, 7]),
    };
    expect(await bridge.read(5, max: 1024), [0, 255, 7]);
    expect(calls.single.arguments, {'handle': 5, 'max': 1024});

    answer = (_) async => {'changed': true};
    expect(await bridge.read(5, max: 1024), isNull);
  });

  test('an_open_or_read_without_a_readable_reply_fails_closed', () async {
    // No reply at all, and replies that are none of the known answers.
    for (final reply in <Map<String, Object?>?>[
      null,
      {},
      {'handle': 'x'},
      {'changed': false},
      {'original': true},
    ]) {
      answer = (_) async => reply;

      await expectLater(
        bridge.open(volume: 'v', version: '1', mediaId: 1, video: false),
        throwsA(isA<MediaStoreBridgeFailure>()),
        reason: '$reply',
      );
    }
    for (final reply in <Map<String, Object?>?>[
      null,
      {},
      {'bytes': 'abc'},
      {'bytes': null},
    ]) {
      answer = (_) async => reply;

      await expectLater(
        bridge.read(5, max: 10),
        throwsA(isA<MediaStoreBridgeFailure>()),
        reason: '$reply',
      );
    }
  });

  test('close_releases_the_handle', () async {
    await bridge.close(5);

    expect(calls.single.method, 'close');
    expect(calls.single.arguments, {'handle': 5});
  });

  test('the_access_is_read_without_a_screen', () async {
    for (final (reply, access) in [
      ('all', PlatformPermission.authorized),
      ('some', PlatformPermission.limited),
      ('none', PlatformPermission.denied),
    ]) {
      answer = (_) async => reply;
      expect(await bridge.access(), access, reason: reply);
    }
    expect(calls.map((c) => c.method), everyElement('access'));

    answer = (_) async => null;
    await expectLater(bridge.access(), throwsA(isA<MediaStoreBridgeFailure>()));
  });

  test(
    'a_run_without_a_screen_never_asks_photo_manager_for_the_access',
    () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      const plugin = MethodChannel('com.fluttercandies/photo_manager');
      // What it does on a phone when no activity is there.
      messenger.setMockMethodCallHandler(
        plugin,
        (call) => throw PlatformException(code: 'error', message: call.method),
      );
      addTearDown(() => messenger.setMockMethodCallHandler(plugin, null));
      answer = (_) async => 'some';

      expect(
        await deviceLibrarySource(withoutScreen: true).access(),
        LibraryAccess.limited,
      );
    },
  );
}

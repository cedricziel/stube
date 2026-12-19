import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'support/fake_photo_library_platform.dart';

Future<List<LibraryAsset>> _all(LibrarySource source) =>
    source.assets().toList();

void main() {
  group('access', () {
    test('permission_states_map_without_prompting', () async {
      const expected = {
        PlatformPermission.authorized: LibraryAccess.full,
        PlatformPermission.limited: LibraryAccess.limited,
        PlatformPermission.denied: LibraryAccess.denied,
        PlatformPermission.restricted: LibraryAccess.restricted,
        PlatformPermission.notDetermined: LibraryAccess.notDetermined,
      };
      expect(expected.keys, unorderedEquals(PlatformPermission.values));
      for (final entry in expected.entries) {
        final platform = FakePhotoLibraryPlatform(const [], state: entry.key);
        final source = PhotoManagerLibrarySource(platform);
        expect(await source.access(), entry.value, reason: '${entry.key}');
        // Reading the state is the only thing asked of the platform: the seam
        // has no way to request or present anything.
        expect(platform.calls, ['permission']);
      }
    });

    test('no_library_code_can_prompt_for_access', () {
      // The one prompt is `PhotoManagerBackupAccessRequester.request`, raised only after an
      // explanation (backup_access_test.dart); nothing else may call one.
      const requester = 'lib/backup/backup_access_request.dart';
      const prompts = [
        'requestPermissionExtend',
        'presentLimited',
        'openSetting',
        'setIgnorePermissionCheck',
      ];
      final offenders = <String>[];
      var requests = 0;
      var settingsCalls = 0;
      for (final file in Directory('lib').listSync(recursive: true)) {
        if (file is! File || !file.path.endsWith('.dart')) continue;
        // Comments may name what the code must not call.
        final text = file
            .readAsLinesSync()
            .where((line) => !line.trimLeft().startsWith('//'))
            .join('\n');
        for (final call in prompts) {
          if (!text.contains(call)) continue;
          if (call == 'requestPermissionExtend' && file.path == requester) {
            requests++;
          } else if (call == 'openSetting' && file.path == requester) {
            // The settings page is not a prompt; it is opened by one call, here.
            settingsCalls += call.allMatches(text).length;
          } else {
            offenders.add('${file.path}: $call');
          }
        }
      }
      expect(offenders, isEmpty);
      expect(requests, 1);
      expect(settingsCalls, 1);
    });

    test('the_request_is_made_only_after_the_explanation', () {
      // `requestAfterExplanation` is defined once and called by exactly two screens' own
      // explanations: the dialog that returns early on "Not now", and the onboarding flow's
      // adapter, which the flow calls only after "Allow access" under its own explanation.
      final mentions = <String, int>{};
      for (final file in Directory('lib').listSync(recursive: true)) {
        if (file is! File || !file.path.endsWith('.dart')) continue;
        final count = 'requestAfterExplanation('
            .allMatches(file.readAsStringSync())
            .length;
        if (count > 0) mentions[file.path] = count;
      }
      expect(mentions, {
        'lib/backup/backup_access_request.dart': 2,
        'lib/photos_backup_onboarding_library.dart': 1,
      });
    });
  });

  group('assets', () {
    test('assets_stream_newest_first_with_fields_mapped', () async {
      final newest = DateTime.utc(2026, 3, 3, 12);
      final older = DateTime.utc(2026, 3, 1, 8);
      final platform = FakePhotoLibraryPlatform([
        photo(
          'p-2',
          'IMG_0002.HEIC',
          takenAt: newest,
          modifiedAt: DateTime.utc(2026, 3, 4),
        ),
        video('v-1', 'MOV_0001.MP4', takenAt: older),
        photo('p-1', 'IMG_0001.JPG'),
      ]);
      final assets = await _all(PhotoManagerLibrarySource(platform));

      expect(assets.map((a) => a.localId), ['p-2', 'v-1', 'p-1']);
      expect(assets[0].kind, LibraryKind.photo);
      expect(assets[0].originalName, 'IMG_0002.HEIC');
      expect(assets[0].takenAt, newest);
      expect(assets[0].modifiedAt, DateTime.utc(2026, 3, 4));
      expect(assets[1].kind, LibraryKind.video);
      expect(assets[1].originalName, 'MOV_0001.MP4');
      expect(assets[1].takenAt, older);
      expect(assets[2].takenAt, isNull);
      for (final a in assets) {
        expect(a.renditionName, isNull);
        expect(a.alternateName, isNull);
      }
    });

    test('assets_are_read_a_page_at_a_time_until_a_short_page', () async {
      final platform = FakePhotoLibraryPlatform([
        for (var i = 0; i < 5; i++) photo('p-$i', 'IMG_$i.JPG'),
      ]);
      final assets = await _all(
        PhotoManagerLibrarySource(platform, pageSize: 2),
      );
      expect(assets, hasLength(5));
      expect(platform.calls, [
        'permission',
        'page:0:2',
        'page:1:2',
        'page:2:2',
      ]);
    });

    test('an_exact_multiple_ends_on_an_empty_page', () async {
      final platform = FakePhotoLibraryPlatform([
        for (var i = 0; i < 4; i++) photo('p-$i', 'IMG_$i.JPG'),
      ]);
      await _all(PhotoManagerLibrarySource(platform, pageSize: 2));
      expect(platform.calls, [
        'permission',
        'page:0:2',
        'page:1:2',
        'page:2:2',
      ]);
    });

    test('assets_without_access_ask_for_nothing_but_the_permission', () async {
      for (final state in [
        PlatformPermission.denied,
        PlatformPermission.restricted,
        PlatformPermission.notDetermined,
      ]) {
        final platform = FakePhotoLibraryPlatform([
          photo('p-1', 'IMG_1.JPG'),
        ], state: state);
        expect(await _all(PhotoManagerLibrarySource(platform)), isEmpty);
        expect(platform.calls, ['permission'], reason: '$state');
      }
    });

    test('an_empty_library_streams_nothing', () async {
      final platform = FakePhotoLibraryPlatform(const []);
      expect(await _all(PhotoManagerLibrarySource(platform)), isEmpty);
    });

    test('a_page_is_not_read_before_the_consumer_wants_it', () async {
      final platform = FakePhotoLibraryPlatform([
        for (var i = 0; i < 6; i++) photo('p-$i', 'IMG_$i.JPG'),
      ]);
      final first = await PhotoManagerLibrarySource(
        platform,
        pageSize: 2,
      ).assets().first;
      expect(first.localId, 'p-0');
      expect(platform.calls, ['permission', 'page:0:2']);
    });

    test('live_photo_maps_to_a_paired_video', () async {
      final platform = FakePhotoLibraryPlatform([
        photo('p-1', 'IMG_0001.HEIC', livePhoto: true),
        photo('p-2', 'IMG_0002.JPG', livePhoto: true),
        photo('p-3', 'IMG_NOEXT', livePhoto: true),
        photo('p-4', 'IMG_0004.HEIC'),
      ]);
      final assets = await _all(PhotoManagerLibrarySource(platform));

      // Derived from the still's stem: photo_manager has no field for the
      // video resource's own name (see the adapter's doc).
      expect(assets[0].pairedVideoName, 'IMG_0001.MOV');
      expect(assets[1].pairedVideoName, 'IMG_0002.MOV');
      expect(assets[2].pairedVideoName, 'IMG_NOEXT.MOV');
      expect(assets[3].pairedVideoName, isNull);
      expect(resourcesOf(assets[0]).map((r) => (r.resource, r.fileName)), [
        ('photo', 'IMG_0001.HEIC'),
        ('paired_video', 'IMG_0001.MOV'),
      ]);
    });

    test('android_assets_have_no_paired_video_or_alternate', () async {
      // Android reports no Live Photo subtype, and a RAW and its JPEG are two
      // MediaStore rows, i.e. two ordinary assets.
      final platform = FakePhotoLibraryPlatform([
        photo('1001', 'IMG_20260301.jpg'),
        photo('1002', 'IMG_20260301.dng'),
        video('1003', 'VID_20260301.mp4'),
      ]);
      final assets = await _all(PhotoManagerLibrarySource(platform));
      expect(assets, hasLength(3));
      for (final a in assets) {
        expect(a.pairedVideoName, isNull);
        expect(a.alternateName, isNull);
        expect(resourcesOf(a), hasLength(1));
      }
    });

    test('an_asset_without_a_name_is_left_out_not_fatal', () async {
      final platform = FakePhotoLibraryPlatform([
        photo('p-1', ''),
        photo('', 'IMG_0002.JPG'),
        photo('p-3', 'IMG_0003.JPG'),
      ]);
      final assets = await _all(PhotoManagerLibrarySource(platform));
      expect(assets.map((a) => a.localId), ['p-3']);
    });
  });

  group('open', () {
    test('open_is_not_supported_yet', () {
      final source = PhotoManagerLibrarySource(FakePhotoLibraryPlatform([]));
      expect(
        () => source.open('p-1', 'photo'),
        throwsA(isA<LibraryOpenUnsupported>()),
      );
      expect('${const LibraryOpenUnsupported()}', 'LibraryOpenUnsupported');
    });
  });

  group('failures', () {
    const secretId = 'SENTINEL-LOCAL-ID-7f3a';
    const secretName = 'SENTINEL-NAME-9c1e.HEIC';
    const secretPath = '/storage/emulated/0/DCIM/SENTINEL-PATH-2b8d';

    test('platform_failures_name_no_identifier', () async {
      final cause = FormatException('$secretId $secretName $secretPath');
      for (final platform in [
        FakePhotoLibraryPlatform(const [], permissionFailure: cause),
        FakePhotoLibraryPlatform([
          photo(secretId, secretName),
        ], pageFailure: cause),
      ]) {
        final source = PhotoManagerLibrarySource(platform);
        Object? thrown;
        try {
          await source.access();
          await _all(source);
        } on Object catch (e) {
          thrown = e;
        }
        expect(thrown, isA<LibraryPlatformFailed>());
        final failed = thrown! as LibraryPlatformFailed;
        expect(failed.causeType, 'FormatException');
        for (final text in ['$failed', failed.causeType]) {
          expect(text, isNot(contains('SENTINEL')));
        }
        expect('$failed', 'LibraryPlatformFailed');
      }
    });

    test('a_failure_after_some_pages_still_fails_the_stream', () async {
      final platform = FakePhotoLibraryPlatform(
        [for (var i = 0; i < 6; i++) photo('p-$i', 'IMG_$i.JPG')],
        pageFailure: StateError(secretPath),
        failOnPage: 1,
      );
      final seen = <String>[];
      Object? thrown;
      try {
        await for (final a in PhotoManagerLibrarySource(
          platform,
          pageSize: 2,
        ).assets()) {
          seen.add(a.localId);
        }
      } on Object catch (e) {
        thrown = e;
      }
      expect(seen, ['p-0', 'p-1']);
      expect(thrown, isA<LibraryPlatformFailed>());
      expect((thrown! as LibraryPlatformFailed).causeType, 'StateError');
    });
  });
}

// What the app declares so the OS lets it read the photo library for backup
// (mobile-apps design D7, D8): read access only, partial access on Android 14,
// and an iOS usage string that says why. These check what is declared; that the
// system prompt and limited access behave is a manual device check, listed as
// pending in clients/TESTING.md under "Photos library access".

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart' show photosSaveChannel;

String _read(String path) => File(path).readAsStringSync();

String _withoutComments(String xml) =>
    xml.replaceAll(RegExp(r'<!--[\s\S]*?-->'), '');

/// The `<uses-permission>` elements as `name -> attributes`.
Map<String, Map<String, String>> _permissions(String manifest) {
  final result = <String, Map<String, String>>{};
  for (final tag in RegExp(
    r'<uses-permission\b([^>]*?)/?>',
  ).allMatches(_withoutComments(manifest))) {
    final attributes = {
      for (final a in RegExp(
        r'([\w:]+)\s*=\s*"([^"]*)"',
      ).allMatches(tag.group(1)!))
        a.group(1)!: a.group(2)!,
    };
    result[attributes['android:name']!.replaceFirst(
          'android.permission.',
          '',
        )] =
        attributes;
  }
  return result;
}

void main() {
  test('manifest_declares_media_read_and_partial_access_only', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');
    final permissions = _permissions(manifest);

    for (final name in [
      'READ_MEDIA_IMAGES',
      'READ_MEDIA_VIDEO',
      'READ_MEDIA_VISUAL_USER_SELECTED',
    ]) {
      expect(permissions, contains(name));
      expect(permissions[name]!.keys, [
        'android:name',
      ], reason: '$name has no SDK limit');
    }
    // The original bytes of a photo carry their location; without this permission Android
    // returns them with it removed (`setRequireOriginal`, mobile-apps 12.2 and 15.2). It is
    // asked for together with the media permissions, after an explanation.
    expect(permissions, contains('ACCESS_MEDIA_LOCATION'));
    expect(permissions['ACCESS_MEDIA_LOCATION']!.keys, [
      'android:name',
    ], reason: 'no SDK limit');
    expect(permissions, contains('READ_EXTERNAL_STORAGE'));
    expect(
      permissions['READ_EXTERNAL_STORAGE']!['android:maxSdkVersion'],
      '32',
      reason: 'only before the Android 13 media permissions',
    );

    // Not asked for: broader than backup needs.
    for (final name in [
      'READ_MEDIA_AUDIO',
      'MANAGE_MEDIA',
      'MANAGE_EXTERNAL_STORAGE',
      'WRITE_EXTERNAL_STORAGE',
    ]) {
      expect(permissions, isNot(contains(name)));
    }
    expect(manifest, isNot(contains('requestLegacyExternalStorage')));
  });

  test('info_plist_explains_photo_library_access_for_backup', () {
    final plist = _read('ios/Runner/Info.plist');
    final reason = RegExp(
      r'<key>NSPhotoLibraryUsageDescription</key>\s*<string>([^<]+)</string>',
    ).firstMatch(plist)?.group(1);

    expect(reason, isNotNull);
    expect(reason!.trim(), isNotEmpty);
    expect(reason, contains('back up'));
    expect(reason, contains('never changes'));
  });

  test('info_plist_declares_add_only_access_for_save_to_device', () {
    final plist = _read('ios/Runner/Info.plist');
    final reason = RegExp(
      r'<key>NSPhotoLibraryAddUsageDescription</key>\s*<string>([^<]+)</string>',
    ).firstMatch(plist)?.group(1);

    expect(reason, isNotNull);
    expect(reason, contains('you choose to save'));
    expect(reason, contains('does not read your library'));
  });

  test('save_to_device_native_code_is_all_or_nothing_and_add_only', () {
    final swift = _read('ios/Runner/PhotoLibrarySaver.swift');
    final kotlin = _read(
      'android/app/src/main/kotlin/dev/stube/photos/PhotoSaver.kt',
    );

    // iOS adds the file as the original resource, under add-only access, and never asks to
    // read; the optional-returning image request that gal force-unwrapped is not used.
    expect(swift, contains('.addOnly'));
    expect(swift, isNot(contains('.readWrite')));
    expect(swift, contains('PHAssetCreationRequest.forAsset()'));
    expect(swift, contains('addResource(with: .photo, fileURL: url'));
    expect(swift, isNot(contains('creationRequestForAssetFromImage')));
    expect(
      swift,
      isNot(RegExp(r'\)!\s')),
      reason: 'no force unwrap of a result',
    );

    // Android inserts pending, streams, forces the bytes to disk, closes, and only then
    // publishes; any failure, a failed sync included, deletes the row. A sync error is never
    // swallowed, or a delayed ENOSPC or EIO would publish a truncated photo.
    final pending = kotlin.indexOf('IS_PENDING, 1');
    final streamed = kotlin.indexOf('input.copyTo(out)');
    final synced = kotlin.indexOf('sync(out)');
    final closed = kotlin.indexOf('output.use');
    final published = kotlin.indexOf('if (!publish())');
    final discarded = kotlin.indexOf('runCatching { discard() }');
    expect(pending, isNonNegative);
    expect(closed, greaterThan(pending));
    expect(streamed, greaterThan(closed));
    expect(synced, greaterThan(streamed));
    expect(published, greaterThan(synced));
    expect(discarded, greaterThan(published));
    expect(kotlin, contains('IS_PENDING, 0'));
    expect(kotlin, contains('resolver.delete(uri'));
    expect(kotlin, isNot(RegExp(r'runCatching\s*\{[^}]*sync')));
    expect(kotlin, isNot(contains('.fd.sync()) }')));
  });

  test('save_to_device_dart_and_native_sides_share_one_channel', () {
    final channel = photosSaveChannel.name;

    expect(_read('ios/Runner/PhotoLibrarySaver.swift'), contains('"$channel"'));
    expect(
      _read('android/app/src/main/kotlin/dev/stube/photos/PhotoSavePlugin.kt'),
      contains('"$channel"'),
    );
    expect(
      _read('ios/Runner/AppDelegate.swift'),
      contains('PhotoSaveChannel.register'),
    );
  });

  test('android_save_is_an_engine_scoped_plugin_that_releases_its_worker', () {
    const dir = 'android/app/src/main/kotlin/dev/stube/photos';
    final plugin = _read('$dir/PhotoSavePlugin.kt');
    final activity = _read('$dir/MainActivity.kt');

    // Registered next to the library bridge, not from the activity's own state.
    expect(
      activity,
      contains('flutterEngine.plugins.add(MediaStoreBridgePlugin())'),
    );
    expect(activity, contains('flutterEngine.plugins.add(PhotoSavePlugin())'));
    expect(
      activity,
      contains('flutterEngine.plugins.add(StagingSpacePlugin())'),
    );
    expect(plugin, contains('FlutterPlugin'));

    // Created on attach, released on detach: handler cleared, worker shut down, no late reply.
    final attached = plugin.indexOf('onAttachedToEngine');
    final detached = plugin.indexOf('onDetachedFromEngine');
    expect(attached, isNonNegative);
    expect(detached, greaterThan(attached));
    expect(
      plugin.indexOf('Executors.newSingleThreadExecutor()'),
      greaterThan(attached),
    );
    expect(
      plugin.indexOf('Executors.newSingleThreadExecutor()'),
      lessThan(detached),
    );
    final release = plugin.substring(detached);
    expect(release, contains('setMethodCallHandler(null)'));
    expect(release, contains('worker?.shutdown()'));
    expect(plugin, contains('if (detached) return@post'));
    expect(
      _read('ios/Runner.xcodeproj/project.pbxproj'),
      contains('PhotoLibrarySaver.swift in Sources'),
    );
  });

  test('android_manifest_adds_no_write_permission_for_save_to_device', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');

    expect(manifest, isNot(contains('WRITE_EXTERNAL_STORAGE')));
  });

  test('info_plist_stops_the_automatic_limited_access_alert', () {
    // A scan, in the foreground or not, must never raise a system prompt;
    // managing the selection is an explicit action later (mobile-apps 17.x,
    // 18.x).
    expect(
      _read('ios/Runner/Info.plist'),
      matches(
        RegExp(
          r'<key>PHPhotoLibraryPreventAutomaticLimitedAccessAlert</key>\s*<true/>',
        ),
      ),
    );
  });

  test('device_proof_is_listed_as_pending_where_the_files_point', () {
    final testing = _read('../../TESTING.md');
    final start = testing.indexOf('## Photos library access');
    final end = testing.indexOf('\n## ', start + 1);
    final section = start < 0
        ? null
        : testing.substring(start, end < 0 ? testing.length : end);

    expect(section, isNotNull);
    for (final item in [
      'limited',
      'denied',
      'automatic limited-access alert',
      'Live Photo',
      '.MOV',
      'newest first',
      'Hidden',
      'Activity',
    ]) {
      expect(section, contains(item), reason: item);
    }
    expect(section, contains('PENDING'));
    expect(
      _read('android/app/src/main/AndroidManifest.xml'),
      contains('Photos library access'),
    );
  });
}

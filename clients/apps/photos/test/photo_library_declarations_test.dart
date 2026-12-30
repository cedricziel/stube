// What the app declares so the OS lets it read the photo library for backup
// (mobile-apps design D7, D8): read access only, partial access on Android 14,
// and an iOS usage string that says why. These check what is declared; that the
// system prompt and limited access behave is a manual device check, listed as
// pending in clients/TESTING.md under "Photos library access".

import 'dart:io';

import 'package:crypto/crypto.dart';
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

/// One `<intent-filter>`: its actions, categories and `<data>` attributes, in order.
typedef _Filter = ({
  List<String> actions,
  List<String> categories,
  List<String> data,
});

/// The `<activity>` and `<activity-alias>` elements of [manifest] as `name -> element`.
Map<String, String> _components(String manifest) => {
  for (final m in RegExp(
    r'<(activity-alias|activity)\b([^>]*)>([\s\S]*?)</\1>',
  ).allMatches(_withoutComments(manifest)))
    RegExp(r'android:name="([^"]+)"').firstMatch(m.group(2)!)!.group(1)!: m
        .group(0)!,
};

List<_Filter> _filters(String component) => [
  for (final f in RegExp(
    r'<intent-filter\b[^>]*>([\s\S]*?)</intent-filter>',
  ).allMatches(component))
    (
      actions: [
        for (final a in RegExp(
          r'<action\s+android:name="([^"]+)"',
        ).allMatches(f.group(1)!))
          a.group(1)!.replaceFirst('android.intent.action.', ''),
      ],
      categories: [
        for (final a in RegExp(
          r'<category\s+android:name="([^"]+)"',
        ).allMatches(f.group(1)!))
          a.group(1)!.replaceFirst('android.intent.category.', ''),
      ],
      data: [
        for (final a in RegExp(r'<data\b([^>]*?)/?>').allMatches(f.group(1)!))
          a.group(1)!.trim().replaceAll(RegExp(r'\s+'), ' '),
      ],
    ),
];

/// A filter as text, so two filters compare by what they hold.
String _f(List<String> actions, List<String> categories, List<String> data) =>
    '$actions $categories $data';

List<String> _texts(String component) => [
  for (final f in _filters(component)) _f(f.actions, f.categories, f.data),
];

const _sendFilterAttributes = <String>[
  'android:mimeType="image/*"',
  'android:mimeType="video/*"',
];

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
    expect(reason, contains('back them up'));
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

  test('info_plist_reasons_are_all_in_german_too', () {
    final plist = _read('ios/Runner/Info.plist');
    final german = _read('ios/Runner/de.lproj/InfoPlist.strings');
    Iterable<String?> keys(String text, String pattern) =>
        RegExp(pattern).allMatches(text).map((match) => match.group(1));

    expect(
      keys(german, r'(?:^|\n)(NS\w+) = "[^"]+";'),
      unorderedEquals(keys(plist, r'<key>(NS\w+UsageDescription)</key>')),
    );
    // The phone does not say whether a person chose "du" or "Sie".
    expect(
      german.split('\n').skip(1).join('\n'),
      isNot(matches(RegExp(r'\b(du|dir|dich|dein\w*|Ihr\w*|Ihnen)\b'))),
    );
    expect(plist, contains('<string>de</string>'));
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
    expect(swift, isNot(contains('PHAsset.fetch')));
    expect(swift, isNot(contains('PHFetchOptions')));
    expect(swift, isNot(contains('requestImage')));
    expect(swift, isNot(contains('creationRequestForAssetFromImage')));
    // One change request carries the photo and, for a Live Photo, its paired video, so the
    // library stores both together or neither: both resources are added inside the one
    // `performChanges` block, to the one request.
    expect('PHAssetCreationRequest.forAsset()'.allMatches(swift), hasLength(1));
    expect('performChanges('.allMatches(swift), hasLength(1));
    final change = swift.indexOf('performChanges(');
    final request = swift.indexOf('PHAssetCreationRequest.forAsset()');
    final original = swift.indexOf(
      'request.addResource(with: isVideo ? .video : .photo, fileURL: url',
    );
    final paired = swift.indexOf(
      'request.addResource(with: .pairedVideo, fileURL: motion.url',
    );
    final completed = swift.indexOf('completionHandler');
    expect(change, isNonNegative);
    expect(request, greaterThan(change));
    expect(original, greaterThan(request));
    expect(paired, greaterThan(original));
    expect(completed, greaterThan(paired));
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

  test('android_release_builds_reach_the_server', () {
    // Flutter declares INTERNET only in the debug and profile manifests.
    final permissions = _permissions(
      File('android/app/src/main/AndroidManifest.xml').readAsStringSync(),
    );
    expect(permissions, contains('INTERNET'));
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

  group('share target (photos-share-import 4.1)', () {
    final photos = _read('android/app/src/main/AndroidManifest.xml');
    final components = _components(photos);

    // The two filters the app registers on .ShareReceiverActivity, as data: the Kotlin
    // side (ShareIntake, ShareHolder, ShareCopy) is built and tested for exactly
    // this set, and the manifest is compared to it below.
    const activation = '''
<intent-filter>
    <action android:name="android.intent.action.SEND"/>
    <category android:name="android.intent.category.DEFAULT"/>
    <data android:mimeType="image/*"/>
    <data android:mimeType="video/*"/>
</intent-filter>
<intent-filter>
    <action android:name="android.intent.action.SEND_MULTIPLE"/>
    <category android:name="android.intent.category.DEFAULT"/>
    <data android:mimeType="image/*"/>
    <data android:mimeType="video/*"/>
</intent-filter>
''';

    test('manifest_registers_the_share_target_on_the_receiver_only', () {
      expect(components.keys, [
        '.MainActivity',
        '.ShareReceiverActivity',
        'com.linusu.flutter_web_auth_2.CallbackActivity',
      ], reason: 'no alias; one activity takes the share and hands it on');
      final main = components['.MainActivity']!;
      expect(
        [for (final f in _filters(main)) f.actions],
        [
          ['MAIN'],
        ],
        reason: 'MainActivity is the launcher only: no share filter on it',
      );
      final receiver = components['.ShareReceiverActivity']!;
      expect(
        [for (final f in _filters(receiver)) f.actions],
        [
          ['SEND'],
          ['SEND_MULTIPLE'],
        ],
        reason: 'one filter for each share action',
      );
      expect(
        _texts(receiver),
        _texts(activation),
        reason: 'exactly the recorded filters: images and videos, DEFAULT only',
      );
      for (final f in _filters(components.values.last)) {
        expect(f.actions, ['VIEW'], reason: 'the sign-in callback only');
      }
      final xml = _withoutComments(photos);
      for (final wider in ['*/*', 'audio/', 'text/', 'application/']) {
        expect(
          _withoutComments(receiver),
          isNot(contains('mimeType="$wider')),
          reason: wider,
        );
      }
      expect(xml, isNot(contains('chooser_target')));
      expect(xml, isNot(contains('android.app.shortcuts')));
      expect(main, contains('android:exported="true"'));
      expect(main, contains('android:taskAffinity=""'));
      expect(receiver, contains('android:exported="true"'));
      final resources = Directory('android/app/src/main/res');
      for (final f in resources.listSync(recursive: true)) {
        if (f is File && f.path.endsWith('.xml')) {
          expect(
            f.readAsStringSync(),
            isNot(contains('<share-target')),
            reason: '${f.path} must not declare a direct share target',
          );
        }
      }
    });

    test('the_receiver_is_a_task_of_its_own_that_leaves_no_trace', () {
      // A share must not move the app's task (a sign-in page open in it would be
      // lost), so the share is taken by an activity in a task of its own that
      // forwards it and finishes at once: translucent, no history, not in Recents.
      final receiver = components['.ShareReceiverActivity']!;
      expect(
        receiver,
        contains('android:taskAffinity="dev.stube.photos.share"'),
      );
      expect(receiver, contains('android:excludeFromRecents="true"'));
      expect(receiver, contains('android:noHistory="true"'));
      expect(receiver, contains('android:theme="@style/ShareReceiverTheme"'));
      expect(receiver, isNot(contains('launchMode')));
      expect(receiver, isNot(contains('LAUNCHER')));
      expect(
        File('android/app/src/main/res/values/styles.xml').readAsStringSync(),
        contains(
          '<style name="ShareReceiverTheme" '
          'parent="@android:style/Theme.Translucent.NoTitleBar">',
        ),
      );
    });

    test('the_main_activity_is_single_top_and_keeps_a_sign_in_page_alive', () {
      // Opening the app from the launcher while the browser sign-in page is on
      // top of its task must bring that page back, never destroy it: singleTask
      // clears what is above MainActivity, singleTop does not. Correctness of a
      // share never depends on the launch mode (a share is held and read once by
      // the process, however many engines exist). The sign-in callback is its own
      // activity with its own empty affinity and does not start MainActivity (it
      // returns to the auth task by id).
      final main = components['.MainActivity']!;
      expect(main, contains('android:launchMode="singleTop"'));
      expect(main, isNot(contains('singleTask')));
      expect(main, isNot(contains('singleInstance')));
      final callback =
          components['com.linusu.flutter_web_auth_2.CallbackActivity']!;
      expect(callback, isNot(contains('launchMode')));
      expect(callback, contains('android:taskAffinity=""'));
      expect(callback, contains('android:exported="true"'));
      expect(_texts(callback), [
        _f(['VIEW'], ['DEFAULT', 'BROWSABLE'], [
          'android:scheme="dev.stube.photos.auth"',
        ]),
      ], reason: 'the sign-in callback has its own scheme');
      expect(photos, contains('flutter_deeplinking_enabled'));
    });

    test('share_filters_are_image_and_video_only', () {
      final filters = _filters(activation);

      expect(
        [for (final f in filters) f.actions],
        [
          ['SEND'],
          ['SEND_MULTIPLE'],
        ],
        reason: 'one filter for each action',
      );
      for (final f in filters) {
        expect(f.categories, ['DEFAULT'], reason: 'no BROWSABLE, no other');
        expect(
          f.data,
          _sendFilterAttributes,
          reason: 'image/* and video/* and nothing else: no scheme, host, path',
        );
      }
      for (final wider in ['*/*', 'application/', 'text/', 'audio/']) {
        expect(activation, isNot(contains('mimeType="$wider')), reason: wider);
      }
      expect(activation, isNot(contains('uses-permission')));
    });

    test('manifest_adds_no_permission', () {
      final xml = _withoutComments(photos);

      expect(_permissions(photos).keys, [
        'INTERNET',
        'READ_MEDIA_IMAGES',
        'READ_MEDIA_VIDEO',
        'READ_MEDIA_VISUAL_USER_SELECTED',
        'ACCESS_MEDIA_LOCATION',
        'READ_EXTERNAL_STORAGE',
        'ACCESS_NETWORK_STATE',
        'FOREGROUND_SERVICE',
        'FOREGROUND_SERVICE_DATA_SYNC',
        'WAKE_LOCK',
        'POST_NOTIFICATIONS',
      ], reason: 'the network and backup permissions, none for sharing');
      expect(
        RegExp(r'<uses-permission').allMatches(xml),
        hasLength(11),
        reason: 'every permission element is one of those',
      );
      expect(xml, isNot(contains('<uses-permission-sdk-23')));
      expect(xml, isNot(contains('<permission')));
      expect(xml, isNot(contains('<provider')));
      expect(xml, isNot(contains('grantUriPermissions')));
    });

    test('general_app_manifest_and_share_targets_are_unchanged', () {
      final general = _components(
        _read('../general/android/app/src/main/AndroidManifest.xml'),
      );

      expect(general.keys, [
        '.MainActivity',
        '.ShareFilesAlias',
        'com.linusu.flutter_web_auth_2.CallbackActivity',
      ]);
      expect(_texts(general['.MainActivity']!), [
        _f(['MAIN'], ['LAUNCHER'], <String>[]),
        _f(['SEND'], ['DEFAULT'], ['android:mimeType="text/plain"']),
        _f(['VIEW'], ['DEFAULT'], ['android:scheme="dev.stube.general"']),
        _f(['VIEW'], ['DEFAULT', 'BROWSABLE'], [
          'android:scheme="https" android:host="\${filesLinkDomain}"',
          'android:pathPrefix="/app/files/file/"',
          'android:pathPrefix="/app/files/folder/"',
        ]),
      ]);
      expect(_texts(general['.ShareFilesAlias']!), [
        _f(['SEND'], ['DEFAULT'], ['android:mimeType="application/pdf"']),
        _f(['SEND_MULTIPLE'], ['DEFAULT'], [
          'android:mimeType="application/pdf"',
        ]),
      ]);
      expect(general['.ShareFilesAlias'], contains('android:enabled="true"'));
      expect(general.values.join(), isNot(contains('image/')));
      expect(general.values.join(), isNot(contains('video/')));
      expect(
        sha256
            .convert(
              File('../general/lib/sharing/share_targets.dart')
                  .readAsBytesSync(),
            )
            .toString(),
        '4cb6d42fffe599347e448da172314ef5b89a09f0e3954b8e1ed7ec193463af7e',
        reason: 'the General app\'s share_targets reader is not part of 4.1',
      );
    });
  });
}

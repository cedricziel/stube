// What arms the share intake in the shipped app (photos-share-import 4.2, final activation): Android
// only, over the platform channel, and the Photos module on only where the session's server says it
// is loaded. iOS stays unarmed until its own extension is activated.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_import_setup.dart';
import 'package:photos/import/share_intake.dart';
import 'package:stube_core/stube_core.dart' show ModuleInfo;

import 'composition_support.dart' show compSession;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('android_is_armed_over_the_platform_channel', () {
    final setup = shareImportFor(TargetPlatform.android);

    expect(setup, isNotNull);
    expect(setup!.bridge, isA<MethodChannelShareIntake>());
  });

  test('every_other_platform_is_not_armed', () {
    for (final platform in TargetPlatform.values) {
      if (platform == TargetPlatform.android) continue;
      expect(shareImportFor(platform), isNull, reason: '$platform');
    }
  });

  test('the_photos_module_is_on_only_where_the_session_server_loaded_it', () async {
    final without = await compSession(
      (_) async => throw StateError('no refresh'),
    );
    final withPhotos = await compSession(
      (_) async => throw StateError('no refresh'),
      modules: {
        'photos': ModuleInfo(
          id: 'photos',
          version: '1',
          apiBase: '/api/photos/v1',
        ),
      },
    );
    final other = await compSession(
      (_) async => throw StateError('no refresh'),
      modules: {
        'files': ModuleInfo(
          id: 'files',
          version: '1',
          apiBase: '/api/files/v1',
        ),
      },
    );
    addTearDown(() async {
      for (final made in [without, withPhotos, other]) {
        await made.$2.delete(recursive: true);
      }
    });

    final on = shareImportFor(TargetPlatform.android)!.photosModuleOn;

    expect(on(without.$1), isFalse, reason: 'no module listed: unknown is off');
    expect(on(other.$1), isFalse, reason: 'another module is not Photos');
    expect(on(withPhotos.$1), isTrue);
    // The answer is asked per session, so it follows the session that is shown.
    expect(on(without.$1), isFalse);
  });

  test('the_app_starts_with_the_platform_default_and_nothing_else_arms_it', () {
    final main = File('lib/main.dart').readAsStringSync();

    expect(
      main,
      contains('StubeApp(shareImport: shareImportFor(defaultTargetPlatform))'),
    );
  });
}

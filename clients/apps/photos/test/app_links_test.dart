// The app declares exactly its own sign-in callback scheme (mobile-apps design
// D2, amendment A39).

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _domain = 'stube.58lab.org';
const _callbackScheme = 'dev.stube.photos.auth';

/// The `<activity>` element naming [name], as raw text.
String _activity(String manifest, String name) =>
    RegExp('<activity[^>]*android:name="$name"[\\s\\S]*?</activity>')
        .firstMatch(manifest)!
        .group(0)!;

void main() {
  test('photos_app_declares_only_its_own_callback_scheme', () {
    final manifest = File('android/app/src/main/AndroidManifest.xml')
        .readAsStringSync();

    // flutter_web_auth_2 completes the flow through its own callback activity;
    // a filter on MainActivity would never hand the URL back.
    final filter = _activity(
      manifest,
      'com.linusu.flutter_web_auth_2.CallbackActivity',
    );
    expect(filter, contains('android:exported="true"'));
    expect(filter, contains('android.intent.category.BROWSABLE'));
    expect(
      RegExp('android:scheme="([^"]+)"').allMatches(filter).map((m) => m[1]),
      [_callbackScheme],
    );
    expect(
      RegExp('android:(host|path)').hasMatch(filter),
      isFalse,
      reason: 'Android ignores a path without a host, so none is suggested',
    );
    expect(
      _activity(manifest, '.MainActivity'),
      isNot(contains('android.intent.action.VIEW')),
      reason: 'the OAuth callback does not land on MainActivity',
    );
    expect(
      'android:scheme='.allMatches(manifest),
      hasLength(1),
      reason: 'Photos takes no links',
    );

    final entitlements = File('ios/Runner/Runner.entitlements')
        .readAsStringSync();
    for (final service in ['applinks', 'webcredentials']) {
      expect(
        entitlements,
        contains('<string>$service:\$(APP_LINK_DOMAIN)</string>'),
      );
    }
    expect(
      File('ios/Runner.xcodeproj/project.pbxproj').readAsStringSync(),
      contains('CODE_SIGN_ENTITLEMENTS = Runner/Runner.entitlements;'),
      reason: 'the entitlements file is actually used by the Runner target',
    );

    for (final config in ['Debug', 'Release']) {
      expect(
        File('ios/Flutter/$config.xcconfig').readAsStringSync(),
        contains('APP_LINK_DOMAIN = $_domain'),
      );
    }
  });
}

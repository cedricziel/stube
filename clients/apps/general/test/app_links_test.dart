// The app declares exactly its own sign-in callback scheme (mobile-apps design
// D2, amendment A39). The private-use link of 26.1c and the Files web links of 26.1e only fill
// the review screen and are proved in open_link_scheme_test.dart and
// open_link_app_links_test.dart.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _domain = 'stube.58lab.org';
const _callbackScheme = 'dev.stube.general.auth';

/// The `<activity>` element naming [name], as raw text.
String _activity(String manifest, String name) =>
    RegExp('<activity[^>]*android:name="$name"[\\s\\S]*?</activity>')
        .firstMatch(manifest)!
        .group(0)!;

void main() {
  test('general_app_declares_only_its_own_callback_scheme', () {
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
    final main = _activity(manifest, '.MainActivity');
    expect(
      main,
      isNot(contains(_callbackScheme)),
      reason: 'the OAuth callback does not land on MainActivity',
    );
    expect(
      RegExp(r'android:path(?:Prefix)?="([^"]+)"')
          .allMatches(main)
          .map((m) => m[1]),
      ['/app/files/file/', '/app/files/folder/'],
      reason: 'MainActivity takes web links only for Files (26.1e)',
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

  test('the_signed_mac_app_claims_the_app_link_domain', () {
    final signed = File('macos/Runner/AppStore.entitlements')
        .readAsStringSync();
    expect(
      signed,
      contains('<string>webcredentials:\$(APP_LINK_DOMAIN)</string>'),
    );
    expect(
      File('macos/Runner/Configs/AppInfo.xcconfig').readAsStringSync(),
      contains('APP_LINK_DOMAIN = $_domain'),
    );

    // Only a build with a provisioning profile may have these two.
    final keys = RegExp('<key>(.*)</key>');
    Set<String> keysOf(String text) => {
      for (final match in keys.allMatches(text)) match[1]!,
    };
    expect(keysOf(signed), {
      ...keysOf(File('macos/Runner/Release.entitlements').readAsStringSync()),
      'com.apple.developer.associated-domains',
      'keychain-access-groups',
    });
  });
}

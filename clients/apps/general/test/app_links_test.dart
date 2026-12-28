// The app declares exactly its own claimed sign-in callback, on the one
// build-time app-link domain, and no private-use scheme (mobile-apps design
// D2, amendment A1). The private-use link of 26.1c and the Files web links of 26.1e only fill
// the review screen and are proved in open_link_scheme_test.dart and
// open_link_app_links_test.dart.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _domain = 'stube.58lab.org';
const _callbackPath = '/oauth/app-callback/general';
const _otherPath = '/oauth/app-callback/photos';

/// The `<activity>` element naming [name], as raw text.
String _activity(String manifest, String name) =>
    RegExp('<activity[^>]*android:name="$name"[\\s\\S]*?</activity>')
        .firstMatch(manifest)!
        .group(0)!;

void main() {
  test('general_app_declares_only_its_callback_path_and_no_oauth_scheme', () {
    final manifest = File('android/app/src/main/AndroidManifest.xml')
        .readAsStringSync();

    // flutter_web_auth_2 completes the flow through its own callback activity;
    // a filter on MainActivity would never hand the URL back.
    final filter = _activity(
      manifest,
      'com.linusu.flutter_web_auth_2.CallbackActivity',
    );
    expect(filter, contains('android:exported="true"'));
    expect(filter, contains('android:autoVerify="true"'));
    expect(filter, contains('android.intent.category.BROWSABLE'));
    expect(filter, contains('android:scheme="https"'));
    expect(filter, contains('android:path="$_callbackPath"'));
    expect(
      filter,
      isNot(contains(_otherPath)),
      reason: 'the Photos app claims the other path',
    );
    expect(
      filter,
      contains(r'android:host="${appLinkDomain}"'),
      reason: 'the host is a build setting, not a literal',
    );
    final main = _activity(manifest, '.MainActivity');
    expect(
      main,
      isNot(contains(_callbackPath)),
      reason: 'the OAuth callback does not land on MainActivity',
    );
    expect(
      RegExp(r'android:path(?:Prefix)?="([^"]+)"')
          .allMatches(main)
          .map((m) => m[1]),
      ['/app/files/file/', '/app/files/folder/'],
      reason: 'MainActivity takes web links only for Files (26.1e)',
    );
    expect(
      filter,
      isNot(contains('dev.stube.general')),
      reason:
          'no private-use scheme on the callback: any app could register it',
    );

    final entitlements = File('ios/Runner/Runner.entitlements')
        .readAsStringSync();
    for (final service in ['applinks', 'webcredentials']) {
      expect(
        entitlements,
        contains('<string>$service:\$(APP_LINK_DOMAIN)</string>'),
        reason: '$service is what iOS needs to hand the callback back',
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
    expect(
      File('android/app/build.gradle.kts').readAsStringSync(),
      contains('manifestPlaceholders["appLinkDomain"] = "$_domain"'),
      reason: 'both platforms read one build-time default',
    );
  });

  test('the_signed_mac_app_claims_the_callback_domain', () {
    // Without webcredentials macOS ends an https sign-in at once and calls it cancelled.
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

    // The two files differ in the claimed domain only.
    final keys = RegExp('<key>(.*)</key>');
    Set<String> keysOf(String text) => {
      for (final match in keys.allMatches(text)) match[1]!,
    };
    expect(keysOf(signed), {
      ...keysOf(File('macos/Runner/Release.entitlements').readAsStringSync()),
      'com.apple.developer.associated-domains',
    });
  });
}

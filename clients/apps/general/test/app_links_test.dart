// The app declares exactly its own claimed sign-in callback, and no
// private-use scheme (mobile-apps design D2, amendment A1).

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every `<intent-filter>` of the manifest, as raw text.
List<String> _intentFilters(String manifest) =>
    RegExp(r'<intent-filter[\s\S]*?</intent-filter>')
        .allMatches(manifest)
        .map((match) => match.group(0)!)
        .toList();

void main() {
  test('general_app_declares_only_its_callback_path_and_no_oauth_scheme', () {
    final manifest = File('android/app/src/main/AndroidManifest.xml')
        .readAsStringSync();
    final browserFilters = _intentFilters(manifest)
        .where((filter) => filter.contains('android.intent.action.VIEW'))
        .toList();

    expect(
      browserFilters,
      hasLength(1),
      reason: 'one App Link filter for the sign-in callback, no other scheme',
    );
    final filter = browserFilters.single;
    expect(filter, contains('android:autoVerify="true"'));
    expect(filter, contains('android.intent.category.BROWSABLE'));
    expect(filter, contains('android:scheme="https"'));
    expect(filter, contains('android:host="stube.58lab.org"'));
    expect(filter, contains('android:path="/oauth/app-callback/general"'));
    expect(
      filter,
      isNot(contains('/oauth/app-callback/photos')),
      reason: 'the Photos app claims the other path',
    );
    expect(
      manifest,
      isNot(contains('dev.stube.general')),
      reason: 'no private-use scheme: any app could register it',
    );

    final entitlements = File('ios/Runner/Runner.entitlements')
        .readAsStringSync();
    expect(entitlements, contains('<string>applinks:stube.58lab.org</string>'));
    expect(
      File('ios/Runner.xcodeproj/project.pbxproj').readAsStringSync(),
      contains('CODE_SIGN_ENTITLEMENTS = Runner/Runner.entitlements;'),
      reason: 'the entitlements file is actually used by the Runner target',
    );
  });
}

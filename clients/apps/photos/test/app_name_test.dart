// The app is called "Stube Photos" on both platforms (photos-share-import, requirement "The app is
// called Stube Photos on both platforms"): the launcher and the share sheet read it from the
// manifest and the Info.plist, Recents from the app's own title. Source-level checks: no platform.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _name = 'Stube Photos';

String _read(String path) => File(path).readAsStringSync();

void main() {
  final manifest = _read('android/app/src/main/AndroidManifest.xml');
  final plist = _read('ios/Runner/Info.plist');

  /// The text of the `<string>` that follows a key of the Info.plist.
  String plistValue(String key) =>
      RegExp('<key>$key</key>\\s*<string>([^<]*)</string>')
          .firstMatch(plist)![1]!;

  /// The `android:label` of the first tag called [tag] (an application or an activity).
  String? labelOf(String tag, {String? named}) {
    final start = named == null
        ? manifest.indexOf('<$tag')
        : manifest.lastIndexOf(
            '<$tag',
            manifest.indexOf('android:name="$named"'),
          );
    final end = manifest.indexOf('>', start);
    return RegExp(r'android:label="([^"]*)"')
        .firstMatch(manifest.substring(start, end))?[1];
  }

  test('the_launcher_and_the_share_sheet_carry_one_name_on_both_platforms', () {
    expect(labelOf('application'), _name);
    expect(plistValue('CFBundleDisplayName'), _name);
    expect(plistValue('CFBundleName'), _name);
  });

  test(
    'the_share_target_and_the_launcher_activity_take_the_name_of_the_app',
    () {
      expect(labelOf('activity', named: '.ShareReceiverActivity'), isNull);
      expect(labelOf('activity', named: '.MainActivity'), isNull);
    },
  );

  test('the_app_calls_itself_the_same_in_recents', () {
    expect(_read('lib/main.dart'), contains("title: '$_name'"));
  });
}

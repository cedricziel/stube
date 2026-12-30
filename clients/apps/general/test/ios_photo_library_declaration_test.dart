// Hub hands photo and video copies to the iOS share sheet, whose "Save Image" and "Save Video"
// need the add-only usage text: without it iOS ends the app. The same holds for the camera, which
// iOS offers when somebody adds a letter to Files.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('says why it adds to the photo library', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    expect(
      plist,
      matches(
        RegExp(
          r'<key>NSPhotoLibraryAddUsageDescription</key>\s*<string>[^<]+</string>',
        ),
      ),
    );
    expect(plist, isNot(contains('<key>NSPhotoLibraryUsageDescription</key>')));
  });

  test('says why it uses the camera', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    expect(
      plist,
      matches(
        RegExp(
          r'<key>NSCameraUsageDescription</key>\s*<string>[^<]*letter[^<]*</string>',
        ),
      ),
    );
  });

  test('says why it asks in German too', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    final german = File('ios/Runner/de.lproj/InfoPlist.strings')
        .readAsStringSync();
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
}

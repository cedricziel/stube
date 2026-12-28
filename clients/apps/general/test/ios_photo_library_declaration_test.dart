// Hub hands photo and video copies to the iOS share sheet, whose "Save Image" and "Save Video"
// need the add-only usage text: without it iOS ends the app.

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
}

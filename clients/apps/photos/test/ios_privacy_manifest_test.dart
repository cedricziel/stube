// The iOS app declares the one required-reason API it uses itself: the free space of the staging
// volume (`StagingSpace.swift`), read only to decide whether a copy fits and never sent or kept.
// These check what is declared and bundled; App Store processing of the manifest is the signed
// build's to confirm.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

String _read(String path) => File(path).readAsStringSync();

void main() {
  final manifest = _read('ios/Runner/PrivacyInfo.xcprivacy');
  final project = _read('ios/Runner.xcodeproj/project.pbxproj');

  test('the_manifest_declares_disk_space_for_checking_room_to_write', () {
    expect(
      RegExp(
        r'<key>NSPrivacyAccessedAPIType</key>\s*<string>NSPrivacyAccessedAPICategoryDiskSpace</string>\s*'
        r'<key>NSPrivacyAccessedAPITypeReasons</key>\s*<array>\s*<string>E174\.1</string>\s*</array>',
      ).hasMatch(manifest),
      isTrue,
    );
  });

  test('the_manifest_declares_no_tracking', () {
    expect(
      RegExp(r'<key>NSPrivacyTracking</key>\s*<false/>').hasMatch(manifest),
      isTrue,
    );
    expect(
      RegExp(r'<key>NSPrivacyTrackingDomains</key>\s*<array/>')
          .hasMatch(manifest),
      isTrue,
    );
  });

  test('the_runner_target_copies_the_manifest_into_the_app', () {
    final runner = RegExp(
      r'/\* Runner \*/ = \{\s*isa = PBXNativeTarget;[\s\S]*?buildPhases = \(([\s\S]*?)\);',
    ).firstMatch(project)!.group(1)!;
    final resources = RegExp(r'(\w{24}) /\* Resources \*/')
        .firstMatch(runner)!
        .group(1)!;
    final phase = RegExp(
      '$resources /\\* Resources \\*/ = \\{[\\s\\S]*?files = \\(([\\s\\S]*?)\\);',
    ).firstMatch(project)!.group(1)!;

    expect(phase, contains('PrivacyInfo.xcprivacy in Resources'));
    expect(project, contains('path = PrivacyInfo.xcprivacy;'));
  });

  test('the_only_reader_of_free_space_answers_dart_and_nothing_else', () {
    final swift = _read('ios/Runner/StagingSpace.swift');

    expect(swift, contains('volumeAvailableCapacityForImportantUsageKey'));
    expect(swift, isNot(contains('NSLog')));
    expect(swift, isNot(contains('print(')));
    expect(swift, isNot(contains('URLSession')));
  });
}

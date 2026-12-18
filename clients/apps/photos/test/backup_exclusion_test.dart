// The app's own folder is out of every device backup and transfer: Android by
// manifest rules, iOS by a flag the Runner sets (mobile-apps design D3). These
// check what is declared; whether a real backup honours it is a manual device
// check (clients/TESTING.md), never claimed here.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/app_storage.dart';

String _read(String path) => File(path).readAsStringSync();

/// The `<exclude>` elements of the first element named [section].
List<String> _excludes(String xml, String section) {
  final block = RegExp('<$section>([\\s\\S]*?)</$section>')
      .firstMatch(xml)!
      .group(1)!;
  return RegExp(r'<exclude\s+domain="(\w+)"\s+path="([^"]+)"\s*/>')
      .allMatches(block)
      .map((m) => '${m[1]}:${m[2]}')
      .toList();
}

void main() {
  const folder = 'file:${AppStorage.directoryName}';

  test('manifest_declares_both_backup_rule_files_and_keeps_backup_off', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');

    expect(manifest, contains('android:allowBackup="false"'));
    expect(
      manifest,
      contains('android:dataExtractionRules="@xml/data_extraction_rules"'),
      reason: 'Android 12 and newer',
    );
    expect(
      manifest,
      contains('android:fullBackupContent="@xml/full_backup_content"'),
      reason: 'Android 11 and older',
    );
  });

  test('android_12_rules_exclude_the_folder_from_cloud_and_transfer', () {
    final xml = _read('android/app/src/main/res/xml/data_extraction_rules.xml');

    expect(_excludes(xml, 'cloud-backup'), contains(folder));
    expect(_excludes(xml, 'device-transfer'), contains(folder));
  });

  test('android_11_rules_exclude_the_folder', () {
    final xml = _read('android/app/src/main/res/xml/full_backup_content.xml');

    expect(_excludes(xml, 'full-backup-content'), contains(folder));
  });

  test('the_runner_sets_the_exclusion_flag_on_the_path_dart_sends', () {
    final swift = _read('ios/Runner/AppDelegate.swift');

    expect(swift, contains('"$appStorageChannelName"'));
    expect(swift, contains('"$excludeFromBackupMethod"'));
    expect(swift, contains('isExcludedFromBackup = true'));
    expect(swift, contains('setResourceValues'));
    expect(
      swift,
      contains('FlutterError('),
      reason: 'a failure reaches Dart; it is never reported as success',
    );
  });

  test('no_comment_claims_the_folder_holds_only_non_secret_records', () {
    for (final path in [
      '../../packages/stube_core/lib/src/app_storage.dart',
      'android/app/src/main/AndroidManifest.xml',
      'android/app/src/main/res/xml/data_extraction_rules.xml',
      'android/app/src/main/res/xml/full_backup_content.xml',
      'ios/Runner/AppDelegate.swift',
      '../../TESTING.md',
    ]) {
      final text = _read(path).replaceAll(RegExp(r'\s+'), ' ');
      expect(text, isNot(contains('non-secret records')), reason: path);
      expect(text, isNot(contains('holds no secret, only')), reason: path);
    }
    expect(
      _read('../../packages/stube_core/lib/src/app_storage.dart'),
      contains('session id'),
    );
    expect(_read('../../TESTING.md'), contains('session id'));
  });
}

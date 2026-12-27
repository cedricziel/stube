// The app's own folder is out of every device backup and transfer: Android by
// manifest rules, iOS by a flag the Runner sets (mobile-apps design D3). These
// check what is declared; whether a real backup honours it is a manual device
// check (clients/TESTING.md), never claimed here.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/general_storage.dart';
import 'package:stube_core/flutter.dart';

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
  test('release_build_can_connect_to_the_server', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');
    expect(
      manifest,
      contains('<uses-permission android:name="android.permission.INTERNET"'),
    );
  });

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

  test('both_rule_files_exclude_the_apps_folder', () {
    final extraction = _read(
      'android/app/src/main/res/xml/data_extraction_rules.xml',
    );
    final full = _read('android/app/src/main/res/xml/full_backup_content.xml');

    expect(_excludes(extraction, 'cloud-backup'), contains(folder));
    expect(_excludes(extraction, 'device-transfer'), contains(folder));
    expect(_excludes(full, 'full-backup-content'), contains(folder));
  });

  test('the_runner_sets_the_exclusion_flag_on_the_path_dart_sends', () {
    final swift = _read('ios/Runner/AppDelegate.swift');

    expect(swift, contains('"$generalStorageChannelName"'));
    expect(swift, contains('"$excludeFromBackupMethod"'));
    expect(swift, contains('isExcludedFromBackup = true'));
    expect(
      swift,
      contains('FlutterError('),
      reason: 'a failure reaches Dart; it is never reported as success',
    );
  });

  test('the_macos_runner_sets_the_exclusion_flag_on_the_path_dart_sends', () {
    final swift = _read('macos/Runner/MainFlutterWindow.swift');

    expect(swift, contains('"$generalStorageChannelName"'));
    expect(swift, contains('"$excludeFromBackupMethod"'));
    expect(swift, contains('isExcludedFromBackup = true'));
    expect(swift, contains('FlutterError('));
  });

  test('the_runner_answers_the_sign_in_channel_dart_uses', () {
    expect(
      _read('ios/Runner/AuthenticationSessionCoordinator.swift'),
      contains('"dev.stube.general/auth"'),
    );
    expect(
      _read('lib/general_browser.dart'),
      contains("MethodChannel('dev.stube.general/auth')"),
    );
  });

  test(
    'the_macos_runner_answers_the_storage_channel_before_account_storage',
    () {
      final swift = _read('macos/Runner/MainFlutterWindow.swift');

      expect(swift, contains('"$generalStorageChannelName"'));
      expect(swift, contains('"$excludeFromBackupMethod"'));
      expect(swift, contains('isExcludedFromBackup = true'));
      expect(swift, contains('FlutterError('));
    },
  );
}

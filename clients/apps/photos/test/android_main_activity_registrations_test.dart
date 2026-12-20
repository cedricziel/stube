// Every Photos plugin is registered by hand in `MainActivity.configureFlutterEngine`: the backup
// ones from main (media store, photo save, staging space, device conditions) and the share intake
// (photos-share-import 4.2b). A merge that drops or doubles one is caught here, as a source check;
// the Kotlin itself is compiled by the adapter recipe in the pull request.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  final source = File(
    'android/app/src/main/kotlin/dev/stube/photos/MainActivity.kt',
  ).readAsStringSync();
  final registered = RegExp(r'flutterEngine\.plugins\.add\((\w+)\(\)\)')
      .allMatches(source.replaceAll(RegExp(r'//.*'), ''))
      .map((m) => m[1]!)
      .toList();

  test('main_activity_registers_backup_and_share_plugins_once_each', () {
    expect(registered, [
      'MediaStoreBridgePlugin',
      'PhotoSavePlugin',
      'StagingSpacePlugin',
      'DeviceConditionsPlugin',
      'ShareIntakePlugin',
    ]);
  });

  test('every_registered_plugin_is_a_class_of_the_app', () {
    final dir = Directory('android/app/src/main/kotlin/dev/stube/photos');
    final text = dir
        .listSync()
        .whereType<File>()
        .map((f) => f.readAsStringSync())
        .join('\n');
    for (final name in registered) {
      expect(text, contains('class $name'), reason: name);
    }
  });

  test('a_share_is_read_once_and_cleared', () {
    expect(source, contains('ShareIntakePlugin.deliver('));
    expect(source, contains('setIntent(Intent())'));
    expect(source, contains('if (savedInstanceState == null)'));
  });
}

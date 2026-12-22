// The share intake is live in `MainActivity` (photos-share-import 4.2, final activation): it registers
// `ShareIntakePlugin` beside the backup plugins and hands every share intent to it once, from
// `onCreate` (a fresh start only: a recreated activity must not read the same intent again) and
// `onNewIntent`. The plugin code itself (`ShareIntakePlugin`, `ShareChannel`, `IntentSnapshotReader`,
// ...) is covered by its JVM tests.
//
// These are source-level checks: `MainActivity` cannot run on the JVM; Gradle compiles it.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _dir = 'android/app/src/main/kotlin/dev/stube/photos';

/// What final activation put into `MainActivity`: the registration and the two hooks that hand a
/// share to the intake.
const activation = '''
        flutterEngine.plugins.add(ShareIntakePlugin())
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) consume(intent)
    }
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        consume(intent)
    }
    private fun consume(received: Intent?) {
        if (ShareIntakePlugin.deliver(received)) setIntent(Intent())
    }
''';

String _strip(String source) => source
    .replaceAll(RegExp(r'/\*[\s\S]*?\*/'), '')
    .replaceAll(RegExp(r'//.*'), '');

void main() {
  final activity = _strip(File('$_dir/MainActivity.kt').readAsStringSync());
  final registered = RegExp(r'flutterEngine\.plugins\.add\((\w+)\(\)\)')
      .allMatches(activity)
      .map((m) => m[1]!)
      .toList();

  test('main_activity_registers_the_backup_plugins_and_the_share_intake', () {
    expect(registered, [
      'MediaStoreBridgePlugin',
      'PhotoSavePlugin',
      'StagingSpacePlugin',
      'DeviceConditionsPlugin',
      'ShareIntakePlugin',
    ], reason: 'the share intake is registered once, after the backup plugins');
  });

  test('main_activity_hands_a_share_to_the_intake_once', () {
    String collapse(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();
    final hooks = collapse(activation.substring(activation.indexOf('\n') + 1));

    expect(
      collapse(activity),
      contains(hooks),
      reason: 'onCreate (fresh start only), onNewIntent and consume, exactly',
    );
    expect(activity, contains('import android.content.Intent'));
    expect(activity, contains('import android.os.Bundle'));
    // The activity never reads an intent itself: the plugin snapshots it, as plain values.
    for (final reader in [
      'ACTION_SEND',
      'EXTRA_STREAM',
      'contentResolver',
      'clipData',
    ]) {
      expect(activity, isNot(contains(reader)), reason: reader);
    }
    // A consumed intent is replaced, so a recreation cannot deliver it again.
    expect('setIntent('.allMatches(activity).length, 1);
  });

  test(
    'nothing_outside_the_plugin_file_and_the_activity_reaches_the_share_intake',
    () {
      final files = Directory(_dir)
          .listSync(recursive: true)
          .whereType<File>()
          .where((f) => f.path.endsWith('.kt'))
          .where((f) => !f.path.endsWith('/ShareIntakePlugin.kt'))
          .where((f) => !f.path.endsWith('/MainActivity.kt'));
      for (final file in files) {
        final text = _strip(file.readAsStringSync());
        expect(text, isNot(contains('ShareIntakePlugin')), reason: file.path);
        expect(text, isNot(contains('IntentReader')), reason: file.path);
      }
      final lib = Directory('lib')
          .listSync(recursive: true)
          .whereType<File>()
          .where(
            (f) => f.path.endsWith('.dart') && !f.path.contains('lib/import/'),
          );
      for (final file in lib) {
        expect(
          file.readAsStringSync(),
          isNot(contains('dev.stube.photos/share_intake')),
          reason: file.path,
        );
      }
    },
  );

  test('the_plugin_code_the_activity_relies_on_is_there', () {
    final plugin = File('$_dir/ShareIntakePlugin.kt').readAsStringSync();
    expect(plugin, contains('class ShareIntakePlugin'));
    expect(plugin, contains('fun deliver('));
    for (final name in [
      'ShareChannel.kt',
      'IntentSnapshotReader.kt',
      'ShareIntake.kt',
      'ShareHolder.kt',
      'ShareCopy.kt',
    ]) {
      expect(File('$_dir/$name').existsSync(), isTrue, reason: name);
    }
  });

  test('every_registered_plugin_is_a_class_of_the_app', () {
    final text = Directory(_dir)
        .listSync()
        .whereType<File>()
        .map((f) => f.readAsStringSync())
        .join('\n');
    for (final name in registered) {
      expect(text, contains('class $name'), reason: name);
    }
  });

  test('the_activation_registers_the_share_plugin_and_reads_a_share_once', () {
    final lines = activation.trim().split('\n').map((l) => l.trim()).toList();
    expect(lines.first, 'flutterEngine.plugins.add(ShareIntakePlugin())');
    final body = activation;
    expect(body, contains('if (savedInstanceState == null) consume(intent)'));
    expect(body, contains('override fun onNewIntent(intent: Intent)'));
    expect(
      body,
      contains('if (ShareIntakePlugin.deliver(received)) setIntent(Intent())'),
    );
    expect(
      File('$_dir/ShareIntakePlugin.kt').readAsStringSync(),
      contains('fun deliver(intent: Intent?): Boolean'),
    );
  });
}

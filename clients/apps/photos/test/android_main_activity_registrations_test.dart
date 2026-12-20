// The share intake's native activation is deferred (photos-share-import 4.2, ACTIVATION FOLLOW-UP):
// until final activation `MainActivity` registers only the backup plugins and has no share hook, so
// an explicit `ACTION_SEND` intent is neither consumed nor retained (no URI snapshot is kept without
// a consumer) and nothing is copied or granted. The plugin code itself (`ShareIntakePlugin`,
// `ShareChannel`, `IntentSnapshotReader`, ...) stays and is covered by its JVM tests.
//
// These are source-level checks: `MainActivity` cannot run on the JVM and the Kotlin is compiled
// only by the adapter recipe in the pull request, never by Gradle on the machine that wrote this.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _dir = 'android/app/src/main/kotlin/dev/stube/photos';

/// What the final activation puts back into `MainActivity` (data, not applied): the registration
/// and the two hooks that hand a share to the intake. The activation change adds exactly this and
/// flips `main_activity_has_no_share_hook_before_final_activation` and
/// `main_activity_registers_only_the_backup_plugins_before_final_activation`.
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

  test(
    'main_activity_registers_only_the_backup_plugins_before_final_activation',
    () {
      expect(
        registered,
        [
          'MediaStoreBridgePlugin',
          'PhotoSavePlugin',
          'StagingSpacePlugin',
          'DeviceConditionsPlugin',
        ],
        reason:
            'ShareIntakePlugin is registered at final activation, not before',
      );
    },
  );

  test('main_activity_has_no_share_hook_before_final_activation', () {
    // No hook that could read an intent: an explicit SEND is not consumed, its URIs are not
    // snapshotted and nothing is retained without a consumer.
    for (final hook in [
      'ShareIntakePlugin',
      'deliver(',
      'onNewIntent',
      'onCreate',
      'setIntent',
      'consume',
      'savedInstanceState',
      'ACTION_SEND',
    ]) {
      expect(activity, isNot(contains(hook)), reason: hook);
    }
  });

  test('nothing_outside_the_plugin_file_reaches_the_share_intake_before_final_activation', () {
    final files = Directory(_dir)
        .listSync(recursive: true)
        .whereType<File>()
        .where((f) => f.path.endsWith('.kt'))
        .where((f) => !f.path.endsWith('/ShareIntakePlugin.kt'));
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
  });

  test('the_plugin_code_stays_for_final_activation', () {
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

  test(
    'the_activation_to_add_registers_the_share_plugin_and_reads_a_share_once',
    () {
      final lines = activation.trim().split('\n').map((l) => l.trim()).toList();
      expect(lines.first, 'flutterEngine.plugins.add(ShareIntakePlugin())');
      final body = activation;
      expect(body, contains('if (savedInstanceState == null) consume(intent)'));
      expect(body, contains('override fun onNewIntent(intent: Intent)'));
      expect(
        body,
        contains(
          'if (ShareIntakePlugin.deliver(received)) setIntent(Intent())',
        ),
      );
      expect(
        File('$_dir/ShareIntakePlugin.kt').readAsStringSync(),
        contains('fun deliver(intent: Intent?): Boolean'),
      );
    },
  );
}

// The share intake is live (photos-share-import 4.2, final activation): `MainActivity` registers
// `ShareIntakePlugin` beside the backup plugins and nothing else; a share is taken by
// `ShareReceiverActivity`, which hands it to the plugin once and starts `MainActivity` with the
// launcher's own intent, so a share never decides what happens to the app's task (a sign-in page
// open in it stays open). The plugin code itself (`ShareIntakePlugin`, `ShareChannel`,
// `IntentSnapshotReader`, `ShareHolder`, ...) is covered by its JVM tests.
//
// These are source-level checks: the activities cannot run on the JVM; Gradle compiles them.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _dir = 'android/app/src/main/kotlin/dev/stube/photos';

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

  test('main_activity_takes_no_part_in_a_share', () {
    // The activity never reads an intent: the receiver does, and the plugin snapshots it as plain
    // values. No hook here means no second engine and no second reading.
    for (final part in [
      'onCreate',
      'onNewIntent',
      'setIntent',
      'consume',
      'deliver',
      'ACTION_SEND',
      'EXTRA_STREAM',
      'contentResolver',
      'clipData',
    ]) {
      expect(activity, isNot(contains(part)), reason: part);
    }
  });

  group('the share receiver', () {
    final receiver = _strip(
      File('$_dir/ShareReceiverActivity.kt').readAsStringSync(),
    );
    String collapse(String text) => text.replaceAll(RegExp(r'\s+'), ' ').trim();

    test('hands_the_share_to_the_intake_once_and_only_on_a_fresh_start', () {
      expect(
        collapse(receiver),
        contains(
          'if (savedInstanceState == null) { ProcessGrants.attach(this) '
          'if (ShareIntakePlugin.deliver(intent, packageName)) startActivity(launcher()) } '
          'finish()',
        ),
        reason:
            'a recreation reads nothing again; the activity always finishes',
      );
      for (final reader in ['contentResolver', 'EXTRA_STREAM', 'clipData']) {
        expect(receiver, isNot(contains(reader)), reason: reader);
      }
    });

    test('starts_the_app_with_the_intent_the_launcher_uses', () {
      expect(
        collapse(receiver),
        contains(
          'Intent(Intent.ACTION_MAIN) .addCategory(Intent.CATEGORY_LAUNCHER) '
          '.setComponent(ComponentName(this, MainActivity::class.java)) '
          '.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or '
          'Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)',
        ),
      );
      // Nothing of the share goes along, and nothing that would clear the task above the app.
      for (final part in [
        'putExtra',
        'setData',
        'setType',
        'setClipData',
        'CLEAR_TOP',
        'CLEAR_TASK',
        'SINGLE_TOP',
        'GRANT_READ',
      ]) {
        expect(receiver, isNot(contains(part)), reason: part);
      }
    });
  });

  test('the_grant_is_taken_by_the_plugin_and_given_back_by_the_holder', () {
    final plugin = File('$_dir/ShareIntakePlugin.kt').readAsStringSync();
    final holder = File('$_dir/ShareHolder.kt').readAsStringSync();
    expect(plugin, contains('holder.take(ShareIntake.parse(snapshot))'));
    expect(
      plugin,
      contains('ShareHolder(grants = CountedGrants(ProcessGrants))'),
    );
    expect(plugin, contains('Intent.FLAG_GRANT_READ_URI_PERMISSION'));
    expect(plugin, contains('revokeUriPermission(context.packageName'));
    expect(holder, contains('release(ended.parsed)'));
    expect(holder, contains('release(parsed)'));
  });

  test(
    'nothing_outside_the_plugin_file_and_the_activity_reaches_the_share_intake',
    () {
      final files = Directory(_dir)
          .listSync(recursive: true)
          .whereType<File>()
          .where((f) => f.path.endsWith('.kt'))
          .where((f) => !f.path.endsWith('/ShareIntakePlugin.kt'))
          .where((f) => !f.path.endsWith('/MainActivity.kt'))
          .where((f) => !f.path.endsWith('/ShareReceiverActivity.kt'));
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
}

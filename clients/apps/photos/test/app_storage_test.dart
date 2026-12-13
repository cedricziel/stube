// The app keeps its non-secret files in one app-private folder that is kept
// out of device backups before anything is written to it (mobile-apps design
// D3). Secrets are never in it: they live in the keystore.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/app_storage.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  late Directory support;
  late List<MethodCall> calls;
  late List<String> reports;
  Future<Object?> Function(MethodCall call) handler = (_) async => true;

  Future<Directory> supportDirectory() async => support;

  void mockChannel() => TestDefaultBinaryMessengerBinding
      .instance
      .defaultBinaryMessenger
      .setMockMethodCallHandler(appStorageChannel, (call) => handler(call));

  setUp(() async {
    support = await Directory.systemTemp.createTemp('stube-photos-support');
    calls = [];
    reports = [];
    handler = (call) async {
      calls.add(call);
      return true;
    };
    mockChannel();
  });

  tearDown(() async {
    debugDefaultTargetPlatformOverride = null;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(appStorageChannel, null);
    await support.delete(recursive: true);
  });

  test('open_excludes_the_folder_from_backup_before_returning_it', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    final seen = <String>[];
    handler = (call) async {
      calls.add(call);
      final directory = Directory(
        (call.arguments as Map<Object?, Object?>)['path']! as String,
      );
      seen.add(
        'exists=${directory.existsSync()} '
        'entries=${directory.listSync().length}',
      );
      return true;
    };

    final storage = await AppStorage.open(
      supportDirectory: supportDirectory,
      report: reports.add,
    );

    expect(storage.base.path, '${support.path}/stube');
    expect(calls, hasLength(1), reason: 'once');
    expect(calls.single.method, excludeFromBackupMethod);
    expect(calls.single.arguments, {'path': storage.base.path});
    expect(seen, ['exists=true entries=0'], reason: 'created, still empty');
    expect(storage.exclusion, BackupExclusion.excluded);
    expect(reports, isEmpty);
    expect(storage.base.listSync(), isEmpty, reason: 'opening writes nothing');
  });

  test('a_failed_exclusion_is_reported_plainly_and_does_not_block', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    handler = (call) async => throw PlatformException(
      code: 'exclude_failed',
      message: 'file:///private/var/secret-path',
    );

    final storage = await AppStorage.open(
      supportDirectory: supportDirectory,
      report: reports.add,
    );

    expect(storage.exclusion, BackupExclusion.failed);
    expect(storage.base.existsSync(), isTrue, reason: 'still usable');
    expect(reports, hasLength(1));
    expect(reports.single, contains('exclude_failed'));
    expect(
      reports.single,
      isNot(contains(support.path)),
      reason: 'a diagnostic, not a path',
    );
    expect(storage.diagnostic, reports.single);
  });

  test('a_missing_native_handler_is_a_failure_not_a_pass', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(appStorageChannel, null);

    final storage = await AppStorage.open(
      supportDirectory: supportDirectory,
      report: reports.add,
    );

    expect(storage.exclusion, BackupExclusion.failed);
    expect(reports, hasLength(1));
  });

  test('a_native_answer_that_is_not_success_is_a_failure', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    handler = (call) async => false;

    final storage = await AppStorage.open(
      supportDirectory: supportDirectory,
      report: reports.add,
    );

    expect(storage.exclusion, BackupExclusion.failed);
  });

  test('android_relies_on_the_manifest_rules_and_calls_nothing', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;

    final storage = await AppStorage.open(
      supportDirectory: supportDirectory,
      report: reports.add,
    );

    expect(calls, isEmpty);
    expect(storage.exclusion, BackupExclusion.rules);
    expect(storage.base.existsSync(), isTrue);
    expect(reports, isEmpty);
  });

  test('the_servers_file_lives_in_the_excluded_folder', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;

    final storage = await AppStorage.open(supportDirectory: supportDirectory);

    expect(storage.serversFile.path, '${storage.base.path}/servers.json');
  });

  test('dart_excludes_before_anything_can_be_built_on_the_folder', () {
    final source = File('lib/app_storage.dart').readAsStringSync();
    final created = source.indexOf('create(recursive: true)');
    final excluded = source.indexOf('invokeMethod');
    // The Android path returns early: it calls nothing, the manifest rules do.
    final returned = source.lastIndexOf('return AppStorage._(');
    expect(created, greaterThan(-1));
    expect(excluded, greaterThan(created), reason: 'the folder exists first');
    expect(returned, greaterThan(excluded), reason: 'nothing before the flag');

    // Whatever builds account or server storage takes its folder from here.
    for (final file in Directory('lib').listSync().whereType<File>()) {
      final text = file.readAsStringSync();
      if (text.contains('AccountSessions(') ||
          text.contains('FileServerStorage(')) {
        expect(
          text,
          contains('AppStorage'),
          reason: '${file.path} builds storage without AppStorage',
        );
      }
    }
  });
}

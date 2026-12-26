// The app keeps its private files in one folder that is kept out of device
// backups before anything is written to it (mobile-apps design D3). The
// accounts' records (issuer, subject, household, session id) are not secrets
// but are private, so account storage is handed out only once the exclusion is
// verified; the server list is always usable. Secrets are never in the folder:
// they live in the keystore.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/app_storage.dart';

/// A channel whose calls end in [error], however a real one could.
class _ThrowingChannel extends MethodChannel {
  const _ThrowingChannel(this.error) : super(appStorageChannelName);

  final Object error;

  @override
  Future<T?> invokeMethod<T>(String method, [dynamic arguments]) async =>
      throw error;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  late Directory support;
  late List<MethodCall> calls;
  late List<String> reports;
  Future<Object?> Function(MethodCall call) handler = (_) async => true;

  Future<Directory> supportDirectory() async => support;

  setUp(() async {
    support = await Directory.systemTemp.createTemp('stube-photos-support');
    calls = [];
    reports = [];
    handler = (call) async {
      calls.add(call);
      return true;
    };
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(appStorageChannel, (call) => handler(call));
  });

  tearDown(() async {
    debugDefaultTargetPlatformOverride = null;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(appStorageChannel, null);
    await support.delete(recursive: true);
  });

  Future<AppStorage> open({MethodChannel? channel}) => AppStorage.open(
    supportDirectory: supportDirectory,
    channel: channel ?? appStorageChannel,
    report: reports.add,
  );

  /// The folder if granted; fails the test with the reason if not.
  Directory granted(AppStorage storage) => switch (storage.accounts) {
    AccountFolderGranted(:final base) => base,
    AccountFolderRefused(:final reason) => fail('refused: $reason'),
  };

  String refusedWith(AppStorage storage) => switch (storage.accounts) {
    AccountFolderRefused(:final reason) => reason,
    AccountFolderGranted() => fail('granted'),
  };

  /// The server list works whatever the exclusion did.
  void expectServersUsable(AppStorage storage) {
    storage.serversFile.writeAsStringSync('{"servers":[]}');
    expect(storage.serversFile.readAsStringSync(), '{"servers":[]}');
    expect(storage.serversFile.path, startsWith(support.path));
  }

  test('photos_opens_its_storage_on_its_own_channel', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;

    await openPhotosStorage(supportDirectory: supportDirectory);

    expect(appStorageChannelName, 'dev.stube.photos/storage');
    expect(calls.single.method, excludeFromBackupMethod);
  });

  group('verified exclusion grants account storage', () {
    test('ios_true_from_the_runner_after_the_folder_exists', () async {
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

      final storage = await open();

      expect(calls, hasLength(1), reason: 'once');
      expect(calls.single.method, excludeFromBackupMethod);
      expect(calls.single.arguments, {'path': '${support.path}/stube'});
      expect(seen, ['exists=true entries=0'], reason: 'created, still empty');
      expect(storage.exclusion, BackupExclusion.excluded);
      expect(granted(storage).path, '${support.path}/stube/accounts-root');
      expect(granted(storage).existsSync(), isTrue);
      expect(reports, isEmpty);
      expect(storage.serversFile.path, '${support.path}/stube/servers.json');
    });

    test('macos_true_from_the_runner_after_the_folder_exists', () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
      final seen = <String>[];
      handler = (call) async {
        calls.add(call);
        final directory = Directory(
          (call.arguments as Map<Object?, Object?>)['path']! as String,
        );
        seen.add('exists=${directory.existsSync()}');
        return true;
      };

      final storage = await open();

      expect(calls, hasLength(1));
      expect(calls.single.method, excludeFromBackupMethod);
      expect(calls.single.arguments, {'path': '${support.path}/stube'});
      expect(seen, ['exists=true']);
      expect(storage.exclusion, BackupExclusion.excluded);
      expect(granted(storage).existsSync(), isTrue);
      expect(reports, isEmpty);
    });

    test(
      'android_manifest_rules_are_the_verification_and_call_nothing',
      () async {
        debugDefaultTargetPlatformOverride = TargetPlatform.android;

        final storage = await open();

        expect(calls, isEmpty);
        expect(storage.exclusion, BackupExclusion.rules);
        expect(granted(storage).existsSync(), isTrue);
        expect(reports, isEmpty);
      },
    );
  });

  group('anything else refuses account storage and keeps the server list', () {
    for (final (name, answer, reason) in <(String, Object? Function(), String)>[
      ('false', () => false, 'not_confirmed'),
      ('null', () => null, 'not_confirmed'),
      (
        'a_plugin_error',
        () => throw PlatformException(code: 'exclude_failed'),
        'exclude_failed',
      ),
      (
        'a_code_that_looks_like_a_path',
        () => throw PlatformException(code: '/private/var/mobile/x'),
        'unknown_error',
      ),
    ]) {
      test('ios_$name', () async {
        debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
        handler = (call) async => answer();

        final storage = await open();

        expect(storage.exclusion, BackupExclusion.failed);
        expect(refusedWith(storage), reason);
        expect(reports, hasLength(1));
        expect(reports.single, contains(reason));
        expect(reports.single, isNot(contains(support.path)));
        expect(reports.single, isNot(contains('/')));
        expect(storage.diagnostic, reports.single);
        expectServersUsable(storage);
        expect(
          Directory('${support.path}/stube/accounts-root').existsSync(),
          isFalse,
          reason: 'nothing is created for accounts',
        );
      });
    }

    test('ios_a_missing_native_handler', () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(appStorageChannel, null);

      final storage = await open();

      expect(refusedWith(storage), 'no_native_handler');
      expectServersUsable(storage);
    });

    test('ios_an_unexpected_error_never_counts_as_success', () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;

      final storage = await open(
        channel: _ThrowingChannel(StateError('private /var/x')),
      );

      expect(refusedWith(storage), 'unexpected_error');
      expect(reports.single, isNot(contains('/var')));
      expectServersUsable(storage);
    });

    for (final platform in [
      TargetPlatform.linux,
      TargetPlatform.windows,
      TargetPlatform.fuchsia,
    ]) {
      test('${platform.name}_is_not_verified', () async {
        debugDefaultTargetPlatformOverride = platform;

        final storage = await open();

        expect(calls, isEmpty);
        expect(storage.exclusion, BackupExclusion.unsupported);
        expect(refusedWith(storage), 'unsupported_platform');
        expectServersUsable(storage);
      });
    }
  });

  test('retry_after_a_failure_that_then_succeeds_grants_the_folder', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    var answer = false;
    handler = (call) async {
      calls.add(call);
      return answer;
    };
    final first = await open();
    expect(refusedWith(first), 'not_confirmed');

    answer = true;
    final second = await first.retry();

    expect(calls, hasLength(2), reason: 'the exclusion is applied again');
    expect(second.exclusion, BackupExclusion.excluded);
    expect(granted(second).existsSync(), isTrue);
    expect(
      refusedWith(first),
      'not_confirmed',
      reason: 'the old result stays what it was',
    );
  });

  test('no_public_member_hands_out_an_ungated_directory', () {
    final source = File('../../packages/stube_core/lib/src/app_storage.dart')
        .readAsStringSync();
    final start = source.indexOf('class AppStorage {');
    final body = source.substring(start, source.indexOf('\n}\n', start));
    final publicDirectory = RegExp(
      r'^\s*(?:final\s+|static\s+)?Directory\??\s+(?:get\s+)?[a-z]\w*\s*[;({=]',
      multiLine: true,
    );
    expect(
      publicDirectory.allMatches(body).map((m) => m.group(0)),
      isEmpty,
      reason: 'accounts get a Directory only through AccountFolderGranted',
    );
    expect(
      RegExp(r'(Directory\??|get)\s+base\b').hasMatch(body),
      isFalse,
      reason: 'no public base',
    );
  });

  test('dart_excludes_before_anything_can_be_built_on_the_folder', () {
    final source = File('../../packages/stube_core/lib/src/app_storage.dart')
        .readAsStringSync();
    final created = source.indexOf('create(recursive: true)');
    final excluded = source.indexOf('_exclude(channel, root)');
    final granted = source.indexOf('AccountFolderGranted(base)');
    expect(created, greaterThan(-1));
    expect(excluded, greaterThan(created), reason: 'the folder exists first');
    expect(granted, greaterThan(excluded), reason: 'nothing before the flag');
    expect(source, contains('channel.invokeMethod<bool>'));

    for (final file in Directory('lib').listSync().whereType<File>()) {
      final text = file.readAsStringSync();
      if (text.contains('AccountSessions(')) {
        expect(
          text,
          contains('AccountFolderGranted'),
          reason: '${file.path} builds account storage without the grant',
        );
      }
    }
  });
}

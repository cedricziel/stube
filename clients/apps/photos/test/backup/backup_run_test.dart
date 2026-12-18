import 'dart:io';
import 'dart:isolate';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_run.dart';
import 'package:stube_core/stube_core.dart';

Future<bool> _startsInAnotherIsolate(String path) =>
    Isolate.run(() async => (await BackupRun.tryStart(File(path))) == null);

void main() {
  late Directory directory;
  late File lock;

  setUp(() {
    directory = Directory.systemTemp.createTempSync('backup_run_test');
    lock = File('${directory.path}/backup.lock');
  });
  tearDown(() => directory.deleteSync(recursive: true));

  group('one run at a time', () {
    test('second_run_exits_when_locked', () async {
      final first = await BackupRun.tryStart(lock);
      expect(first, isNotNull);

      expect(await BackupRun.tryStart(lock), isNull);

      await first!.finish();
      final next = await BackupRun.tryStart(lock);
      expect(next, isNotNull, reason: 'the finished run released it');
      await next!.finish();
    });

    test('a_run_in_another_isolate_exits_while_this_one_runs', () async {
      final run = await BackupRun.tryStart(lock);
      expect(run, isNotNull);

      expect(await _startsInAnotherIsolate(lock.path), isTrue);

      await run!.finish();
      expect(await _startsInAnotherIsolate(lock.path), isFalse);
    });

    test('finishing_twice_is_harmless', () async {
      final run = (await BackupRun.tryStart(lock))!;
      await run.finish();
      await run.finish();
      final next = await BackupRun.tryStart(lock);
      expect(next, isNotNull);
      await next!.finish();
    });

    test('an_unusable_lock_location_is_an_error_not_a_skipped_run', () async {
      File('${directory.path}/file').writeAsStringSync('x');
      expect(
        () => BackupRun.tryStart(File('${directory.path}/file/backup.lock')),
        throwsA(isA<LockFileIOError>()),
      );
    });
  });

  group('transfers at once', () {
    test('wifi_allows_two_transfers', () {
      expect(
        maxConcurrentTransfers(const NetworkState(link: NetworkLink.wifi)),
        2,
      );
    });

    test('cellular_limits_to_one_transfer', () {
      expect(
        maxConcurrentTransfers(const NetworkState(link: NetworkLink.cellular)),
        1,
      );
    });

    test('metered_wifi_and_low_data_mode_count_as_cellular', () {
      for (final network in const [
        NetworkState(link: NetworkLink.wifi, metered: true),
        NetworkState(link: NetworkLink.wifi, constrained: true),
      ]) {
        expect(maxConcurrentTransfers(network), 1);
      }
    });

    test('no_network_allows_none', () {
      expect(
        maxConcurrentTransfers(const NetworkState(link: NetworkLink.none)),
        0,
      );
    });
  });
}

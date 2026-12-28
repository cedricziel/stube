// When automatic backup counts as overdue: a day without a success, and never while it is off.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/overdue_backup.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _now = DateTime.utc(2026, 3, 10, 12);

DateTime _ago(int hours) => _now.subtract(Duration(hours: hours));

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory durable;
  var opened = 0;

  setUp(() {
    durable = Directory.systemTemp.createTempSync('stube-overdue');
    opened = 0;
  });
  tearDown(() => durable.deleteSync(recursive: true));

  Future<BackupLedger> open(File file, AccountScope scope) {
    opened++;
    return BackupLedger.open(NativeDatabase(file), scope);
  }

  /// Turns automatic backup on or off, [hours] ago.
  Future<void> choose({required bool on, required int hours}) async {
    await AutomaticBackupSwitch(durable, _scope).write(on: on);
    File('${durable.path}/$automaticBackupFileName')
        .setLastModifiedSync(_ago(hours));
  }

  /// An enrolled phone whose runs ended [runs] hours ago, oldest first, with their stop reasons.
  Future<void> ran(List<(int, String?)> runs) async {
    final ledger = await BackupLedger.open(
      NativeDatabase(File('${durable.path}/$backupLedgerFileName')),
      _scope,
    );
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Phone',
      createdAt: _ago(1000),
    );
    for (final (hours, stopReason) in runs) {
      final id = await ledger.startRun(trigger: 'scheduled', at: _ago(hours));
      await ledger.endRun(
        id,
        at: _ago(hours),
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
        stopReason: stopReason,
      );
    }
    await ledger.close();
  }

  Future<OverdueBackup?> read() => readOverdueBackup(
    durable: durable,
    scope: _scope,
    openLedger: open,
    now: _now,
  );

  test('off_is_never_overdue_and_opens_no_ledger', () async {
    await ran([(200, null), (30, 'sign-in-required')]);
    expect(await read(), isNull, reason: 'never turned on');

    await choose(on: false, hours: 100);
    expect(await read(), isNull);
    expect(opened, 0);
  });

  test('a_choice_younger_than_a_day_is_not_overdue', () async {
    await ran([(200, null)]);
    await choose(on: true, hours: 23);

    expect(await read(), isNull);
    expect(opened, 0);
  });

  test('a_success_within_the_day_is_not_overdue_whatever_came_after', () async {
    await choose(on: true, hours: 100);
    await ran([(23, null), (2, 'sign-in-required')]);

    expect(await read(), isNull);
  });

  test(
    'a_day_without_a_success_names_the_last_one_and_the_newest_reason',
    () async {
      await choose(on: true, hours: 100);
      await ran([
        (50, null),
        (26, 'waiting-for-wifi'),
        (2, 'sign-in-required'),
      ]);

      final overdue = await read();
      expect(overdue!.since.isAtSameMomentAs(_ago(50)), isTrue);
      expect(overdue.stopReason, 'sign-in-required');
    },
  );

  test('without_any_try_the_day_counts_from_the_choice', () async {
    await ran([(200, null)]);
    await choose(on: true, hours: 30);

    final overdue = await read();
    expect(overdue!.since.isAtSameMomentAs(_ago(30)), isTrue);
    expect(overdue.stopReason, isNull);
  });

  test('partial_handoffs_do_not_reset_the_day_since_completion', () async {
    await choose(on: true, hours: 100);
    await ran([(24, null), (12, 'system-full'), (3, 'system-full')]);

    final overdue = await read();
    expect(overdue, isNotNull);
    expect(overdue!.since.isAtSameMomentAs(_ago(24)), isTrue);
    expect(overdue.stopReason, 'system-full');
  });

  test('an_old_wifi_wait_cannot_hide_a_new_overdue_backup', () async {
    await choose(on: true, hours: 30);
    await ran([(50, 'waiting-for-wifi')]);

    final overdue = await read();
    expect(overdue!.since.isAtSameMomentAs(_ago(30)), isTrue);
    expect(overdue.stopReason, isNull);
    expect(overdue.waitsForPhone, isFalse);
  });

  test('only_a_wait_for_the_phone_itself_needs_nobody', () {
    bool waits(String? reason) =>
        OverdueBackup(since: _now, stopReason: reason).waitsForPhone;

    for (final reason in [
      'waiting-for-wifi',
      'waiting-for-charger',
      'battery-saver',
      'offline',
      'roaming',
    ]) {
      expect(waits(reason), isTrue, reason: reason);
    }
    for (final reason in [
      'sign-in-required',
      'no-library-access',
      'storage-full',
      'backup-folder-shared',
      'server-unreachable',
      'files-unreachable',
      'error',
      null,
    ]) {
      expect(waits(reason), isFalse, reason: '$reason');
    }
  });

  test('a_phone_that_is_not_set_up_is_not_overdue', () async {
    await choose(on: true, hours: 100);

    expect(await read(), isNull);
  });

  test('a_ledger_that_cannot_be_read_says_nothing', () async {
    await choose(on: true, hours: 100);
    File('${durable.path}/$backupLedgerFileName')
        .writeAsStringSync('no ledger');

    expect(await read(), isNull);
  });
}

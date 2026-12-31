// The phone's notice that backup is stuck: one for each stuck period, a day ahead, and taken back
// as soon as that stops being true.

import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/stuck_notice.dart';

import '../support/backup_world.dart';
import '../support/fake_stuck_notice.dart';

const _device = '01a26f42-61de-7532-a567-24ef9be60008';
const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _words = StuckNoticeWords(channel: 'c', title: 't', body: 'b');
final _start = DateTime.utc(2026, 3, 10, 12);

DateTime _at(int hours) => _start.add(Duration(hours: hours));

const _waiting = StuckReading(saved: 3, waiting: true);

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late Directory durable;
  late FakeStuckNotice phone;
  late StuckNotice notice;

  setUp(() async {
    durable = Directory.systemTemp.createTempSync('stube-stuck');
    phone = FakeStuckNotice();
    notice = StuckNotice(durable, _scope, phone);
  });
  tearDown(() => durable.deleteSync(recursive: true));

  Future<void> look(StuckReading? reading, int hours) =>
      notice.look(reading, _words, now: _at(hours));

  test('off_until_turned_on_and_then_nothing_is_scheduled_by_itself', () async {
    expect(await notice.isOn(), isFalse);
    await look(_waiting, 0);
    expect(phone.pending, isNull);

    expect(await notice.turnOn(), isTrue);
    expect(await notice.isOn(), isTrue);
  });

  test('a_refused_permission_turns_nothing_on', () async {
    phone.grants = false;
    expect(await notice.turnOn(), isFalse);
    expect(await notice.isOn(), isFalse);
  });

  test('a_day_of_waiting_schedules_one_notice', () async {
    await notice.turnOn();
    await look(_waiting, 0);
    expect(phone.pending, const Duration(hours: 24));

    await look(_waiting, 10);
    expect(phone.pending, const Duration(hours: 14));
  });

  test('a_told_period_is_not_told_twice', () async {
    await notice.turnOn();
    await look(_waiting, 0);
    phone.fire();

    await look(_waiting, 25);
    await look(_waiting, 100);
    expect(phone.pending, isNull);
    expect(phone.shown, isTrue);
  });

  test('a_saved_item_starts_the_day_again', () async {
    await notice.turnOn();
    await look(_waiting, 0);
    phone.fire();

    await look(const StuckReading(saved: 4, waiting: true), 30);
    expect(phone.shown, isFalse, reason: 'no longer true');
    expect(phone.pending, const Duration(hours: 24));
  });

  test('a_run_that_saves_moves_the_notice_on', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await notice.saved(_words, now: _at(20), waiting: true);
    expect(phone.pending, const Duration(hours: 24));
    await look(_waiting, 21);
    expect(phone.pending, const Duration(hours: 23));
  });

  test('a_run_that_saves_the_last_item_leaves_no_notice', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await notice.saved(_words, now: _at(20), waiting: false);
    expect(phone.pending, isNull, reason: 'the run may never look again');
    await look(_waiting, 40);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('nothing_waiting_takes_the_notice_back', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await look(const StuckReading(saved: 3, waiting: false), 1);
    expect(phone.pending, isNull);
    await look(_waiting, 40);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('no_notification_for_wifi_wait', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await look(const StuckReading(saved: 3, waiting: true, phoneWait: true), 1);
    expect(phone.pending, isNull);
    // The day is counted from when the phone no longer holds it up.
    await look(_waiting, 50);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('what_cannot_be_read_leaves_the_notice_as_it_is', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await look(null, 5);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('a_pause_takes_it_back_and_a_new_look_counts_a_new_day', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await notice.pause(now: _at(2));
    expect(phone.pending, isNull);
    expect(await notice.isOn(), isTrue);
    await look(_waiting, 10);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('a_schedule_that_fails_is_tried_again_by_the_next_look', () async {
    await notice.turnOn();
    phone.fails = true;
    await expectLater(look(_waiting, 0), throwsA(isA<PlatformException>()));

    phone.fails = false;
    await look(_waiting, 30);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('a_run_that_cannot_plan_anew_leaves_nothing_planned', () async {
    await notice.turnOn();
    await look(_waiting, 0);
    phone.fails = true;
    await expectLater(
      notice.saved(_words, now: _at(20), waiting: true),
      throwsA(isA<PlatformException>()),
    );

    // The plan of hour 0 was taken back, so its time passing tells nobody.
    phone.fails = false;
    await look(_waiting, 30);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('nothing_is_planned_or_told_while_notifications_are_off', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    phone.allows = false;
    await look(_waiting, 1);
    expect(phone.pending, isNull);
    await notice.saved(_words, now: _at(2), waiting: true);
    expect(phone.pending, isNull);

    phone.allows = true;
    await look(_waiting, 40);
    expect(phone.pending, const Duration(hours: 24));
  });

  test('turning_it_off_takes_it_back', () async {
    await notice.turnOn();
    await look(_waiting, 0);

    await notice.turnOff();
    expect(phone.pending, isNull);
    expect(await notice.isOn(), isFalse);
    await look(_waiting, 1);
    expect(phone.pending, isNull);
  });

  test('another_accounts_file_is_not_this_accounts_switch', () async {
    await notice.turnOn();
    const other = AccountScope(server: 'https://home.example', account: 'bea');
    expect(await StuckNotice(durable, other, phone).isOn(), isFalse);
  });

  group('the reading', () {
    Future<BackupLedger> open(File file, AccountScope scope) =>
        BackupLedger.open(NativeDatabase(file), scope);

    Future<void> enrolled({
      List<String> pending = const [],
      String? stopReason,
    }) async {
      await AutomaticBackupSwitch(durable, _scope).write(on: true);
      final ledger = await open(
        File('${durable.path}/$backupLedgerFileName'),
        _scope,
      );
      await ledger.registerDevice(
        id: _device,
        owner: _scope,
        household: 'h1',
        name: 'Phone',
        createdAt: _start,
      );
      await ledger.recordScan(_device, [
        for (final id in pending)
          ScannedResource(localId: id, resource: 'photo', modifiedAt: _start),
      ]);
      if (stopReason != null) {
        final id = await ledger.startRun(trigger: 'scheduled', at: _start);
        await ledger.endRun(
          id,
          at: DateTime.now(),
          uploaded: 0,
          skipped: 0,
          failed: 0,
          bytes: 0,
          stopReason: stopReason,
        );
      }
      await ledger.close();
      writeStuckSetup(durable, _scope);
    }

    Future<StuckReading?> read({LibrarySource? source}) => readStuck(
      durable: durable,
      scope: _scope,
      openLedger: open,
      source: source,
    );

    test('a_ledger_that_holds_unsent_items_is_waiting', () async {
      await enrolled(pending: ['a'], stopReason: 'server-unreachable');

      final reading = await read();
      expect(reading!.waiting, isTrue);
      expect(reading.phoneWait, isFalse);
    });

    test('a_refused_sign_in_counts_for_the_notice', () async {
      await enrolled(pending: ['a'], stopReason: 'sign-in-refused');

      final reading = await read();
      expect((reading!.waiting, reading.phoneWait), (true, false));
    });

    test('a_wait_for_the_phone_is_said_apart', () async {
      await enrolled(pending: ['a'], stopReason: 'waiting-for-wifi');

      expect((await read())!.phoneWait, isTrue);
    });

    test('items_the_ledger_never_saw_count_as_waiting', () async {
      await enrolled();
      expect((await read(source: WorldLibrary([])))!.waiting, isFalse);

      final library = WorldLibrary([backupWorldPhoto('new')]);
      expect((await read(source: library))!.waiting, isTrue);
    });

    test('with_automatic_backup_off_nothing_waits', () async {
      await enrolled(pending: ['a']);
      await AutomaticBackupSwitch(durable, _scope).write(on: false);

      expect((await read())!.waiting, isFalse);
    });
  });

  test('the_channel_carries_the_delay_and_the_words', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    const channel = MethodChannel(MethodChannelStuckNotice.channelName);
    final calls = <MethodCall>[];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          calls.add(call);
          return true;
        });
    const platform = MethodChannelStuckNotice();

    await platform.schedule(const Duration(hours: 24), _words);
    await platform.cancel();
    expect(await platform.ask(), isTrue);

    expect(calls.map((c) => c.method), ['schedule', 'cancel', 'ask']);
    var taps = 0;
    platform.listen(() => taps++);
    await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(
          MethodChannelStuckNotice.channelName,
          const StandardMethodCodec().encodeMethodCall(
            const MethodCall('tapped'),
          ),
          (_) {},
        );
    expect(taps, 1);
    platform.listen(null);
    expect(await platform.takeTap(), isTrue);
    expect(calls.last.method, 'takeTap');
    calls.removeLast();

    expect(calls.first.arguments, {
      'delaySeconds': 86400,
      'channel': 'c',
      'title': 't',
      'body': 'b',
    });
  });
}

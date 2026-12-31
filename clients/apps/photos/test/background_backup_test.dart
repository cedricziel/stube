// What the headless engine does before any run starts (mobile-apps 16.1, A34): it opens the app's
// folder, restores the accounts and picks the one the person selected. A phone with nobody signed
// in, or an account that was never set up for backup, is a task that is done and creates nothing; a
// folder that cannot be opened is a task to try again. The run itself is proved with
// `backup_run_start_test.dart`, over a real setup, ledger and fake system uploads.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/app_storage.dart' show AppStorage;
import 'package:photos/background_backup.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_ledger.dart' show LedgerWriteFailed;
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/stuck_notice.dart';
import 'package:sqlite3/sqlite3.dart';

import 'support/app_fixture.dart';
import 'support/backup_world.dart';
import 'support/fake_stuck_notice.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late Phone phone;
  late List<String> asked;

  HeadlessBackupParts parts({
    Future<AppStorage> Function()? open,
    BackgroundTasks? tasks,
  }) => HeadlessBackupParts(
    tasks: tasks,
    openStorage: open ?? phone.open,
    secrets: phone.secrets,
    httpClient: MockClient((request) async {
      asked.add(request.url.path);
      return http.Response('{}', 404);
    }),
    debugServers: true,
  );

  Future<bool> run({HeadlessBackupParts? with_}) => runScheduledBackup(
    BackgroundTaskKind.backup,
    cancel: Completer<void>().future,
    parts: with_ ?? parts(),
  );

  setUp(() async {
    phone = await Phone.create();
    asked = [];
  });
  tearDown(() => phone.dispose());

  test('a_phone_with_nobody_signed_in_is_a_task_that_is_done', () async {
    await phone.seed(signIn: false);

    expect(await run(), isTrue);
    expect(asked, isEmpty);
  });

  test('an_account_never_set_up_for_backup_is_done_and_gets_nothing', () async {
    final session = await phone.seed();
    final before = phone.files().keys.toSet();

    expect(await run(), isTrue);

    expect(
      phone.files().keys.where((p) => !before.contains(p)),
      everyElement(isNot(contains('ledger'))),
      reason: 'no ledger, staging folder or run row was made',
    );
    expect(session, isNotNull);
  });

  test('a_folder_that_cannot_be_opened_is_a_task_to_try_again', () async {
    expect(
      await run(
        with_: parts(open: () async => throw const FileSystemException('no')),
      ),
      isFalse,
    );
  });
  group('an account that cannot be used now', () {
    test('a_keystore_that_cannot_be_read_is_a_task_to_try_again', () async {
      await phone.seed();
      phone.secrets.failReads = true;

      expect(await run(), isFalse);

      phone.secrets.failReads = false;
      expect(await run(), isTrue, reason: 'nothing set up: the person\'s');
    });

    test('the_selected_account_is_the_one_that_counts', () async {
      final session = await phone.seed();
      await AccountSelection(phone.accountsSelectionFile)
          .select(session!.record.accountKey);
      phone.secrets.failReads = true;

      expect(await run(), isFalse);
    });

    test(
      'an_account_whose_refresh_token_is_gone_is_the_persons_to_fix',
      () async {
        final session = await phone.seed();
        phone.secrets.values.remove(
          phone.secretKeyOf(session!.record.accountId),
        );

        expect(await run(), isTrue);
      },
    );
  });

  test('a_home_server_that_is_away_ends_the_task_without_a_wait', () async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    final w = await BackupWorld.create();
    addTearDown(w.close);
    await w.register(w.makeBackup());
    var asked = 0;
    var slept = 0;

    final done = await runScheduledBackupFor(
      w.session,
      Directory('${w.dir.path}/app'),
      w.network,
      Completer<void>().future,
      HeadlessBackupParts(
        source: w.source,
        stagingSpace: w.space,
        currentHousehold: () {
          asked++;
          throw http.ClientException('no route to the server');
        },
        sleep: (_) async => slept++,
      ),
    );

    expect((done, asked, slept), (true, 1, 0));
    expect(w.source.opened, isEmpty);
  });

  test('a_ledger_that_stays_locked_leaves_the_task_to_try_again', () async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    final w = await BackupWorld.create();
    addTearDown(w.close);
    await w.register(w.makeBackup());
    final durable = w.directories.durableFor(
      backupWorldOrigin,
      backupWorldAccount,
    );
    await AutomaticBackupSwitch(durable, w.scope).write(on: true);
    final ledger = File('${durable.path}/$backupLedgerFileName');
    // Reads go on, as they must for the ledger to open; no write gets through.
    final holder = sqlite3.open(ledger.path)..execute('BEGIN IMMEDIATE');
    addTearDown(holder.close);
    Future<bool> attempt() => runScheduledBackupFor(
      w.session,
      Directory('${w.dir.path}/app'),
      w.network,
      Completer<void>().future,
      HeadlessBackupParts(
        source: w.source,
        stagingSpace: w.space,
        conditions: () async => const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
          charging: true,
        ),
      ),
    );

    // It fails, which `runScheduledBackup` answers to the system as "try again".
    await expectLater(attempt(), throwsA(isA<LedgerWriteFailed>()));
    expect(w.filed(), isEmpty);

    holder.execute('COMMIT');
    expect(await attempt(), isTrue);
    expect(w.filed().length, 2);
  });

  test('a_headless_run_schedules_the_notice', () async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    final w = await BackupWorld.create();
    addTearDown(w.close);
    await w.register(w.makeBackup());
    final durable = w.directories.durableFor(
      backupWorldOrigin,
      backupWorldAccount,
    );
    await AutomaticBackupSwitch(durable, w.scope).write(on: true);
    final fake = FakeStuckNotice();
    await StuckNotice(durable, w.scope, fake).turnOn();

    // The server is away, so the run records nothing: the library still says what waits.
    await runScheduledBackupFor(
      w.session,
      Directory('${w.dir.path}/app'),
      w.network,
      Completer<void>().future,
      HeadlessBackupParts(
        source: w.source,
        stagingSpace: w.space,
        stuckNotice: fake,
        currentHousehold: () => throw http.ClientException('no route'),
      ),
    );

    expect(fake.pending, const Duration(hours: 24));
  });

  test('a_headless_run_that_saves_everything_leaves_no_notice', () async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    final w = await BackupWorld.create();
    addTearDown(w.close);
    await w.register(w.makeBackup());
    final durable = w.directories.durableFor(
      backupWorldOrigin,
      backupWorldAccount,
    );
    await AutomaticBackupSwitch(durable, w.scope).write(on: true);
    final fake = FakeStuckNotice();
    await StuckNotice(durable, w.scope, fake).turnOn();

    await runScheduledBackupFor(
      w.session,
      Directory('${w.dir.path}/app'),
      w.network,
      Completer<void>().future,
      HeadlessBackupParts(
        source: w.source,
        stagingSpace: w.space,
        stuckNotice: fake,
        currentHousehold: () async => w.household,
        conditions: () async => const DeviceConditions(
          network: NetworkState(link: NetworkLink.wifi),
          charging: true,
        ),
        // Ended by the system once everything is saved: the run cannot look any more.
        openLedger: (file, scope) => w.filed().length == 2
            ? throw StateError('ended')
            : openExistingBackupLedger(file, scope),
      ),
    );

    expect(w.filed().length, 2);
    expect(fake.pending, isNull);
  });

  test('the_app_is_told_when_nothing_is_left_waiting', () async {
    driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
    final w = await BackupWorld.create();
    addTearDown(w.close);
    final backup = w.makeBackup();
    await w.register(backup);
    final told = <bool>[];
    backup.onSaved = told.add;

    final ended = backup.runEnds.first;
    await backup.backUpNow();
    await ended;

    expect(told, isNotEmpty);
    expect(told.last, isFalse);
  });

  group('a task the system took back', () {
    test('is_not_done_whatever_the_run_found_afterwards', () async {
      await phone.seed(signIn: false);
      final stop = Completer<void>();
      final opening = Completer<void>();
      final gate = Completer<void>();
      final running = runScheduledBackup(
        BackgroundTaskKind.backup,
        cancel: stop.future,
        parts: parts(
          open: () async {
            opening.complete();
            await gate.future;
            return phone.open();
          },
        ),
      );
      await opening.future;

      stop.complete();
      gate.complete();

      expect(
        await running,
        isFalse,
        reason: 'nobody signed in is done, but not now',
      );
    });

    test('a_task_nobody_took_back_is_done_with_nobody_signed_in', () async {
      await phone.seed(signIn: false);

      expect(await run(), isTrue);
    });
  });
  group('the next scheduled run', () {
    const channel = MethodChannel(BackgroundTasks.channelName);
    late List<String> asked;

    setUp(() {
      asked = [];
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            asked.add(call.method);
            return null;
          });
    });
    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
    });

    Future<bool> runOf(BackgroundTaskKind kind) => runScheduledBackup(
      kind,
      cancel: Completer<void>().future,
      parts: parts(tasks: BackgroundTasks()),
    );

    test('a_backup_or_refresh_task_follows_the_choice_each_time', () async {
      await phone.seed();

      for (final kind in [
        BackgroundTaskKind.backup,
        BackgroundTaskKind.refresh,
      ]) {
        asked.clear();
        await runOf(kind);
        expect(asked, ['cancel'], reason: '${kind.name}: the choice is off');
      }
    });

    test('without_a_platform_schedule_nothing_is_asked', () async {
      await phone.seed();

      await runScheduledBackup(
        BackgroundTaskKind.backup,
        cancel: Completer<void>().future,
        parts: parts(),
      );

      expect(asked, isEmpty);
    });

    test('a_wake_of_an_upload_session_asks_for_nothing', () async {
      await phone.seed();

      await runOf(BackgroundTaskKind.uploadEvents);

      expect(asked, isEmpty);
    });

    test('with_nobody_signed_in_the_requests_are_taken_back', () async {
      await phone.seed(signIn: false);

      expect(await runOf(BackgroundTaskKind.backup), isTrue);

      expect(asked, ['cancel']);
    });

    test(
      'an_account_that_cannot_be_read_now_keeps_the_schedule_as_it_is',
      () async {
        await phone.seed();
        phone.secrets.failReads = true;

        expect(await runOf(BackgroundTaskKind.backup), isFalse);

        expect(asked, isEmpty);
      },
    );

    test('a_system_that_refuses_does_not_fail_the_run', () async {
      await phone.seed();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            throw PlatformException(code: 'no');
          });

      expect(await runOf(BackgroundTaskKind.backup), isTrue);
    });
  });
}

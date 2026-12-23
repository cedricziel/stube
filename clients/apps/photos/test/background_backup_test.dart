// What the headless engine does before any run starts (mobile-apps 16.1, A34): it opens the app's
// folder, restores the accounts and picks the one the person selected. A phone with nobody signed
// in, or an account that was never set up for backup, is a task that is done and creates nothing; a
// folder that cannot be opened is a task to try again. The run itself is proved with
// `backup_run_start_test.dart`, over a real setup, ledger and fake system uploads.

import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/app_storage.dart' show AppStorage;
import 'package:photos/background_backup.dart';
import 'package:photos/backup/background_tasks.dart';

import 'support/app_fixture.dart';
import 'support/backup_world.dart';

void main() {
  late Phone phone;
  late List<String> asked;

  HeadlessBackupParts parts({Future<AppStorage> Function()? open}) =>
      HeadlessBackupParts(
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
}

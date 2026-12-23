// What the headless engine does before any run starts (mobile-apps 16.1, A34): it opens the app's
// folder, restores the accounts and picks the one the person selected. A phone with nobody signed
// in, or an account that was never set up for backup, is a task that is done and creates nothing; a
// folder that cannot be opened is a task to try again. The run itself is proved with
// `backup_run_start_test.dart`, over a real setup, ledger and fake system uploads.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/app_storage.dart' show AppStorage;
import 'package:photos/background_backup.dart';
import 'package:photos/backup/background_tasks.dart';

import 'support/app_fixture.dart';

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
}

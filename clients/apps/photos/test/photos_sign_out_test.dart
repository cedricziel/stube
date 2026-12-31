// The sign-out question says what happens to photos still waiting, and never claims that
// nothing waits when it cannot tell.
import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_enrollment.dart' show backupScopeFor;
import 'package:photos/backup/backup_policy.dart' show NetworkLink;
import 'package:photos/backup/ledger_file.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/photos_backup_composition.dart';
import 'package:photos/photos_sign_out.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/backup_world.dart';

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  const waits =
      '12 items aren’t backed up yet. Signing out doesn’t delete them, and '
      'nothing is backed up while you’re signed out.';
  const kept =
      'Photos already in Stube stay there. If you sign in again, they aren’t '
      'sent twice.';
  const shared =
      'Shared items still being added stop, and you’d need to share them '
      'again. The originals stay where they are.';
  const stops = 'Nothing is backed up while you’re signed out.';
  const unknown =
      'Stube Photos can’t tell whether everything is backed up. Signing out '
      'doesn’t delete anything here, and nothing is backed up while you’re '
      'signed out.';

  Future<List<String?>> said(
    WidgetTester tester, {
    int? waiting,
    bool setUp = true,
    bool atLeast = false,
    bool? sharing,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosSignOutWords(
            key: UniqueKey(),
            waiting: Future.value((
              setUp: setUp,
              items: waiting,
              atLeast: atLeast,
            )),
            sharing: Future.value(sharing),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return [
      for (final text in tester.widgetList<Text>(find.byType(Text))) text.data,
    ];
  }

  testWidgets('it_counts_what_waits_and_says_shares_stop', (tester) async {
    expect(await said(tester, waiting: 12, sharing: true), [
      waits,
      kept,
      shared,
    ]);
  });

  testWidgets('with_nothing_waiting_it_says_backup_stops', (tester) async {
    expect(await said(tester, waiting: 0, sharing: false), [stops, kept]);
  });

  testWidgets('it_says_nothing_of_a_backup_that_was_never_set_up', (
    tester,
  ) async {
    expect(await said(tester, setUp: false, waiting: 0, sharing: false), [
      kept,
    ]);
  });

  testWidgets('it_claims_no_count_it_does_not_have', (tester) async {
    expect(await said(tester), [unknown, kept, shared]);
  });

  testWidgets('it_says_in_both_germans_that_it_does_not_know', (tester) async {
    expect(
      (await said(tester, language: StubeLanguage.german)).first,
      'Stube Photos kann gerade nicht feststellen, ob alles gesichert ist. Beim '
      'Abmelden wird hier nichts gelöscht, und solange du abgemeldet bist, wird '
      'nichts gesichert.',
    );
    expect(
      (await said(tester, language: StubeLanguage.germanFormal)).first,
      contains('solange Sie abgemeldet sind'),
    );
  });

  test('a_photo_no_run_has_seen_is_counted', () async {
    final w = await BackupWorld.create(claimed: false);
    addTearDown(w.close);
    final backup = w.makeBackup(offerAutomatic: true, tasks: BackgroundTasks());
    await w.register(backup);
    final durable = w.directories.durableFor(
      w.session.record.server,
      w.session.record.accountId,
    );
    await AutomaticBackupSwitch(durable, w.scope).write(on: true);
    await backup.backUpOnOpen();
    w.source.items = [...w.source.items, backupWorldPhoto('c')];

    final read = await readWaitingToBackUp(
      durable: durable,
      scope: w.scope,
      openLedger: openExistingBackupLedger,
      now: DateTime.now(),
      countUnrecorded: backup.unrecorded,
    );

    expect(read, (setUp: true, items: 1, atLeast: false));

    // A phone whose library cannot be read is not said to hold nothing.
    w.source.level = LibraryAccess.denied;
    final blind = await readWaitingToBackUp(
      durable: durable,
      scope: w.scope,
      openLedger: openExistingBackupLedger,
      now: DateTime.now(),
      countUnrecorded: backup.unrecorded,
    );
    expect(blind, (setUp: true, items: null, atLeast: false));
  });

  testWidgets('a_number_the_record_knows_is_said_as_the_least_there_is', (
    tester,
  ) async {
    expect(
      (await said(tester, waiting: 300, atLeast: true)).first,
      'At least 300 items aren’t backed up yet. Signing out doesn’t delete '
      'them, and nothing is backed up while you’re signed out.',
    );
    expect(
      (await said(tester, waiting: 1, atLeast: true)).first,
      startsWith('At least 1 item isn’t backed up yet. Signing out doesn’t'),
    );
    expect(
      (await said(
        tester,
        waiting: 300,
        atLeast: true,
        language: StubeLanguage.german,
      )).first,
      'Mindestens 300 Objekte sind noch nicht gesichert. Beim Abmelden werden '
      'sie nicht gelöscht, und solange du abgemeldet bist, wird nichts '
      'gesichert.',
    );
    expect(
      (await said(
        tester,
        waiting: 1,
        atLeast: true,
        language: StubeLanguage.germanFormal,
      )).first,
      'Mindestens 1 Objekt ist noch nicht gesichert. Beim Abmelden wird es '
      'nicht gelöscht, und solange Sie abgemeldet sind, wird nichts gesichert.',
    );
  });

  Future<(BackupWorld, PhotosBackup, Directory)> waitingPhone() async {
    final w = await BackupWorld.create(claimed: false);
    addTearDown(w.close);
    final backup = w.makeBackup(offerAutomatic: true, tasks: BackgroundTasks());
    await w.register(backup);
    final durable = w.directories.durableFor(
      w.session.record.server,
      w.session.record.accountId,
    );
    // No network: the run records what there is and sends nothing.
    w.link = NetworkLink.none;
    await backup.backUpOnOpen();
    return (w, backup, durable);
  }

  test('during_a_run_what_the_record_knows_is_still_said', () async {
    final (w, backup, durable) = await waitingPhone();
    final hold = w.source.hold = Completer<void>();
    w.source.reached = Completer<void>();
    w.link = NetworkLink.wifi;
    await backup.backUpNow();
    await w.source.reached!.future;
    addTearDown(() {
      w.source.hold = null;
      hold.complete();
    });

    final read = await readWaitingToBackUp(
      durable: durable,
      scope: w.scope,
      openLedger: openExistingBackupLedger,
      now: DateTime.now(),
      countUnrecorded: backup.unrecorded,
    );

    expect(backup.busy, isTrue);
    expect(read, (setUp: true, items: w.source.items.length, atLeast: true));
  });

  test('a_second_read_that_fails_is_not_taken_for_nothing_waiting', () async {
    final (w, _, durable) = await waitingPhone();

    final read = await readWaitingToBackUp(
      durable: durable,
      scope: w.scope,
      openLedger: openExistingBackupLedger,
      now: DateTime.now(),
      // The record goes away while the phone is looked through.
      countUnrecorded: (ledger, _, {required record}) async {
        await ledger.close();
        return 0;
      },
    );

    expect(read, (setUp: true, items: null, atLeast: false));
  });

  testWidgets('one_item_is_said_in_the_singular', (tester) async {
    final words = await said(tester, waiting: 1, sharing: false);
    expect(
      words.first,
      startsWith('1 item isn’t backed up yet. Signing out doesn’t delete it,'),
    );
  });

  testWidgets('it_says_it_in_german', (tester) async {
    final words = await said(
      tester,
      waiting: 12,
      sharing: true,
      language: StubeLanguage.german,
    );
    expect(words, [
      '12 Objekte sind noch nicht gesichert. Beim Abmelden werden sie nicht '
          'gelöscht, und solange du abgemeldet bist, wird nichts gesichert.',
      'Fotos, die schon in Stube sind, bleiben dort. Wenn du dich wieder '
          'anmeldest, werden sie nicht noch einmal gesendet.',
      'Geteiltes, das noch hinzugefügt wird, bricht ab, und du musst es noch '
          'einmal teilen. Die Originale bleiben, wo sie sind.',
    ]);
  });

  testWidgets('one_item_and_none_waiting_in_formal_german', (tester) async {
    const formal = StubeLanguage.germanFormal;
    expect(
      (await said(tester, waiting: 1, sharing: false, language: formal)).first,
      startsWith('1 Objekt ist noch nicht gesichert.'),
    );
    expect(
      (await said(tester, waiting: 0, sharing: false, language: formal)).first,
      'Solange Sie abgemeldet sind, wird nichts gesichert.',
    );
  });

  test('an_account_with_no_share_queue_has_nothing_being_added', () async {
    final folder = await Directory.systemTemp.createTemp('sign-out');
    addTearDown(() => folder.delete(recursive: true));

    expect(
      await readSharedStillAdding(
        file: importQueueFileFor(folder),
        scope: backupScopeFor(Uri.parse('https://home.example.org'), 'a'),
        open: openExistingImportQueue,
      ),
      isFalse,
    );
  });
}

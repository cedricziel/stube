// "Shared photos" in German, with "du" and with "Sie": the page, the row of a share in every
// state, its files and every question it asks. None of it is left in English.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart' show AlbumListing;
import 'package:photos/import/destination_rules.dart' show DestinationOffer;
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_folder_decision.dart';
import 'package:photos/import/import_gate.dart' show ImportRecoveryOutcome;
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_library_check.dart';
import 'package:photos/import/import_mobile_data.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:photos/import/import_reasons.dart';
import 'package:photos/import/import_tray.dart';
import 'package:photos/texts/import_words.dart';
import 'package:photos/texts/import_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/german_screen.dart';
import 'row_source_support.dart';

/// One share that can do everything the page offers.
final class _Rows extends ScriptedSource
    implements
        ImportItemSource,
        ImportAlbumSource,
        ImportFolderSource,
        ImportLibrarySource,
        ImportMobileDataSource {
  _Rows() : super(null);

  AlbumHold? album;
  FolderHold? folder;
  FolderAnswer folderAnswer = FolderAnswer.changed;
  Object? itemsFail;

  @override
  Future<List<ImportItemLine>> items(String batchId) async {
    if (itemsFail != null) throw itemsFail!;
    ImportItemReading read(ImportWords says, String state, String? reason) =>
        ImportItemWords.of(state: state, reason: reason, says: says);
    return [
      for (final (i, (state, reason)) in const [
        ('held', 'unfinished'),
        ('failed', 'unknown'),
        ('hashing', null),
      ].indexed)
        ImportItemLine(
          id: 'i$i',
          name: i == 0 ? 'IMG_1.jpg' : '',
          mediaType: 'image/jpeg',
          position: i + 1,
          total: 3,
          held: i == 0,
          canRetry: i < 2,
          canDiscard: i < 2,
          mayBeInFiles: true,
          reading: read(const EnglishImportWords(), state, reason),
          worded: (says) => read(says, state, reason),
        ),
    ];
  }

  @override
  Future<bool> retryItem(String batchId, String itemId) async => false;
  @override
  Future<int> retryAll(String batchId) async => 0;
  @override
  Future<bool> discardItem(String batchId, String itemId) async => true;
  @override
  Future<AlbumHold?> albumHold(String batchId) async => album;
  @override
  Future<DestinationOffer?> ownAlbums() async => DestinationOffer.of(const [
    AlbumListing(id: 'album-1', role: 'owner', name: 'Urlaub'),
    AlbumListing(id: 'album-2', role: 'owner', name: 'Familie'),
  ]);
  @override
  Future<bool> addAnyway(String batchId, AlbumListing shown) async => false;
  @override
  Future<bool> chooseAlbum(String batchId, AlbumListing album) async => false;
  @override
  Future<bool> skipAlbum(String batchId) async => false;
  @override
  Future<FolderHold?> folderHold(String batchId) async => folder;
  @override
  Future<FolderAnswer> importAnyway(String batchId, String shown) async =>
      folderAnswer;
  @override
  Future<FolderAnswer> chooseNewFolder(String batchId) async => folderAnswer;
  @override
  bool canCheckLibrary(String batchId) => true;
  @override
  Future<LibraryCheck> checkLibrary(String batchId) async =>
      const LibraryCheck(LibraryCheckOutcome.checked, found: 2, notFound: 1);
  @override
  bool canUseMobileData(String batchId) => true;
  @override
  Future<void> useMobileData(String batchId) async {}
}

final class _Queue implements ImportQueueSource {
  @override
  final stamp = const ImportSessionStamp(
    scope: AccountScope(server: 'https://home.example', account: 'alex'),
    household: 'h1',
    tokenGeneration: 1,
    aclEpoch: 1,
  );
  final lists = StreamController<List<String>>.broadcast(sync: true);

  Future<void> close() => lists.close();
  @override
  List<String>? batches;
  @override
  final _Rows rows = _Rows();
  @override
  Stream<List<String>> get changes => lists.stream;
  @override
  Future<List<String>> reload() async => throw StateError('no');
}

void main() {
  const allForms = [GermanImportWords(), GermanImportWords(formal: true)];

  test('every_reason_has_german_words', () {
    for (final says in allForms) {
      for (final key in ImportReasons.table.keys) {
        final said = says.reason(key);
        expect(said, isNot(says.resumeToTryAgain), reason: key);
        expect(said, isNot(const EnglishImportWords().reason(key)));
        if (says.formal) {
          expect(isInformalOrEnglish(said), isFalse, reason: said);
        }
      }
      expect(
        ImportReasons.words('insufficient_storage:instance', says: says),
        'Der Stube-Server ist voll. '
        '${says.formal ? 'Bitten Sie die Person, die Ihr' : 'Bitte die Person, die dein'} '
        'Stube betreibt, Platz zu schaffen, und '
        '${says.formal ? 'versuchen Sie' : 'versuche'} es dann noch einmal.',
      );
      expect(
        ImportReasons.words('insufficient_storage:quota', says: says),
        says.reason('insufficient_storage'),
      );
      expect(
        ImportReasons.words('something_new', says: says),
        says.resumeToTryAgain,
      );
    }
  });

  test('a_busy_server_is_called_the_same_as_in_the_backup', () {
    for (final says in allForms) {
      expect(says.reason('server_busy'), startsWith('Stube ist ausgelastet.'));
      expect(says.goesOn, startsWith('Das geht auch weiter, wenn'));
    }
  });

  test(
    'what_the_files_the_library_and_the_tray_say_uses_sie_when_asked_to',
    () {
      const says = GermanImportWords(formal: true);
      final said = [
        for (final state in [
          'done',
          'skipped',
          'cancelled',
          'held',
          'hashing',
          'uploading',
          'linking',
          'queued',
          'waiting_asset',
          'waiting_network',
        ])
          for (final reason in [
            null,
            'duplicate',
            'too_large',
            'in_library',
            'not_added_to_album',
            'blob_missing',
            'network',
          ])
            for (final had in [true, false])
              for (final reading in [
                ImportItemWords.of(
                  state: state,
                  reason: reason,
                  hasAsset: had,
                  albumAdded: had,
                  size: 10,
                  sent: 4,
                  notInLibrary: state == 'done' && had && reason == 'network',
                  says: says,
                ),
              ]) ...[reading.status, ?reading.detail],
        for (final outcome in LibraryCheckOutcome.values)
          for (final missing in [0, 1, 2])
            says.library(LibraryCheck(outcome, found: 1, notFound: missing)),
        for (final kind in ImportTrayKind.values)
          for (final shares in [1, 2])
            for (final reading in [
              ImportTrayReading(
                kind: kind,
                shares: shares,
                reason: 'cleanup',
                added: 1,
                total: 3,
                leftOut: 1,
                bytesDone: 0,
                bytesTotal: 0,
              ),
            ]) ...[reading.labelIn(says), reading.detailIn(says)],
        for (final outcome in ImportRecoveryOutcome.values)
          says.removal(outcome),
        says.removeUnfinishedTitle,
        says.removeUnfinishedNote('iPhone'),
        says.removeUnfinishedNote('phone'),
        says.trayLabel,
        says.trayHint,
        says.albumGone,
        says.noOtherAlbum,
        says.goesOn,
        says.goesOnLater,
        says.folderUnreadable,
        says.noPrivateFolder,
        says.importAnywayNote(null),
      ];
      expect(said.where(isInformalOrEnglish), isEmpty);
    },
  );

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    testWidgets('the_shared_photos_page_is_in_${language.name}', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(390, 5000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final queue = _Queue();
      final rows = queue.rows;
      addTearDown(() async {
        await queue.close();
        await rows.close();
      });

      void check() {
        expectGerman(tester, formal: formal);
        const left = {'Retry', 'Discard', 'Cancel', 'Done', 'Paused', 'Resume'};
        expect(textsOnScreen(tester).where(left.contains), isEmpty);
      }

      Future<void> show(ImportQueueSource? source) async {
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            builder: (_, child) =>
                StubeLanguageScope(language: language, child: child!),
            home: ImportQueueScreen(source: source),
          ),
        );
        await tester.pump();
        check();
      }

      Future<void> tap(Finder button) async {
        await tester.tap(button);
        await tester.pumpAndSettle();
        check();
      }

      // The buttons of the question that is open.
      final answers = find.descendant(
        of: find.byType(AlertDialog),
        matching: find.byType(TextButton),
      );
      Finder key(String name) => find.byKey(ValueKey('import-$name'));

      await show(null);
      expect(find.text('Geteilte Fotos'), findsOneWidget);
      await show(queue);
      queue.lists.addError(StateError('no'));
      await tester.pump();
      check();
      await tap(key('queue-retry'));
      queue.lists.add([]);
      await tester.pump();
      check();

      Future<void> state(ImportProgress progress) async {
        rows
          ..reading = progress
          ..changes.add(progress);
        await tester.pumpAndSettle();
        check();
      }

      rows.reading = at(ImportPhase.queued);
      queue.lists.add(['b1']);
      await tester.pump();
      check();
      for (final phase in ImportPhase.values) {
        await state(
          at(phase, settled: 2, leftOut: 1, createdAt: DateTime.now()),
        );
      }
      queue.lists.addError(StateError('no'));
      await tester.pump();
      check();
      queue.lists.add(['b1']);

      // The look into the library, and the files of the share.
      await state(at(ImportPhase.done, settled: 3));
      await tap(key('library-check'));
      await state(at(ImportPhase.paused, pausedFor: 'unfinished'));
      await tap(key('files'));
      expect(find.text('Foto 2 von 3'), findsOneWidget);
      await tap(key('items-retry-all'));
      await tap(key('item-discard-i0'));
      await tap(answers.last);
      await tap(key('row-retry'));
      await tap(key('row-discard'));
      await tap(answers.last);
      rows.itemsFail = StateError('no');
      await tap(key('files'));
      await tap(key('files'));
      await tap(key('files'));

      // Mobile data, and an album and a folder that others see.
      await state(
        at(
          ImportPhase.paused,
          pausedFor: 'waiting_for_wifi',
          bytesTotal: 281190,
        ),
      );
      expect(find.textContaining('(281 kB)'), findsOneWidget);
      rows.album = const AlbumHold(albumId: 'album-1', audience: true);
      await state(at(ImportPhase.paused, pausedFor: 'audience_unconfirmed'));
      await tap(key('album-add-anyway'));
      expect(find.textContaining('„Urlaub“'), findsOneWidget);
      await tap(answers.last);
      await tap(key('album-skip'));
      await tap(answers.last);
      await tap(key('album-choose'));
      await tap(answers.first);
      rows
        ..album = null
        ..folder = const FolderHold(importAnyway: true, name: 'Familie');
      await state(at(ImportPhase.paused, pausedFor: 'folder_shared'));
      for (final answer in FolderAnswer.values) {
        rows.folderAnswer = answer;
        await tap(key('folder-import-anyway'));
        await tap(answers.last);
        await tap(key('folder-new'));
        await tap(answers.last);
      }

      // What does not work.
      rows
        ..folder = null
        ..fail = StateError('no')
        ..owed = true;
      await state(at(ImportPhase.sending));
      await tap(key('cancel'));
      expect(tester.takeException(), isA<StateError>());
      expect(find.text('Noch einmal abbrechen'), findsOneWidget);
    });
  }
}

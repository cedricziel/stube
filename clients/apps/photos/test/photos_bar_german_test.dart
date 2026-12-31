// The bar around the Library in German, with "du" and with "Sie": its places, the account, the
// state of the backup and a notice about the account. The albums inside it have the same language. The
// page that saves photos as a ZIP is in German too, on a small phone with large text as well.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/texts/de.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_photos/src/photos_archive_save.dart';
import 'package:stube_photos/src/texts/archive_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/german_screen.dart';

final _english = RegExp(
  r'\b(library|albums|search|account|save|saved|cancel|done|prepare|preparing|download\w*|items?|entire|selected|choose|days?|ago|needs|backed)\b',
  caseSensitive: false,
);

/// An app folder that is gone.
class _NoRoom implements SaveDialog {
  @override
  Future<Directory> createScratchDirectory() =>
      Future.error(const FileSystemException());

  @override
  Future<bool> save({required String sourcePath}) => Future.value(false);
}

class _Client extends Fake implements OwnerAlbumContentsClient {}

void main() {
  setUpAll(loadBundledFont);

  final ran = DateTime(2026, 7, 19, 12);

  Future<void> show(
    WidgetTester tester,
    StubeLanguage language,
    Widget home, {
    Size size = const Size(320, 640),
    double scale = 1,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        chosen: language,
        child: MaterialApp(theme: StubeTheme.light(), home: home),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  Widget navigation(BackupSummary summary, {DateTime? now, String? notice}) =>
      PhotosLibraryNavigation(
        library: const SizedBox.shrink(),
        albums: Builder(
          builder: (context) => Text(StubeTranslated.languageOf(context).name),
        ),
        accountName: 'Alex',
        onAccount: () {},
        searchOffered: ValueNotifier(true),
        onSearch: ({required focusQuery}) {},
        notice: notice,
        backupPill: BackupPill(
          read: () async => summary,
          running: () => false,
          onOpen: () {},
          now: () => now ?? ran,
        ),
      );

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    void check(Iterable<String> texts) {
      expect(texts, isNotEmpty);
      for (final text in texts) {
        expect(text, isNot(matches(_english)));
        if (formal) expect(isInformalOrEnglish(text), isFalse, reason: text);
      }
    }

    testWidgets('the_bar_around_the_library_is_in_${language.name}', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await show(
        tester,
        language,
        navigation(const BackupSummary(BackupPillKind.needsYou)),
        scale: scale,
      );

      expect(find.text('Mediathek'), findsWidgets);
      expect(find.text('Alben'), findsWidgets);
      expect(find.text('Suche'), findsWidgets);
      expect(find.bySemanticsLabel(RegExp('Konto, Alex')), findsOneWidget);
      expect(
        find.bySemanticsLabel(
          formal ? 'Sicherung braucht Sie' : 'Sicherung braucht dich',
        ),
        findsOneWidget,
      );
      check(textsOnScreen(tester).where((text) => text != language.name));
      expect(tester.takeException(), isNull);

      // The albums are in the same language.
      await tester.tap(find.text('Alben').last);
      await tester.pumpAndSettle();
      expect(find.text(language.name), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('saving_a_zip_is_in_${language.name}', (tester) async {
      await show(
        tester,
        language,
        StubeTranslated(
          child: Scaffold(
            body: PhotosArchiveSave(
              assets: const ['a', 'b'],
              title: '2 ausgewählt',
              client: _Client(),
              dialog: _NoRoom(),
              isCurrent: () => true,
              close: () {},
              fills: true,
            ),
          ),
        ),
        scale: scale,
      );

      expect(find.text('ZIP in „Dateien“ speichern'), findsOneWidget);
      expect(
        find.textContaining('Die 2 ausgewählten Objekte werden als ZIP'),
        findsOneWidget,
      );
      expect(find.byTooltip('Zurück zur Auswahl'), findsOneWidget);
      check(textsOnScreen(tester));

      await tester.ensureVisible(find.text('ZIP vorbereiten'));
      await tester.tap(find.text('ZIP vorbereiten'));
      await tester.pump();
      await tester.pump();
      expect(
        find.textContaining('Das ZIP konnte nicht gespeichert werden.'),
        findsOneWidget,
      );
      expect(find.text('Fertig'), findsOneWidget);
      check(textsOnScreen(tester));
      expect(tester.takeException(), isNull);
    });

    test('every_other_text_of_the_bar_and_the_zip_is_in_${language.name}', () {
      final zip = GermanArchiveWords(formal: formal);
      final says = formal
          ? const FormalGermanPhotosTexts()
          : const GermanPhotosTexts();
      check([
        zip.question(null),
        zip.question(1),
        zip.preparing,
        zip.downloading(1, 3),
        zip.downloading(4, 12),
        zip.chooseWhere('Juli.zip'),
        zip.newName,
        zip.saved,
        zip.cancelled,
        zip.nothing,
        zip.backToAlbum,
        says.newAlbum,
        says.nextChoiceNotSaved,
        says.choiceNotRead,
        says.switchNeedsSignIn,
        says.switchNotChecked,
        says.switchNotPossible,
        says.switchChanged,
        says.otherAccountSignedIn,
        says.notSignedOut,
        says.signOutBusy,
        says.signOutNotVerified,
        says.signInNotRemoved,
        says.needsYouShort,
        says.problemShort,
        says.backedUpShort,
        says.backedUpDaysAgo(1),
        says.backedUpDaysAgo(3),
      ]);
    });
  }

  testWidgets('an_old_backup_says_its_age_beside_the_german_title', (
    tester,
  ) async {
    await show(
      tester,
      StubeLanguage.german,
      navigation(
        BackupSummary(BackupPillKind.backedUp, at: ran),
        now: ran.add(const Duration(days: 12)),
      ),
      size: const Size(390, 844),
    );

    expect(find.text('12 Tage'), findsOneWidget);
  });

  testWidgets('a_notice_about_the_account_follows_its_language', (
    tester,
  ) async {
    await show(
      tester,
      StubeLanguage.german,
      navigation(
        const BackupSummary(BackupPillKind.unknown),
        notice: const GermanPhotosTexts().switchNotPossible,
      ),
    );

    expect(
      find.text('Zu diesem Konto lässt sich gerade nicht wechseln.'),
      findsOneWidget,
    );
  });
}

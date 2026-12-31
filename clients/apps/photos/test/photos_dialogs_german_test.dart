// What a dialog of Photos tells a screen reader, in the language of the screen that opened it.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/import_album_decision.dart';
import 'package:photos/import/import_folder_decision.dart';
import 'package:photos/photos_backup_mobile_data.dart';
import 'package:photos/texts/photos_texts.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  final dialogs = <String, Future<Object?> Function(BuildContext)>{
    'skipping_an_album': askSkipAlbum,
    'importing_anyway': (context) => askImportAnyway(context, 'Urlaub'),
    'a_new_folder': (context) => askNewFolder(context, 'Urlaub'),
    'mobile_data': (context) => askForMobileData(
      context,
      words: PhotosTexts.of(context).backupWords,
      items: 3,
      photos: 2,
    ),
  };
  for (final MapEntry(key: name, value: open) in dialogs.entries) {
    for (final (language, alert, behind) in [
      (StubeLanguage.german, 'Hinweis', 'Schließen'),
      (StubeLanguage.germanFormal, 'Hinweis', 'Schließen'),
      (StubeLanguage.english, 'Alert', 'Dismiss'),
    ]) {
      testWidgets('${name}_speaks_${language.name}', (tester) async {
        final semantics = tester.ensureSemantics();
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            builder: (_, child) =>
                StubeLanguageScope(language: language, child: child!),
            home: StubeTranslated(
              child: Builder(
                builder: (context) => TextButton(
                  onPressed: () => unawaited(open(context)),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();

        expect(find.bySemanticsLabel(alert), findsOneWidget);
        expect(find.bySemanticsLabel(behind), findsOneWidget);
        semantics.dispose();
      });
    }
  }

  test('every_dialog_follows_the_language_of_its_screen', () {
    final direct = [
      for (final file in Directory('lib').listSync(recursive: true))
        if (file is File &&
            file.path.endsWith('.dart') &&
            RegExp(r'\bshowDialog[<(]').hasMatch(file.readAsStringSync()))
          file.path,
    ];
    expect(direct, isEmpty, reason: 'open it with showStubeDialog');
  });
}

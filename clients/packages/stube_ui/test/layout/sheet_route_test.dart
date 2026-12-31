import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  for (final (language, close, hint) in [
    (StubeLanguage.german, 'Schließen', 'Ansicht am unteren Rand schließen'),
    (
      StubeLanguage.germanFormal,
      'Schließen',
      'Ansicht am unteren Rand schließen',
    ),
    (StubeLanguage.english, 'Close', 'Close Bottom Sheet'),
  ]) {
    testWidgets('a_sheet_says_in_${language.name}_what_closes_it', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () => Navigator.of(context).push(
                StubeSheetRoute<void>(
                  context: context,
                  handle: true,
                  builder: (_) => const Text('Sheet'),
                ),
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      );
      Future<void> open() async {
        await tester.tap(find.text('Open'));
        await tester.pumpAndSettle();
        expect(find.text('Sheet'), findsOneWidget);
      }

      await open();
      // What is behind the sheet, and its handle.
      final closes = find.bySemanticsLabel(close);
      expect(closes, findsNWidgets(2));
      expect(
        tester
            .widget<ModalBarrier>(find.byType(ModalBarrier).last)
            .semanticsOnTapHint,
        hint,
      );
      expect(find.bySemanticsLabel('Scrim'), findsNothing);

      // A screen reader closes it with either of them.
      for (final index in [0, 1]) {
        if (index > 0) await open();
        tester.semantics.tap(find.semantics.byLabel(close).at(index));
        await tester.pumpAndSettle();
        expect(find.text('Sheet'), findsNothing);
      }
      semantics.dispose();
    });
  }

  test(
    'no_dialog_or_sheet_leaves_its_labels_to_the_language_of_the_device',
    () {
      final opens = RegExp(
        r'\b(showDialog|showGeneralDialog|showModalBottomSheet|showDatePicker|'
        r'DialogRoute|ModalBottomSheetRoute)(<[^()]*>)?\(',
      );
      final wrong = <String>[];
      for (final root in ['../../apps', '..']) {
        for (final member in Directory(
          root,
        ).listSync().whereType<Directory>()) {
          final lib = Directory('${member.path}/lib');
          if (!lib.existsSync()) continue;
          for (final file in lib.listSync(recursive: true).whereType<File>()) {
            if (!file.path.endsWith('.dart')) continue;
            // The system's own dialog, which speaks the language of the device.
            if (file.path.endsWith('/platform_save_dialog.dart')) continue;
            final source = file.readAsStringSync();
            for (final call in opens.allMatches(source)) {
              final asked = _arguments(source, call.end);
              if (!asked.contains('barrierLabel:') &&
                  !asked.contains('barrierDismissible: false')) {
                wrong.add('${file.path}: ${call.group(1)}');
              }
            }
          }
        }
      }
      expect(
        wrong,
        isEmpty,
        reason:
            'use showStubeDialog or StubeSheetRoute, or pass a barrierLabel',
      );
    },
  );
}

/// What is between the parenthesis that ends at [start] and the one that closes it.
String _arguments(String source, int start) {
  var open = 1;
  var end = start;
  while (open > 0) {
    final char = source[end++];
    if (char == '(') open++;
    if (char == ')') open--;
  }
  return source.substring(start, end - 1);
}

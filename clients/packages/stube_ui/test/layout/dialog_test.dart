import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  /// A page in [language] with one button that runs [open], and a menu.
  Future<void> show(
    WidgetTester tester,
    StubeLanguage language,
    void Function(BuildContext) open,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: Builder(
          builder: (context) => Scaffold(
            body: Column(
              children: [
                // Outside the translated part, as the state of a page is.
                TextButton(
                  onPressed: () => open(context),
                  child: const Text('Open'),
                ),
                StubeTranslated(
                  child: PopupMenuButton<int>(
                    tooltip: 'More',
                    itemBuilder: (_) => const [
                      PopupMenuItem(value: 1, child: Text('One')),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  for (final (language, alert, behind, menu) in [
    (StubeLanguage.german, 'Hinweis', 'Schließen', 'Menü'),
    (StubeLanguage.germanFormal, 'Hinweis', 'Schließen', 'Menü'),
    (StubeLanguage.english, 'Alert', 'Dismiss', 'Popup menu'),
  ]) {
    testWidgets('a_dialog_speaks_${language.name}_to_a_screen_reader', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await show(
        tester,
        language,
        (context) => showStubeDialog<void>(
          context: context,
          builder: (context) => AlertDialog(
            title: Text(StubeTranslated.languageOf(context).name),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(alert), findsOneWidget);
      expect(find.bySemanticsLabel(behind), findsOneWidget);
      expect(find.text(language.name), findsOneWidget);
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);

      await tester.tap(find.byTooltip('More'));
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel(menu), findsOneWidget);
      semantics.dispose();
    });
  }

  testWidgets('what_is_behind_a_sheet_is_not_called_a_grid', (tester) async {
    final semantics = tester.ensureSemantics();
    await show(
      tester,
      StubeLanguage.german,
      (context) => showStubeChoiceSheet<String, void>(
        context: context,
        title: 'Liste',
        choices: const ['Eins'],
        labelOf: (choice) => choice,
        row: (_, choice) => Text(choice),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    expect(find.text('Eins'), findsOneWidget);
    expect(find.bySemanticsLabel('Schließen'), findsWidgets);
    expect(find.bySemanticsLabel('Gitter'), findsNothing);
    expect(find.bySemanticsLabel('Scrim'), findsNothing);
    semantics.dispose();
  });

  testWidgets('dates_stay_as_flutter_writes_them', (tester) async {
    for (final locale in const [Locale('de'), Locale('de', 'AT')]) {
      late MaterialLocalizations ours;
      final flutters = await GlobalMaterialLocalizations.delegate.load(locale);
      await tester.pumpWidget(
        MaterialApp(
          key: ValueKey(locale),
          locale: locale,
          supportedLocales: [locale],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: StubeLanguageScope(
            language: StubeLanguage.german,
            child: StubeTranslated(
              child: Builder(
                builder: (context) {
                  ours = MaterialLocalizations.of(context);
                  return const SizedBox();
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(ours.popupMenuLabel, 'Menü');
      final day = DateTime(2027, 1, 5);
      for (final format in <String Function(MaterialLocalizations)>[
        (texts) => texts.formatYear(day),
        (texts) => texts.formatCompactDate(day),
        (texts) => texts.formatShortDate(day),
        (texts) => texts.formatMediumDate(day),
        (texts) => texts.formatFullDate(day),
        (texts) => texts.formatMonthYear(day),
        (texts) => texts.formatShortMonthDay(day),
        (texts) => texts.formatDecimal(12345),
        (texts) => texts.formatTimeOfDay(const TimeOfDay(hour: 9, minute: 5)),
      ]) {
        expect(format(ours), format(flutters));
      }
    }
  });
}

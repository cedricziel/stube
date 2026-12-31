import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  Future<void> show(WidgetTester tester, Widget child) => tester.pumpWidget(
    StubeLanguageScope(
      language: StubeLanguage.german,
      chosen: StubeLanguage.german,
      child: MaterialApp(
        theme: StubeTheme.light(),
        home: StubeTranslated(child: Scaffold(body: child)),
      ),
    ),
  );

  testWidgets('a_picture_is_described_in_the_language_of_the_screen', (
    tester,
  ) async {
    await show(
      tester,
      Center(
        child: SizedBox.square(
          dimension: 120,
          child: StubeMediaTile(
            item: const StubeMediaItem(
              id: 'a',
              caption: 'Foto 1',
              video: true,
              duration: Duration(seconds: 61),
              favourite: true,
              isNew: true,
              failed: true,
            ),
            onRetry: () {},
          ),
        ),
      ),
    );
    const label =
        'Foto 1, nicht geladen, Video, 1 Minute 1 Sekunde, Favorit, neu';
    expect(find.text('Neu'), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('^$label')), findsOneWidget);
    expect(
      find.bySemanticsLabel('Kleines Bild neu laden, $label'),
      findsOneWidget,
    );
  });

  testWidgets('a_selection_is_in_the_language_of_the_screen', (tester) async {
    await show(
      tester,
      Column(
        children: [
          StubeSelectionBar(label: '1 ausgewählt', onClose: () {}),
          StubeSelectionBar(label: 'Teilen', back: true, onClose: () {}),
          SizedBox(
            width: 130,
            child: StubeSelectionActions(
              actions: [
                for (final label in ['Teilen', 'Entfernen', 'Speichern'])
                  StubeSelectionAction(
                    label: label,
                    icon: Icons.circle,
                    onPressed: () {},
                  ),
              ],
            ),
          ),
        ],
      ),
    );
    expect(find.byTooltip('Abbrechen'), findsOneWidget);
    expect(find.byTooltip('Zurück'), findsOneWidget);
    expect(find.text('Mehr'), findsOneWidget);
  });
}

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('the licences row opens the licence page of the app', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: const Scaffold(body: StubeLicensesTile(appName: 'Stube Photos')),
      ),
    );

    await tester.tap(find.text('Licences'));
    await tester.pumpAndSettle();

    expect(find.byType(LicensePage), findsOneWidget);
    expect(find.text('Stube Photos'), findsOneWidget);
    // It looks like every other page.
    final theme = Theme.of(tester.element(find.byType(LicensePage)));
    expect(theme.cardColor, StubeTheme.light().scaffoldBackgroundColor);
  });

  testWidgets('the row is in the language of its screen', (tester) async {
    Future<void> show({required bool translated}) => tester.pumpWidget(
      StubeLanguageScope(
        language: StubeLanguage.german,
        child: MaterialApp(
          key: ValueKey(translated),
          theme: StubeTheme.light(),
          home: Builder(
            builder: (_) {
              const page = Scaffold(
                body: StubeLicensesTile(appName: 'Stube Hub'),
              );
              return translated ? const StubeTranslated(child: page) : page;
            },
          ),
        ),
      ),
    );
    await show(translated: false);
    expect(find.text('Licences'), findsOneWidget);

    await show(translated: true);
    await tester.tap(find.text('Lizenzen'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Zurück'), findsOneWidget);
  });
}

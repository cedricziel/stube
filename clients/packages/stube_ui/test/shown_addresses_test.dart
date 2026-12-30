import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/large_text.dart';

/// The server switch question spells addresses the way the rest of the app does.
void main() {
  setUpAll(loadBundledFont);

  Future<void> ask(WidgetTester tester, String entered, String public) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ServerSwitchDialog(
          proposal: ServerSwitchRequired(
            enteredOrigin: Uri.parse(entered),
            publicUrl: Uri.parse(public),
            name: 'Home',
          ),
        ),
      ),
    );
  }

  testWidgets('https is left out, http stays to be seen', (tester) async {
    await ask(tester, 'http://home.example.org', 'https://home.example.org');

    expect(find.text('http://home.example.org'), findsOneWidget);
    expect(find.text('home.example.org'), findsOneWidget);
    expect(find.text('Use home.example.org'), findsOneWidget);
    expect(find.textContaining('https://'), findsNothing);
  });

  testWidgets('long addresses at 320 and 200% text', (tester) async {
    useLargeTextPhone(tester);
    await ask(
      tester,
      'https://photos.household.example.org',
      'https://stube.household.example.org',
    );
    await tester.pumpAndSettle();

    expectReadable(tester);
  });
}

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
  });
}

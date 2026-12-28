import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('a_sheet_without_a_filter_label_offers_no_filter', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => showStubeChoiceSheet<String, String>(
              context: context,
              title: 'Year',
              choices: ['2026', '2025', '2024'],
              labelOf: (year) => year,
              row: (context, year) => ListTile(title: Text(year)),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();

    expect(find.byType(ListTile), findsNWidgets(3));
    expect(find.byType(TextField), findsNothing);
  });
}

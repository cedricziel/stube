import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/src/photos_sheet_over.dart';

void main() {
  Future<void> show(
    WidgetTester tester, {
    String? words,
    bool present = true,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: present
              ? PhotosSheetOver(
                  sheet: words == null ? null : Text(words),
                  child: const Text('behind'),
                )
              : const Text('gone'),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('the sheet follows what it is given', (tester) async {
    await show(tester);
    expect(find.byType(BottomSheet), findsNothing);

    await show(tester, words: 'one');
    expect(find.text('one'), findsOneWidget);
    expect(find.text('behind'), findsOneWidget);
    await show(tester, words: 'two');
    expect(find.text('two'), findsOneWidget);

    await show(tester);
    expect(find.byType(BottomSheet), findsNothing);
  });

  testWidgets('the sheet goes with what it lies over', (tester) async {
    await show(tester, words: 'one');

    await show(tester, present: false);

    expect(find.byType(BottomSheet), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

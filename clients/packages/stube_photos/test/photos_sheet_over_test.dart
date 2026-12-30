import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/src/photos_sheet_over.dart';

void main() {
  Future<void> show(
    WidgetTester tester, {
    String? words,
    bool present = true,
    bool settle = true,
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
    if (settle) await tester.pumpAndSettle();
    // The sheet is moved after the frame that asked for it.
    if (!settle) await tester.pump();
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

  testWidgets('a sheet that is no longer wanted slides away', (tester) async {
    await show(tester, words: 'one');
    final top = tester.getTopLeft(find.text('one')).dy;

    await show(tester, settle: false);
    await tester.pump(const Duration(milliseconds: 100));

    expect(tester.getTopLeft(find.text('one')).dy, greaterThan(top));
    await tester.pumpAndSettle();
    expect(find.byType(BottomSheet), findsNothing);
  });

  testWidgets('the sheet goes with what it lies over', (tester) async {
    await show(tester, words: 'one');

    await show(tester, present: false);

    expect(find.byType(BottomSheet), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

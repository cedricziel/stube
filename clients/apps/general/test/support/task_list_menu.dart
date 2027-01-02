import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Makes the words [label] show where they need a step first: below the field for a new task once
/// somebody uses it.
Future<void> reveal(WidgetTester t, String label) async {
  await t.pump();
  if (find.text(label).evaluate().isNotEmpty) return;
  if (const {'Repeat weekly', 'Jede Woche wiederholen'}.contains(label)) {
    await t.ensureVisible(find.byType(TextField).first);
    await t.tap(find.byType(TextField).first);
  }
  await t.pumpAndSettle();
}

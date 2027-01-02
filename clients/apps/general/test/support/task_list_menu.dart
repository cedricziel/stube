import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// The button beside the name of the open list in Hub's Tasks, in English or German.
final taskListMenu = find.byWidgetPredicate(
  (widget) =>
      widget is PopupMenuButton &&
      const {'More actions', 'Weitere Aktionen'}.contains(widget.tooltip),
  description: 'the menu of the list',
);

/// Makes the words [label] show where they need a step first: in the menu of the list, or below
/// the field for a new task once somebody uses it.
Future<void> reveal(WidgetTester t, String label) async {
  await t.pump();
  if (find.text(label).evaluate().isNotEmpty) return;
  if (const {'Repeat weekly', 'Jede Woche wiederholen'}.contains(label)) {
    await t.ensureVisible(find.byType(TextField).first);
    await t.tap(find.byType(TextField).first);
  } else if (taskListMenu.evaluate().isNotEmpty) {
    await t.ensureVisible(taskListMenu);
    await t.pumpAndSettle();
    await t.tap(taskListMenu);
  }
  await t.pumpAndSettle();
}

/// What the menu of the list offers now.
Future<List<String>> taskListActions(WidgetTester t) async {
  await t.ensureVisible(taskListMenu);
  await t.pumpAndSettle();
  await t.tap(taskListMenu);
  await t.pumpAndSettle();
  final words = [
    for (final text in t.widgetList<Text>(
      find.descendant(
        of: find.bySubtype<PopupMenuItem<VoidCallback>>(),
        matching: find.byType(Text),
      ),
    ))
      text.data!,
  ];
  await t.tapAt(Offset.zero);
  await t.pumpAndSettle();
  return words;
}

/// The [sentence] that says who sees the open list: on the page, or behind the few words that
/// stand for it on a phone.
Finder whoSees(Pattern sentence) => find.byWidgetPredicate(
  (widget) => switch (widget) {
    Text(data: final text?) => text.contains(sentence),
    Semantics(:final properties) =>
      properties.hint?.contains(sentence) ?? false,
    _ => false,
  },
  description: 'who sees the list: $sentence',
);

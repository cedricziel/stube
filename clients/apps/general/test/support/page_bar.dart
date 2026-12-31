import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// Whether the bar of the open page offers [label], in it or behind "More actions".
bool barOffers(String label) => find
    .byType(StubePageBar)
    .evaluate()
    .expand((bar) => (bar.widget as StubePageBar).actions)
    .any((action) => action.label == label);

/// Opens "More actions" when [label] is behind it and not on screen yet.
Future<void> showBarAction(WidgetTester tester, String label) async {
  if (find.text(label).evaluate().isNotEmpty || !barOffers(label)) return;
  await tester.tap(find.byType(PopupMenuButton<VoidCallback>));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
}

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Opens the menu of the album that is open, as a phone has it. Pumps a fixed
/// time, as the album may be loading behind it.
Future<void> openAlbumMenu(WidgetTester tester) async {
  await tester.tap(find.byTooltip('More actions'));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

/// The item [label] of the open menu.
Finder albumAction(String label) =>
    find.widgetWithText(PopupMenuItem<VoidCallback>, label);

/// Chooses [label] from the album's menu.
Future<void> chooseAlbumAction(WidgetTester tester, String label) async {
  await openAlbumMenu(tester);
  await tester.tap(albumAction(label));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

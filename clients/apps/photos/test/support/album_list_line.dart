import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Opens what [target] opens. Pumps a fixed time, as the list may be loading behind it.
Future<void> _open(WidgetTester tester, Finder target) async {
  await tester.ensureVisible(target);
  await tester.pump();
  await tester.tap(target);
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

/// Sorts the album list through the words at the right of its heading.
Future<void> sortAlbums(WidgetTester tester, String order) async {
  await _open(tester, find.textContaining('Sort: '));
  await tester.tap(find.widgetWithText(CheckedPopupMenuItem<bool>, order));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

/// Reads the album list again through its menu.
Future<void> chooseRefreshAlbums(WidgetTester tester) async {
  await _open(tester, find.byTooltip('Album list options'));
  await tester.tap(find.text('Refresh albums'));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

/// Whether the menu lets the list be read again now; it is closed again after the look.
Future<bool> canRefreshAlbums(WidgetTester tester) async {
  await _open(tester, find.byTooltip('Album list options'));
  final item = find.widgetWithText(PopupMenuItem<void>, 'Refresh albums');
  final enabled = tester.widget<PopupMenuItem<void>>(item).enabled;
  Navigator.of(tester.element(item)).pop();
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
  return enabled;
}

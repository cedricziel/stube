import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

/// Opens the album called [title] from the list and then its editor, which the
/// album's bar offers, behind More actions where the bar is narrow.
Future<void> openAlbumEditor(
  WidgetTester tester,
  String title,
  Future<void> Function() settle,
) async {
  final edit = find.byTooltip('Edit album $title');
  if (find.byTooltip('Back to Albums').evaluate().isEmpty) {
    final card = find.widgetWithText(PhotosAlbumCard, title);
    await tester.ensureVisible(card);
    await tester.pump();
    await tester.tap(card);
    await settle();
  }
  if (edit.evaluate().isEmpty) {
    await tester.tap(find.byTooltip('More actions'));
    await settle();
    await tester.tap(find.text('Edit album $title'));
  } else {
    await tester.tap(edit);
  }
  await settle();
}

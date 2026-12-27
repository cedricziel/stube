import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  Future<List<String>> open(WidgetTester tester, {required bool held}) async {
    final said = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: StubeMediaGrid(
            onOpen: (item) => said.add('open ${item.id}'),
            longPressLabel: 'Select',
            onLongPress: held ? (item) => said.add('held ${item.id}') : null,
            sections: const [
              StubeMediaSection(
                title: '',
                items: [StubeMediaItem(id: 'a', caption: 'Photo 1')],
              ),
            ],
          ),
        ),
      ),
    );
    return said;
  }

  testWidgets('a long press is reported apart from a tap', (tester) async {
    final said = await open(tester, held: true);

    await tester.longPress(find.byType(StubeMediaTile));
    await tester.tap(find.byType(StubeMediaTile));

    expect(said, ['held a', 'open a']);
  });

  testWidgets('without a long press action it does what a tap does', (
    tester,
  ) async {
    final said = await open(tester, held: false);

    await tester.longPress(find.byType(StubeMediaTile));

    expect(said, ['open a']);
  });
}

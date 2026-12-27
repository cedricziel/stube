import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

class _Bar extends SliverPersistentHeaderDelegate {
  @override
  double get minExtent => 80;

  @override
  double get maxExtent => 250;

  @override
  Widget build(BuildContext context, double shrink, bool overlaps) =>
      ColoredBox(
        key: const ValueKey('bar'),
        color: Theme.of(context).colorScheme.primary,
        child: const SizedBox.expand(),
      );

  @override
  bool shouldRebuild(_Bar old) => false;
}

void main() {
  testWidgets('reveal_keeps_a_tile_below_a_pinned_bar', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 600);
    addTearDown(tester.view.reset);
    final scroller = StubeMediaGridScroller();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: StubeMediaGrid(
            scroller: scroller,
            bar: SliverPersistentHeader(pinned: true, delegate: _Bar()),
            barExtent: 80,
            sections: [
              StubeMediaSection(
                title: '',
                items: [
                  for (var i = 0; i < 90; i++)
                    StubeMediaItem(id: '$i', caption: 'Photo $i'),
                ],
              ),
            ],
          ),
        ),
      ),
    );
    expect(tester.getSize(find.byKey(const ValueKey('bar'))).height, 250);

    await tester.drag(find.byType(CustomScrollView), const Offset(0, -2000));
    await tester.pumpAndSettle();
    expect(scroller.reveal('30'), isTrue);
    await tester.pumpAndSettle();

    final tile = find.byWidgetPredicate(
      (w) => w is StubeMediaTile && w.item.id == '30',
    );
    expect(tester.getTopLeft(tile).dy, greaterThanOrEqualTo(80));
  });
}

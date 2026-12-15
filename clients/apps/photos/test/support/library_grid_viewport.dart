import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_library_month_grid.dart';
import 'package:stube_ui/stube_ui.dart';

/// Ids of the built tiles whose rectangles overlap the grid's own viewport.
Set<String> visibleTileIds(WidgetTester tester) {
  final scrollable = find.descendant(
    of: find.byType(PhotosLibraryMonthGrid),
    matching: find.byType(Scrollable),
  );
  final viewport = tester.getRect(scrollable.first);
  return find
      .byType(StubeMediaTile, skipOffstage: false)
      .evaluate()
      .where((element) {
        final tile = find.byWidget(element.widget, skipOffstage: false);
        return tester.getRect(tile).overlaps(viewport);
      })
      .map((element) => (element.widget as StubeMediaTile).item.id)
      .toSet();
}

/// Ids of every built tile, including those laid out in the cache extent.
Set<String> builtTileIds(WidgetTester tester) => {
  for (final tile in tester.widgetList<StubeMediaTile>(
    find.byType(StubeMediaTile, skipOffstage: false),
  ))
    tile.item.id,
};

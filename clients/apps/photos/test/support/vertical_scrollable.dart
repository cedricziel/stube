import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Every list that scrolls down: what a Library test means by its scrollable, since the filter
/// chips above the grid scroll sideways.
final Finder verticalScrollable = find.byWidgetPredicate(
  (widget) =>
      widget is Scrollable && widget.axisDirection == AxisDirection.down,
  description: 'vertical Scrollable',
);

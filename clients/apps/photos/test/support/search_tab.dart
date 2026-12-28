import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// Search in the bottom bar, or in the rail on a wide screen.
Finder searchTab() => find.descendant(
  of: find.byWidgetPredicate(
    (widget) => widget is NavigationBar || widget is NavigationRail,
  ),
  matching: find.text('Search'),
);

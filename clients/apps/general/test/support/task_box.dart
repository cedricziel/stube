import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// The box before the task [name] in Hub's Tasks, found by what a screen reader says.
Finder taskBox(String name, {bool takeOver = false}) => find.byWidgetPredicate(
  (widget) =>
      widget is Checkbox &&
      widget.semanticLabel ==
          '${takeOver ? 'Complete and take over' : 'Complete'} $name',
  description: 'the box of $name',
);

/// Every box that is ticked, or every one that is not.
Finder taskBoxes({required bool done}) => find.byWidgetPredicate(
  (widget) => widget is Checkbox && widget.value == done,
  description: done ? 'ticked boxes' : 'empty boxes',
);

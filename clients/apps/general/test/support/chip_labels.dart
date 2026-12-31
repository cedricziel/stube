import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

/// There are choice chips, and each shows all of its words inside the screen.
void expectWholeChips(WidgetTester tester) {
  final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
  final chips = find.byType(ChoiceChip);
  expect(chips, findsWidgets);
  final labels = find.descendant(of: chips, matching: find.byType(RichText));
  for (final label in labels.evaluate()) {
    final text = label.renderObject! as RenderParagraph;
    final words = text.text.toPlainText();
    final wide = text.getMaxIntrinsicWidth(double.infinity) > text.size.width;
    expect(
      text.didExceedMaxLines || (wide && !text.softWrap),
      isFalse,
      reason: 'cut off: $words',
    );
  }
  for (final chip in chips.evaluate()) {
    final box = chip.renderObject! as RenderBox;
    expect(
      box.localToGlobal(Offset(box.size.width, 0)).dx,
      lessThanOrEqualTo(width),
    );
  }
}

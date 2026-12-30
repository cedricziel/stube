import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

/// A narrow phone with the system's text at 200%.
void useLargeTextPhone(WidgetTester tester) {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  tester.platformDispatcher.textScaleFactorTestValue = 2;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

/// What holds of every page at large text: no text is cut short, and none breaks inside a word.
void expectReadable(WidgetTester tester) {
  expect(tester.takeException(), isNull);
  for (final paragraph
      in tester.allRenderObjects.whereType<RenderParagraph>()) {
    final words = paragraph.text.toPlainText();
    expect(paragraph.didExceedMaxLines, isFalse, reason: 'cut short: $words');
    for (final word in RegExp(r'[^\s\u200B\-/.]+').allMatches(words)) {
      final lines = paragraph
          .getBoxesForSelection(
            TextSelection(baseOffset: word.start, extentOffset: word.end),
          )
          .map((box) => box.top.round())
          .toSet();
      expect(lines.length, lessThan(2), reason: 'broken: ${word[0]}');
    }
  }
}

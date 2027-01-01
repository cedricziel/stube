// A tab's label stays one line: a long word shrinks a little and is never broken.

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../support/bundled_font.dart';

void main() {
  Future<void> bar(
    WidgetTester tester, {
    required double width,
    double text = 1,
    String last = 'Einstellungen',
  }) async {
    await tester.runAsync(loadBundledFont);
    tester.view
      ..physicalSize = Size(width, 800)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(text)),
          child: child!,
        ),
        home: StubeScaffold(
          current: 0,
          onSelected: (_) {},
          destinations: [
            for (final label in ['Start', 'Dateien', 'Fotos', last])
              StubeDestination(
                label: label,
                icon: 'folder',
                page: const SizedBox.shrink(),
              ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  RenderParagraph label(WidgetTester tester, String text) =>
      tester.renderObject<RenderParagraph>(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text(text),
        ),
      );

  /// The size the label is drawn at, the reader's text size included.
  double drawn(RenderParagraph paragraph) =>
      paragraph.textScaler.scale((paragraph.text as TextSpan).style!.fontSize!);

  /// One line, and the whole word on it.
  void expectOneWholeLine(WidgetTester tester, String text) {
    final paragraph = label(tester, text);
    final boxes = paragraph.getBoxesForSelection(
      TextSelection(baseOffset: 0, extentOffset: text.length),
    );
    expect({for (final box in boxes) box.top}, hasLength(1), reason: text);
    expect(
      paragraph.getMaxIntrinsicWidth(double.infinity),
      lessThanOrEqualTo(paragraph.size.width + 0.5),
      reason: '$text is cut off',
    );
  }

  for (final (width, scale) in [(320.0, 1.0), (320.0, 2.0), (390.0, 2.0)]) {
    testWidgets('a long tab label stays whole at $width and $scale', (
      tester,
    ) async {
      await bar(tester, width: width, text: scale);
      for (final text in ['Start', 'Dateien', 'Fotos', 'Einstellungen']) {
        expectOneWholeLine(tester, text);
        expect(drawn(label(tester, text)), greaterThanOrEqualTo(10));
      }
    });
  }

  testWidgets('a label that has room keeps its size', (tester) async {
    await bar(tester, width: 390);
    expect(drawn(label(tester, 'Start')), 12);
    expect(drawn(label(tester, 'Einstellungen')), 12);
  });

  testWidgets('a label too long for any readable size is cut, not broken', (
    tester,
  ) async {
    const long = 'Haushaltsgeräteverzeichnis';
    await bar(tester, width: 320, last: long);
    final paragraph = label(tester, long);
    final boxes = paragraph.getBoxesForSelection(
      const TextSelection(baseOffset: 0, extentOffset: long.length),
    );
    expect({for (final box in boxes) box.top}, hasLength(1));
    expect(drawn(paragraph), 10);
  });
}

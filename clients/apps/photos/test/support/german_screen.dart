import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final _english = RegExp(
  r'\b(the|your|you|and|is|are|not|to|from|for|with|up|back|again|this|access|now)\b',
  caseSensitive: false,
);
final _informal = RegExp(
  r'\b(du|dein\w*|dir|dich|versuche|wähle|prüfe|öffne|erlaube|melde|schaffe|setze|tippe|sieh|lass|bestätige)\b',
  caseSensitive: false,
);

/// Whether [text] has an English word in it or says "du".
bool isInformalOrEnglish(String text) =>
    _english.hasMatch(text) || _informal.hasMatch(text);

/// Every text the screen shows.
Iterable<String> textsOnScreen(WidgetTester tester) => tester
    .widgetList<RichText>(find.byType(RichText, skipOffstage: false))
    .map((text) => text.text.toPlainText())
    .where((text) => text.trim().isNotEmpty);

/// The screen has words, and none of them is English or, when [formal], says "du".
void expectGerman(WidgetTester tester, {bool formal = false}) {
  final texts = textsOnScreen(tester).toList();
  expect(texts, isNotEmpty);
  expect(texts.where(_english.hasMatch), isEmpty);
  if (formal) expect(texts.where(_informal.hasMatch), isEmpty);
}

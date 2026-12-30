import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

final _english = RegExp(
  r'\b(the|your|you|and|is|are|not|to|from|for|again|this|now|member|sign|used|expires|remove|cancel|edit|delete|list|lists|task|tasks|add|move|only|undo|done|save|refresh|date|due|completed)\b',
  caseSensitive: false,
);
final _informal = RegExp(
  r'\b(du|dein\w*|dir|dich|versuche|prüfe|verwende|gib|melde|schick|sieh|speichere|lösche|wähle|erstelle|installiere|öffne|klicke|tippe|füge|folge|lade|lass|lehne|kopiere|frage|teile|sende|bitte)\b',
  caseSensitive: false,
);

/// The screen has words, and none of them is English or, when [formal], says "du". [names] are
/// words that people gave, also where a sentence quotes one.
void expectGerman(
  WidgetTester tester, {
  bool formal = false,
  Set<String> names = const {},
}) {
  final texts = tester
      .widgetList<RichText>(find.byType(RichText))
      .map((text) => text.text.toPlainText())
      .where((text) => !text.startsWith('@') && !names.contains(text))
      .toList();
  expect(texts, isNotEmpty);
  for (final text in texts) {
    expectGermanText(
      names.fold(text, (text, name) => text.replaceAll('„$name“', '')),
      formal: formal,
    );
  }
}

/// [text] has no English word and, when [formal], does not say "du".
void expectGermanText(String text, {bool formal = false}) {
  // An app that is called so in every language.
  final words = text.replaceAll('Tasks.org', '');
  expect(words, isNot(matches(_english)));
  if (formal) expect(text, isNot(matches(_informal)));
}

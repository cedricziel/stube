import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The iPhone Share sheet is written in Swift and cannot use the app's widgets, so the words it
/// shares with the app's own share sheet are copied. A Swift line that ends in `// flutter` (English,
/// `lib/texts/share_words.dart`) or `// flutter de` (German, `share_words_de.dart`) says "this text
/// is the app's, word for word"; this test fails when the app's words do not contain it.
/// Interpolations (`\(x)` in Swift, `$x` and `${x}` in Dart) stand for one placeholder on both
/// sides, and the Dart side must hold the whole text as one literal.
void main() {
  final swift = File('ios/ShareExtension/ShareStrings.swift')
      .readAsStringSync();
  String normalizeDart(String text) => text
      .replaceAll(RegExp(r'\$\{[^}]*\}'), '§')
      .replaceAll(RegExp(r'\$[A-Za-z_]\w*'), '§');

  List<String> tagged(String marker) => [
    for (final line in swift.split('\n'))
      if (line.trimRight().endsWith(marker)) _literal(line),
  ];

  for (final (marker, file) in [
    ('// flutter', 'lib/texts/share_words.dart'),
    ('// flutter de', 'lib/texts/share_words_de.dart'),
  ]) {
    test('sheet_strings_match_the_flutter_sheet $file', () {
      final words = tagged(marker);
      final dart = normalizeDart(File(file).readAsStringSync());
      expect(
        words,
        isNotEmpty,
        reason: 'the Swift file tags the words it copies',
      );
      final missing = [
        for (final text in words)
          if (!dart.contains("'$text'") && !dart.contains('"$text"')) text,
      ];
      expect(
        missing,
        isEmpty,
        reason: 'Swift words tagged `$marker` that $file does not contain',
      );
    });
  }

  test('the_tagged_words_include_the_ones_the_sheet_must_not_reword', () {
    expect(
      tagged('// flutter'),
      containsAll(<String>[
        'Add to Stube Photos',
        'Library only',
        'Added to your library, in no album.',
        'Sign in to Stube Photos first.',
        'Choose the account to add these to.',
        'Cancel',
        'Add',
      ]),
    );
    expect(tagged('// flutter de'), contains('Zu Stube Photos hinzufügen'));
  });
}

/// The text between the first and the last quote of a tagged Swift line, with `\(…)` as `§`.
String _literal(String line) {
  final start = line.indexOf('"');
  final end = line.lastIndexOf('"');
  final text = line.substring(start + 1, end);
  return text.replaceAll(RegExp(r'\\\([^)]*\)'), '§');
}

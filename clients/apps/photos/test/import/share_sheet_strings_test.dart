import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The iPhone Share sheet is written in Swift and cannot use the app's widgets, so the words it
/// shares with the app's own share sheet (its words are in `lib/texts/share_words.dart`) are copied. A Swift line
/// that ends in `// flutter` says "this text is the app's, word for word"; this test fails when the
/// app's sheet does not contain it. Interpolations (`\(x)` in Swift, `$x` and `${x}` in Dart) stand
/// for one placeholder on both sides, and the Dart side must hold the whole text as one literal.
void main() {
  final swift = File('ios/ShareExtension/ShareStrings.swift')
      .readAsStringSync();
  final dart = File('lib/texts/share_words.dart').readAsStringSync();

  const marker = '// flutter';
  final tagged = <String>[
    for (final line in swift.split('\n'))
      if (line.trimRight().endsWith(marker)) _literal(line),
  ];

  String normalizeDart(String text) => text
      .replaceAll(RegExp(r'\$\{[^}]*\}'), '§')
      .replaceAll(RegExp(r'\$[A-Za-z_]\w*'), '§');
  final dartText = normalizeDart(dart);

  test('sheet_strings_match_the_flutter_sheet', () {
    expect(
      tagged,
      isNotEmpty,
      reason: 'the Swift file tags the words it copies',
    );
    final missing = [
      for (final text in tagged)
        if (!dartText.contains("'$text'") && !dartText.contains('"$text"'))
          text,
    ];
    expect(
      missing,
      isEmpty,
      reason: 'Swift words tagged `// flutter` that share_words.dart does not contain',
    );
  });

  test('the_tagged_words_include_the_ones_the_sheet_must_not_reword', () {
    expect(
      tagged,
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
  });
}

/// The text between the first and the last quote of a tagged Swift line, with `\(…)` as `§`.
String _literal(String line) {
  final start = line.indexOf('"');
  final end = line.lastIndexOf('"');
  final text = line.substring(start + 1, end);
  return text.replaceAll(RegExp(r'\\\([^)]*\)'), '§');
}

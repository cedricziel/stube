import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_tokens/stube_tokens.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  test('every bundled font file matches the lock file', () {
    final lock = jsonDecode(
      File('fonts/fonts.lock.json').readAsStringSync(),
    ) as Map<String, Object?>;
    final locked = <String, String>{
      for (final font in (lock['fonts']! as List).cast<Map<String, Object?>>())
        font['file']! as String: font['sha256']! as String,
    };
    final bundled = <String, String>{
      for (final file in Directory('fonts').listSync().whereType<File>())
        if (file.path.endsWith('.ttf'))
          file.uri.pathSegments.last:
              '${sha256.convert(file.readAsBytesSync())}',
    };

    expect(bundled, locked);
  });

  test('every text style uses the bundled family, set by the theme or not', () {
    const sans = 'packages/stube_ui/${StubeFonts.sans}';
    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      final text = theme.textTheme;
      for (final style in <TextStyle?>[
        text.displayLarge,
        text.displaySmall,
        text.headlineSmall,
        text.titleLarge,
        text.titleSmall,
        text.bodyLarge,
        text.bodySmall,
        text.labelLarge,
        text.labelMedium,
      ]) {
        expect(style!.fontFamily, sans);
        expect(style.fontFamilyFallback, StubeFonts.sansFallback);
      }
    }
  });
}

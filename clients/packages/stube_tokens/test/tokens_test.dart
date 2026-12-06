import 'dart:convert';
import 'dart:io';

import 'package:stube_tokens/stube_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('light_surface_raised_matches_source', () {
    final source = jsonDecode(
      _repoFile('design/tokens/semantic.light.tokens.json').readAsStringSync(),
    ) as Map<String, Object?>;
    final colors = source['color']! as Map<String, Object?>;
    final token = colors['surface-raised']! as Map<String, Object?>;
    final value = token[r'$value']! as Map<String, Object?>;
    final hex = (value['hex']! as String).substring(1);

    expect(
      StubeColors.light.surfaceRaised,
      0xFF000000 | int.parse(hex, radix: 16),
    );
  });

  test('typography_uses_the_font_families', () {
    expect(StubeText.code.fontFamily, StubeFonts.mono);
    expect(StubeText.body.fontSize, 15.0);
  });

  test('icons_match_the_registry', () {
    final registry = jsonDecode(
      _repoFile('design/icons/icons.json').readAsStringSync(),
    ) as Map<String, Object?>;
    expect(stubeIcons.keys, containsAll(registry.keys));
    expect(stubeIcons['files'], contains('stroke-width="1.75"'));
  });
}

/// A file of the repository, found from any working directory inside it.
File _repoFile(String path) {
  for (var dir = Directory.current; ; dir = dir.parent) {
    final file = File('${dir.path}/$path');
    if (file.existsSync()) return file;
    if (dir.parent.path == dir.path) throw StateError('$path not found');
  }
}

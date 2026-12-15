import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _screens = [
  'library',
  'library-320-short',
  'library-empty',
  'library-error',
];

void main() {
  test('photos_library_guide_names_online_only_scope_and_synthetic_data', () {
    final guide = File('../../../docs/photos-online-library.md');
    expect(guide.existsSync(), isTrue);
    final text = guide.readAsStringSync();

    expect(text, contains('online-only'));
    expect(text, contains('server-authorized photos'));
    expect(text, contains('keeps no offline copy'));
    expect(text, contains('All sample content in this guide is synthetic.'));
    expect(text, contains('https://home.example.org'));

    expect(text, contains('PHOTOS_SCREEN_EXPORT_DIR='));
    expect(text, contains('PHOTOS_SCREEN_EXPORT_FONT='));
    expect(
      text,
      contains('apps/photos/test/screen_export_test.dart --dart-define'),
    );
    expect(text, contains('for screen in ${_screens.join(' ')}; do'));

    final images = RegExp(r'!\[[^\]]*\]\(([^)]+)\)')
        .allMatches(text)
        .map((match) => match.group(1)!)
        .toList();
    expect(images, [
      for (final screen in _screens) 'images/photos-online-library/$screen.png',
    ]);
    for (final image in images) {
      final file = File('${guide.parent.path}/$image');
      expect(file.existsSync(), isTrue, reason: image);
      expect(file.lengthSync(), greaterThan(0), reason: image);
    }

    final readme = File('README.md').readAsStringSync();
    expect(readme, contains('../../../docs/photos-online-library.md'));
  });
}

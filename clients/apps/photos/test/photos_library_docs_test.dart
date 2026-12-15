import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _screens = [
  'library',
  'library-320-short',
  'still-viewer',
  'still-viewer-zoomed',
  'still-viewer-320-short',
  'library-empty',
  'library-error',
];

const _arial = [
  'still-viewer',
  'still-viewer-zoomed',
  'still-viewer-320-short',
];
final _dejavu = _screens.where((screen) => !_arial.contains(screen)).toSet();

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
    expect(
      text,
      contains(
        'for screen in ${_screens.where(_dejavu.contains).join(' ')}; do',
      ),
    );
    expect(
      text,
      contains(
        'for screen in ${_screens.where(_arial.contains).join(' ')}; do',
      ),
    );
    expect(text, contains('rendered on a Mac with the system Arial'));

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

  String openOnePhoto() {
    final text = File('../../../docs/photos-online-library.md')
        .readAsStringSync();
    final start = text.indexOf('## Open one photo');
    expect(start, isNonNegative);
    final end = text.indexOf('\n## ', start + 1);
    return text.substring(start, end);
  }

  test('photos_library_guide_describes_still_navigation_and_zoom', () {
    final section = openOnePhoto();

    expect(section, isNot(contains('a back button and nothing else')));
    expect(section, contains('**Previous photo**'));
    expect(section, contains('**Next photo**'));
    expect(section, contains('**Photo 3 of 7**'));
    expect(section, contains('Swipe left for the next photo'));
    expect(section, contains('up to 2x'));
    expect(section, contains('double-tap'));
    expect(section, contains('Drag to pan while zoomed'));
    expect(section, contains('**Reset zoom**'));
    expect(section, contains('only while the photo is zoomed'));
    expect(section, contains('**Back to Library**'));
    expect(section, contains('system Back'));
    expect(section, contains('Escape'));
    expect(section, contains('same scroll position'));
    expect(section, contains('last photo you viewed'));
    expect(section, contains('closes by itself'));
    expect(section, contains('keyboard focus'));
  });

  test(
    'photos_library_guide_states_no_original_and_no_cross_month_navigation',
    () {
      final section = openOnePhoto();
      expect(section, contains('no sharing, selection, original download'));
      expect(section, contains('video playback'));
      expect(section, contains('never moves to another month'));
      expect(section, contains('previews, not the original'));

      final guide = File('../../../docs/photos-online-library.md')
          .readAsStringSync();
      for (final claim in [
        'TestFlight',
        'App Store',
        'VoiceOver',
        'TalkBack',
        'release',
      ]) {
        expect(guide, isNot(contains(claim)), reason: claim);
      }
    },
  );
}

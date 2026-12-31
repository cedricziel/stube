import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _screens = [
  'library',
  'library-320-short',
  'still-viewer',
  'still-viewer-320-short',
  'still-viewer-wide',
  'still-viewer-info',
  'library-empty',
  'library-error',
];

void main() {
  test('photos_library_guide_names_what_is_saved_and_synthetic_data', () {
    final guide = File('../../../docs/photos-online-library.md');
    expect(guide.existsSync(), isTrue);
    final text = guide.readAsStringSync();

    expect(text, contains('Offline, showing saved items'));
    expect(text, contains('server-authorized photos'));
    expect(text, contains('Signing out deletes them.'));
    expect(text, contains('All sample content in this guide is synthetic.'));
    expect(text, contains('https://home.example.org'));

    expect(text, contains('PHOTOS_SCREEN_EXPORT_DIR='));
    expect(
      text,
      contains('apps/photos/test/screen_export_test.dart --dart-define'),
    );
    expect(
      text,
      contains('for screen in ${_screens.join(' ')}; do'),
      reason: 'one loop renders every screen',
    );
    expect(text, isNot(contains('PHOTOS_SCREEN_EXPORT_FONT=')));
    expect(text, contains('bundled Atkinson Hyperlegible'));
    expect(text, isNot(contains('DejaVu Sans (')));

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

  test('photos_library_guide_describes_title_count_and_date_chips', () {
    final text = File('../../../docs/photos-online-library.md')
        .readAsStringSync();
    final start = text.indexOf('## Browse by month and day');
    expect(start, isNonNegative);
    final section = text.substring(start, text.indexOf('\n## ', start + 1));

    expect(section, contains('says **Library**'));
    expect(section, contains('Account avatar'));
    expect(section, contains('**7 items**'));
    expect(section, contains('**1 item**'));
    expect(
      section,
      contains("counts the photos and videos in that month's grid"),
    );
    expect(
      section,
      contains('including the ones you have not scrolled to yet'),
    );
    expect(section, contains('the number goes down'));
    expect(section, contains('as you scroll'));
    expect(section, isNot(contains('tiles on screen')));
    expect(section, isNot(contains('never includes')));
    expect(section, contains('**Jul 5**'));
    expect(section, contains('names the year too'));
    expect(section, contains('full date'));
    expect(section, contains('once for each day'));
  });

  test('photos_library_guide_describes_heart_and_video_length', () {
    final text = File('../../../docs/photos-online-library.md')
        .readAsStringSync();
    final start = text.indexOf('## Browse by month and day');
    final section = text.substring(start, text.indexOf('\n## ', start + 1));

    expect(section, contains('A **heart** at the top right'));
    expect(section, contains('marked as a favourite'));
    expect(section, contains('the length sits beside the glyph'));
    expect(section, contains('**1:23**'));
    expect(section, contains('rounded to the nearest second'));
    expect(section, contains('0:01 as the shortest'));
    expect(section, contains('hours, minutes and seconds from one hour'));
    expect(section, contains('only the play glyph shows'));
    expect(section, contains('never guesses a length'));
    expect(section, contains('The marks are not buttons'));
    expect(section, contains('a video plays'));
    expect(section, contains('1.5 times'));
    expect(section, contains('reads each tile once'));
    expect(section, contains('1 minute 5 seconds'));
    expect(
      section,
      contains('including the ones you have not scrolled to yet'),
      reason: 'the corrected count wording stays',
    );
  });

  test('photos_library_guide_names_the_handle_and_go_to_month', () {
    final text = File('../../../docs/photos-online-library.md')
        .readAsStringSync();
    final start = text.indexOf('## Find a month');
    expect(start, isNonNegative);
    final section = text.substring(start, text.indexOf('\n## ', start + 1));

    expect(section, contains('handle'));
    expect(section, contains('**Go to month**'));
    expect(section, contains('a year and then a month'));
    for (final key in ['Page Up', 'Page Down', 'Home', 'End']) {
      expect(section, contains('**$key**'));
    }
    expect(text, isNot(contains('Older action')));
    expect(text, isNot(contains('**Older**')));
    expect(text, isNot(contains('**Newer**')));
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
    expect(section, contains('A double-tap goes to 2x and a pinch up to 5x'));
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

  test('photos_library_guide_describes_send_copy_and_its_location_warning', () {
    final section = openOnePhoto();
    expect(section, contains('### Send a copy'));
    expect(section, contains('where and when the photo was taken'));
    expect(section, contains('nothing is sent until you choose'));
    expect(section, contains('unchanged'));
    expect(section, contains('never sends the smaller preview'));
    expect(section, contains('**Preview** sends a screen-sized copy'));
    expect(section, contains('never switches to the original'));
    expect(section, contains('deletes when the share sheet closes'));
    expect(section, contains('does not claim a copy was sent'));
    expect(section, contains('leaves every other file in that cache alone'));
    expect(section, contains('never follows a shortcut'));
  });

  test('photos_library_guide_describes_send_without_metadata', () {
    final text = File('../../../docs/photos-online-library.md')
        .readAsStringSync();
    final section = text.substring(
      text.indexOf('### Send a copy without metadata (JPEG only)'),
      text.indexOf('### Save to your phone'),
    );

    expect(section, contains('Remove metadata (JPEG only)'));
    expect(section, contains('is off'));
    expect(section, contains('exactly as it is'));
    for (final removed in [
      'where and when the photo was taken',
      'who took it',
      'the camera and its settings',
      'any caption or rating',
    ]) {
      expect(section, contains(removed));
    }
    expect(section, contains('not recompressed or resized'));
    expect(section, contains('Not hidden'));
    expect(section, contains('anything you can see in the picture'));
    expect(section, contains('It never sends the original in its place'));
    for (final why in [
      'Supported JPEG photos only',
      'HEIC',
      'motion clip',
      'depth map',
      'HDR gain map',
      'colour profile the app does not know',
      'optional ID field is dropped',
    ]) {
      expect(section, contains(why));
    }
    expect(section, contains('deletes the downloaded original before'));
    expect(section, contains('Save to phone'));
  });

  test('photos_library_guide_describes_save_to_device', () {
    final section = openOnePhoto();
    expect(section, contains('### Save to your phone'));
    expect(section, contains('where and when the photo was taken'));
    expect(section, contains('only adds'));
    expect(section, contains('Save again'));
    expect(section, contains('never saves the smaller preview'));
    expect(section, contains('until the app hands the photo to your phone'));
    expect(section, contains('stores the whole photo or nothing'));
    expect(section, contains('for the account you are signed in with'));
  });

  test('photos_library_guide_states_when_the_original_loads_and_cross_month_navigation', () {
    final section = openOnePhoto();
    expect(section, contains('or a video to play it'));
    expect(section, contains('return to the Library grid and tap **Select**'));
    expect(section, contains('The app makes no link'));
    expect(section, contains('**Photo info**'));
    expect(
      section,
      contains('Opening the panel doesn’t download the original'),
    );
    expect(section, contains('You can step from one month into the next.'));
    expect(section, contains('the original only when you zoom in past 2x'));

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
  });
}

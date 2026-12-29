// The share guide (photos-share-import 8.1): it says what the app does in words the app has, every
// image it links exists in both themes, and the manual device checks and the UI skill name the
// iPhone extension. These read files, so they run anywhere.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_sheet.dart';

void main() {
  final root = '../../..';
  final guide = File('$root/docs/photos-share-import.md');
  final text = guide.readAsStringSync();

  test(
    'share_guide_says_the_data_is_synthetic_and_the_renders_are_real_widgets',
    () {
      expect(text, contains('All sample content in this guide is synthetic.'));
      expect(text, contains('https://home.example.org'));
      expect(text, contains('real-widget renders'));
      expect(text, contains('has not been checked on a real iPhone'));
    },
  );

  test('share_guide_uses_the_words_the_sheet_and_the_queue_use', () {
    final sheet = File('lib/import/share_sheet.dart').readAsStringSync();
    expect(text, contains(shareSheetTitle));
    for (final words in [
      'Library only',
      'Upload over mobile data for this share',
    ]) {
      expect(sheet, contains(words), reason: 'the app no longer says "$words"');
      expect(text, contains(words));
    }
    expect(
      File('lib/import/import_mobile_data.dart').readAsStringSync(),
      contains('Use mobile data for this share'),
    );
    expect(text, contains('Use mobile data for this share'));
    expect(text, contains('Waiting for Wi-Fi.'));
    for (final status in [
      'Needs you',
      'Already in your library',
      'Too large',
    ]) {
      expect(
        File('lib/import/import_item_words.dart').readAsStringSync(),
        contains(status),
      );
      expect(text, contains('**$status**'));
    }
  });

  test('share_guide_states_the_iphone_limits', () {
    expect(text, contains('Open Stube Photos once, then share again'));
    expect(text, contains('30 days'));
    expect(text, contains('the next time you open the app'));
    expect(text, contains('no promise that the app runs in the background'));
    expect(text, contains('never sent to another account'));
    expect(text, contains('makes no promise about it'));
  });

  test(
    'share_guide_links_each_image_in_day_and_evening_and_the_files_exist',
    () {
      final links = RegExp(r'\]\((images/photos-share-import/[^)]+\.png)\)')
          .allMatches(text)
          .map((m) => m.group(1)!)
          .toList();
      expect(links.toSet(), hasLength(8));
      for (final state in [
        'share-sheet',
        'share-sheet-mobile-data',
        'share-sheet-left-out',
        'share-sheet-shared-album',
      ]) {
        expect(links, contains('images/photos-share-import/$state.png'));
        expect(
          links,
          contains('images/photos-share-import/$state-evening.png'),
        );
      }
      for (final link in links) {
        expect(File('$root/docs/$link').existsSync(), isTrue, reason: link);
      }
    },
  );

  test('share_guide_gives_the_command_that_makes_the_images', () {
    expect(
      text,
      contains('PHOTOS_SHARE_EXPORT_DIR=../docs/images/photos-share-import'),
    );
    expect(
      text,
      contains('apps/photos/test/import/share_sheet_capture_test.dart'),
    );
    expect(
      File('test/import/share_sheet_capture_test.dart').existsSync(),
      isTrue,
    );
  });

  test('device_checks_cover_the_iphone_and_tick_nothing_that_was_not_run', () {
    final testing = File('$root/clients/TESTING.md').readAsStringSync();
    final section = testing
        .split('## Share to Photos (iPhone, photos-share-import group 5)')
        .last
        .split('\n## ')
        .first;
    expect(section, contains('real Live Photo'));
    expect(section, contains('Nothing below was run on an iPhone.'));
    expect(section, isNot(contains('- [x]')));
  });

  test('ui_skill_explains_the_native_share_sheet_exception', () {
    final skill = File('$root/.claude/skills/stube-ui/SKILL.md')
        .readAsStringSync();
    final sheet = skill
        .split('\n')
        .singleWhere((line) => line.contains('iPhone Share extension sheet'));
    expect(sheet, contains('native SwiftUI exception'));
    expect(sheet, contains('memory'));
  });
}

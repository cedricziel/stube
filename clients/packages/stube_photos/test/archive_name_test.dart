import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/src/archive_name.dart';

void main() {
  final at = DateTime(2026, 3, 4, 5, 6, 7);
  const stamp = '2026-03-04 05.06.07.zip';

  String name(String? title) => archiveFileName(title, at);

  test('an_album_export_is_named_after_the_album_and_the_local_time', () {
    expect(name('Hillside'), 'Hillside $stamp');
    expect(name('Ferien in Köln'), 'Ferien in Köln $stamp');
  });

  test('a_selection_export_is_named_photos_and_the_local_time', () {
    expect(name(null), 'Photos $stamp');
  });

  test('two_exports_a_second_apart_have_different_names', () {
    expect(
      archiveFileName(null, at),
      isNot(archiveFileName(null, at.add(const Duration(seconds: 1)))),
    );
  });

  test('a_title_can_never_choose_a_folder_or_break_a_file_system', () {
    expect(
      name('Tom/Ann\\2024: "best" <of> a|b?*'),
      'Tom Ann 2024 best of a b $stamp',
    );
    expect(name('a\u0000b\nc\u007fd\u0085e'), 'abcde $stamp');
    expect(name('evil\u202Egpj'), 'evilgpj $stamp');
    expect(name('../..'), 'Photos $stamp');
    expect(name('  .hidden'), 'hidden $stamp');
  });

  test('nothing_left_of_a_title_falls_back_to_photos', () {
    for (final title in ['', '   ', '...', '/', '\u0001']) {
      expect(name(title), 'Photos $stamp', reason: title);
    }
  });

  test('a_reserved_windows_name_is_not_used', () {
    for (final title in [
      'CON',
      'nul',
      'Aux',
      'COM1',
      'lpt9',
      'con.backup',
      'PRN ',
    ]) {
      expect(name(title), 'Photos $stamp', reason: title);
    }
    expect(name('Contacts'), 'Contacts $stamp');
    expect(name('CON 2024'), 'CON 2024 $stamp');
  });

  test('a_long_title_is_cut_between_characters', () {
    for (final character in ['a', 'ä', '👨‍👩‍👧‍👦', '🇩🇪']) {
      final made = name(character * 300);
      final title = made.substring(0, made.length - stamp.length - 1);

      expect(
        utf8.encode(made).length,
        lessThanOrEqualTo(200),
        reason: character,
      );
      expect(title, character * (title.length ~/ character.length));
      expect(title, isNotEmpty);
    }
  });
}

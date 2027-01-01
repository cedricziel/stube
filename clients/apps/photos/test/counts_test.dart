import 'package:flutter_test/flutter_test.dart';
import 'package:photos/counts.dart';
import 'package:photos/texts/backup_headline_words.dart';
import 'package:photos/texts/backup_headline_words_de.dart';

void main() {
  test('a_count_is_written_in_groups_of_three', () {
    for (final (count, english, german) in [
      (0, '0', '0'),
      (999, '999', '999'),
      (1327, '1,327', '1.327'),
      (12345, '12,345', '12.345'),
      (1234567, '1,234,567', '1.234.567'),
    ]) {
      expect(count.english, english);
      expect(count.german, german);
    }
  });

  test('the_backup_writes_its_counts_like_the_library', () {
    const english = EnglishBackupHeadlineWords();
    const german = GermanBackupHeadlineWords();
    expect(english.inThisBackup(1286, 12345), '1,286 of 12,345 in this backup');
    expect(
      german.inThisBackup(1286, 12345),
      '1.286 von 12.345 in dieser Sicherung',
    );
    expect(english.notBackedUp(12345), startsWith('12,345 items'));
    expect(german.notBackedUp(12345), startsWith('12.345 Objekte'));
  });
}

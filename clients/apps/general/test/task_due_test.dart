import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/task_due.dart';
import 'package:general/texts/tasks_texts.dart';
import 'package:general/texts/tasks_texts_de.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
    TextSpan due(
      String day, {
      String now = '2026-12-31T23:30:00',
      TasksTexts says = const EnglishTasksTexts(),
    }) => dueWords(
      day,
      now: DateTime.parse(now),
      says: says,
      dates: const DefaultMaterialLocalizations(),
      theme: theme,
    );

    group(theme.brightness.name, () {
      test('a day near today is said in words', () {
        expect(due('2026-12-31').text, 'Today');
        expect(due('2027-01-01').text, 'Tomorrow');
        expect(due('2026-12-30').text, 'Overdue · Dec 30');
        expect(due('2027-01-02').text, 'Jan 2');
        const german = GermanTasksTexts();
        expect(due('2026-12-31', says: german).text, 'Heute');
        expect(due('2027-01-01', says: german).text, 'Morgen');
        expect(due('2026-12-30', says: german).text, 'Überfällig · Dec 30');
      });

      test('a date has its year only when it is another year and far', () {
        expect(due('2027-02-11').text, 'Feb 11');
        expect(due('2027-02-12').text, 'Feb 12, 2027');
        expect(due('2026-01-02').text, 'Overdue · Jan 2');
        expect(due('2025-12-31').text, 'Overdue · Dec 31, 2025');
      });

      test('the next day is tomorrow also when the clocks change', () {
        for (final (now, day) in [
          ('2027-03-27T12:00:00', '2027-03-28'),
          ('2027-03-28T00:30:00', '2027-03-29'),
          ('2027-10-30T12:00:00', '2027-10-31'),
          ('2027-10-31T23:30:00', '2027-11-01'),
        ]) {
          expect(due(day, now: now).text, 'Tomorrow', reason: day);
        }
      });

      test('overdue and today have colours of their own', () {
        final late = due('2026-12-30').style?.color;
        final today = due('2026-12-31').style?.color;
        expect(late, theme.colorScheme.error);
        expect(today, isNotNull);
        expect(today, isNot(late));
        expect(due('2027-01-01').style, isNull);
        expect(due('2027-01-02').style, isNull);
      });
    });
  }
}

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/tasks_texts.dart';

/// How far from today a date is still told without its year, as on the web.
const _soon = 6 * 7;

/// The day [stored], given as `2026-12-31`, as somebody would say it at [now]: overdue and today
/// in words with a colour of their own, tomorrow in words, and every other day as its date.
TextSpan dueWords(
  String stored, {
  required DateTime now,
  required TasksTexts says,
  required MaterialLocalizations dates,
  required ThemeData theme,
}) {
  // Days of 24 hours, also where the clocks change.
  final at = DateTime.parse('${stored}T00:00:00Z');
  final days = at.difference(DateTime.utc(now.year, now.month, now.day)).inDays;
  if (days == 0) {
    return TextSpan(
      text: says.today,
      style: TextStyle(
        color: Color(theme.extension<StubeTokens>()!.colors.warning),
      ),
    );
  }
  if (days == 1) return TextSpan(text: says.tomorrow);
  final date = days.abs() <= _soon || at.year == now.year
      ? dates.formatShortMonthDay(at)
      : dates.formatShortDate(at);
  return days < 0
      ? TextSpan(
          text: says.overdue(date),
          style: TextStyle(color: theme.colorScheme.error),
        )
      : TextSpan(text: date);
}

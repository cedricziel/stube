import 'package:material_ui/material_ui.dart';

import 'texts/en.dart';
import 'texts/photos_texts.dart';

/// The time of day of [at], following the phone's 12 or 24-hour setting.
String clockWords(BuildContext context, DateTime at) =>
    MaterialLocalizations.of(context).formatTimeOfDay(
      TimeOfDay.fromDateTime(at),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );

/// When something in the past happened, in words: "just now", "5 min ago", "today at 14:05",
/// "yesterday at 14:05", then the date and the time. The time follows the phone's 12 or 24-hour
/// setting.
String whenWords(
  BuildContext context,
  DateTime at,
  DateTime now, [
  PhotosTexts says = const EnglishPhotosTexts(),
]) {
  final l10n = MaterialLocalizations.of(context);
  final gap = now.difference(at);
  if (gap < const Duration(minutes: 1)) return says.justNow;
  if (gap < const Duration(hours: 1)) return says.minutesAgo(gap.inMinutes);
  final time = clockWords(context, at);
  final date = at.year == now.year
      ? l10n.formatMediumDate(at)
      : '${l10n.formatMediumDate(at)}, ${at.year}';
  return switch (calendarDaysBetween(now, at)) {
    0 => says.todayAt(time),
    1 => says.yesterdayAt(time),
    _ => says.dateAt(date, time),
  };
}

/// How many calendar days [later] is after [earlier], from their dates alone: a local day of 23 or
/// 25 hours (a clock change) is still one day.
int calendarDaysBetween(DateTime later, DateTime earlier) => DateTime.utc(
  later.year,
  later.month,
  later.day,
).difference(DateTime.utc(earlier.year, earlier.month, earlier.day)).inDays;

import 'package:material_ui/material_ui.dart';

/// When something in the past happened, in words: "just now", "5 min ago", "today at 14:05",
/// "yesterday at 14:05", then the date and the time. The time follows the phone's 12 or 24-hour
/// setting.
String whenWords(BuildContext context, DateTime at, DateTime now) {
  final l10n = MaterialLocalizations.of(context);
  final gap = now.difference(at);
  if (gap < const Duration(minutes: 1)) return 'just now';
  if (gap < const Duration(hours: 1)) return '${gap.inMinutes} min ago';
  final time = l10n.formatTimeOfDay(
    TimeOfDay.fromDateTime(at),
    alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
  );
  final today = DateTime(now.year, now.month, now.day);
  final day = DateTime(at.year, at.month, at.day);
  return switch (today.difference(day).inDays) {
    0 => 'today at $time',
    1 => 'yesterday at $time',
    _ => '${l10n.formatMediumDate(at)} at $time',
  };
}

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/viewer_words.dart';

/// Names an open photo by when it was taken: the date, with the time below it. Screen readers
/// also get the day of the week. A photo without a date is named "Photo".
class PhotoTakenTitle extends StatelessWidget {
  /// Creates the title for a photo taken at [takenLocal].
  const PhotoTakenTitle(this.takenLocal, {super.key});

  /// The clock where the photo was taken, as the server sends it.
  final String takenLocal;

  @override
  Widget build(BuildContext context) {
    final clock = photoCaptureTime(takenLocal);
    final taken = clock == null ? null : DateTime.tryParse(clock);
    if (taken == null) {
      return StubeBarTitle(title: ViewerWords.of(context).photo);
    }
    final words = MaterialLocalizations.of(context);
    return StubeBarTitle(
      title: words.formatShortDate(taken),
      titleLabel: words.formatFullDate(taken),
      subtitle: words.formatTimeOfDay(
        TimeOfDay.fromDateTime(taken),
        alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
      ),
      whole: true,
    );
  }
}

/// The day and the clock where a photo was taken, in the language of the screen; null without one.
String? photoTakenWords(BuildContext context, String takenLocal) {
  final clock = photoCaptureTime(takenLocal);
  final at = clock == null ? null : DateTime.tryParse(clock);
  if (at == null) return null;
  final words = MaterialLocalizations.of(context);
  final time = words.formatTimeOfDay(
    TimeOfDay.fromDateTime(at),
    alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
  );
  return '${words.formatFullDate(at)} · $time';
}

/// Keeps the capture clock even when the viewer is in a different time zone.
String? photoCaptureTime(String takenLocal) {
  final clock = RegExp(r'^(\d{4}-\d{2}-\d{2})[ T](\d{1,2}):(\d{2})')
      .firstMatch(takenLocal);
  if (clock == null) return null;
  return "${clock[1]} ${clock[2]!.padLeft(2, '0')}:${clock[3]}";
}

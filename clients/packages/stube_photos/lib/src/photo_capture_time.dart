import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/viewer_words.dart';

/// Names an open photo by when it was taken: the date, with the time below it. Screen readers
/// also get the day of the week. A photo without a date is named "Photo", and one whose
/// capture date is not known by the day it is listed under, without a time.
class PhotoTakenTitle extends StatelessWidget {
  /// Creates the title for [photo].
  const PhotoTakenTitle(this.photo, {super.key});

  /// The photo, as a list of the server names it.
  final PhotosTimelineBucketItem photo;

  @override
  Widget build(BuildContext context) {
    final clock = photoCaptureTime(photo.takenLocal);
    final taken = clock == null ? null : DateTime.tryParse(clock);
    if (taken == null) {
      return StubeBarTitle(title: ViewerWords.of(context).photo);
    }
    final words = MaterialLocalizations.of(context);
    final day = words.formatShortDate(taken);
    final spokenDay = words.formatFullDate(taken);
    if (photo.noCaptureDate ?? false) {
      // As large as the day above a time, so it stays the same from photo to photo.
      return DefaultTextStyle.merge(
        style: Theme.of(context).textTheme.titleMedium,
        child: StubeBarTitle(title: day, titleLabel: spokenDay, whole: true),
      );
    }
    return StubeBarTitle(
      title: day,
      titleLabel: spokenDay,
      subtitle: words.formatTimeOfDay(
        TimeOfDay.fromDateTime(taken),
        alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
      ),
      whole: true,
    );
  }
}

/// The day and the clock where a photo was taken, in the language of the screen; null without one.
/// With [dayOnly] it is the day alone, for a photo whose capture date is not known.
String? photoTakenWords(
  BuildContext context,
  String takenLocal, {
  bool dayOnly = false,
}) {
  final clock = photoCaptureTime(takenLocal);
  final at = clock == null ? null : DateTime.tryParse(clock);
  if (at == null) return null;
  final words = MaterialLocalizations.of(context);
  if (dayOnly) return words.formatFullDate(at);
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

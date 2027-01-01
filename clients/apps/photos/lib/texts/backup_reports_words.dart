import '../counts.dart';

/// The words of "Phone backups", in one language: what each phone last reported.
abstract class BackupReportsWords {
  /// For the languages.
  const BackupReportsWords();

  /// While the reports are read.
  String get checking;

  /// The reports could not be read.
  String get notChecked;

  /// No phone has reported.
  String get none;

  /// How the first report comes about.
  String noneMeaning(String device);

  /// Reads the reports again.
  String get refresh;

  /// The [device] in the person's hand, before the end of its id.
  String thisDevice(String device);

  /// Any other device, before the end of its id.
  String get otherDevice;

  /// The last check of a device did not get to the end.
  String get stoppedEarly;

  /// No check of a device has got to the end.
  String get neverFinished;

  /// When a check last got to the end, and whether that is [overdue], a day ago or more.
  String lastChecked(String when, {required bool overdue});

  /// How many items are in which state.
  String counts({
    required int done,
    required int failed,
    required int queued,
    required int skipped,
    required int unreadShared,
  });

  /// What is counted, and where to do something about it.
  String get scope;
}

/// English.
class EnglishBackupReportsWords extends BackupReportsWords {
  /// Creates the words.
  const EnglishBackupReportsWords();

  @override
  String get checking => 'Checking phone backups';

  @override
  String get notChecked => 'Could not check phone backups';

  @override
  String get none => 'No phone reports yet';

  @override
  String noneMeaning(String device) =>
      'Open Backup in Stube Photos on your $device and choose Back up now.';

  @override
  String get refresh => 'Refresh';

  @override
  String thisDevice(String device) => 'This $device';

  @override
  String get otherDevice => 'Phone or tablet';

  @override
  String get stoppedEarly => 'The last check stopped early.';

  @override
  String get neverFinished => 'Not checked all the way through yet.';

  @override
  String lastChecked(String when, {required bool overdue}) =>
      '${overdue ? 'Not fully checked in 24 hours. ' : ''}Last checked $when.';

  @override
  String counts({
    required int done,
    required int failed,
    required int queued,
    required int skipped,
    required int unreadShared,
  }) =>
      '${done.english} backed up · ${failed.english} failed · ${queued.english} waiting · '
      '${skipped.english} skipped · ${unreadShared.english} unread in shared albums';

  @override
  String get scope =>
      'Counts only what backup includes and may read. To review missed '
      'items or retry, open Backup on that phone or tablet.';
}

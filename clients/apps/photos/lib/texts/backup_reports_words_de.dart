import '../counts.dart';
import 'backup_reports_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupReportsWords extends BackupReportsWords {
  /// Creates the words.
  const GermanBackupReportsWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  @override
  String get checking => 'Sicherungen der Geräte werden geprüft';

  @override
  String get notChecked =>
      'Die Sicherungen der Geräte konnten nicht geprüft werden';

  @override
  String get none => 'Noch keine Berichte von Geräten';

  @override
  String noneMeaning(String device) => formal
      ? 'Öffnen Sie in Stube Photos auf Ihrem ${_noun(device)} „Sicherung“ '
            'und tippen Sie auf „Jetzt sichern“.'
      : 'Öffne in Stube Photos auf deinem ${_noun(device)} „Sicherung“ und '
            'tippe auf „Jetzt sichern“.';

  @override
  String get refresh => 'Neu laden';

  @override
  String thisDevice(String device) => 'Dieses ${_noun(device)}';

  @override
  String get otherDevice => 'Gerät';

  @override
  String get stoppedEarly => 'Die letzte Prüfung endete vorzeitig.';

  @override
  String get neverFinished => 'Noch nie vollständig geprüft.';

  @override
  String lastChecked(String when, {required bool overdue}) =>
      '${overdue ? 'Seit 24 Stunden nicht vollständig geprüft. ' : ''}'
      'Zuletzt geprüft: $when.';

  @override
  String counts({
    required int done,
    required int failed,
    required int queued,
    required int skipped,
    required int unreadShared,
  }) =>
      '${done.german} gesichert · ${failed.german} fehlgeschlagen · '
      '${queued.german} ${queued == 1 ? 'wartet' : 'warten'} · '
      '${skipped.german} übersprungen · ${unreadShared.german} in geteilten Alben nicht lesbar';

  @override
  String get scope =>
      'Gezählt wird nur, was die Sicherung umfasst und lesen darf. Um '
      'fehlende Objekte anzusehen oder es noch einmal zu versuchen, '
      '${formal ? 'öffnen Sie' : 'öffne'} „Sicherung“ auf dem jeweiligen '
      'Gerät.';
}

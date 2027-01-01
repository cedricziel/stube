import '../backup/automatic_backup.dart' show ScheduleFailure;
import '../backup/backup_policy.dart' show CellularUse;
import '../counts.dart';
import 'backup_rules_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupRulesWords extends BackupRulesWords {
  /// Creates the words.
  const GermanBackupRulesWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  String _what(bool folders) => folders ? 'Ordner' : 'Alben';

  String _who(bool household, int people) => household
      ? _say('deinem Haushalt', 'Ihrem Haushalt')
      : people == 1
      ? '1 Person'
      : '$people Personen';

  @override
  String get cancel => 'Abbrechen';

  @override
  String get tryAgain => 'Noch einmal versuchen';

  @override
  String get savesTo => 'Wird gesichert in';

  @override
  String get unreadable => _say(
    'Deine Einstellungen der Sicherung konnten nicht gelesen werden.',
    'Ihre Einstellungen der Sicherung konnten nicht gelesen werden.',
  );

  @override
  String get network => 'Netzwerk';

  @override
  String cellular(CellularUse use) => switch (use) {
    CellularUse.never => 'Nur WLAN',
    CellularUse.photos => 'WLAN und mobile Daten für Fotos',
    CellularUse.photosAndVideos => 'WLAN und mobile Daten für Fotos und Videos',
  };

  @override
  String get whenToBackUp => 'Wann gesichert wird';

  @override
  String get onlyWhileCharging => 'Nur beim Laden';

  @override
  String get includeVideos => 'Videos mitsichern';

  @override
  String get videosStay => 'Schon gesicherte Videos bleiben bei Stube.';

  @override
  String onThisDevice(String device, {required bool folders}) =>
      '${_what(folders)} auf diesem ${_noun(device)}';

  @override
  String switchOneOn({required bool folders}) =>
      '${_say('Schalte', 'Schalten Sie')} mindestens '
      '${folders ? 'einen Ordner' : 'ein Album'} ein. Bis dahin bleibt die '
      'Sicherung, wie sie war.';

  @override
  String stillUses(String? name, {required bool folders}) {
    final what = name == null
        ? _say('deine letzte Auswahl', 'Ihre letzte Auswahl')
        : '„$name“';
    final another = folders ? 'einen anderen Ordner' : 'ein anderes Album';
    return 'Die Sicherung nimmt weiter $what, bis '
        '${_say('du $another einschaltest oder sie in den Einstellungen der Sicherung ausschaltest.', 'Sie $another einschalten oder sie in den Einstellungen der Sicherung ausschalten.')}';
  }

  @override
  String get mayStillFinish =>
      'Was schon gesendet wird, kann noch fertig werden.';

  @override
  String get switchNotSaved => notSaved;

  @override
  String get notSaved =>
      'Das konnte nicht gespeichert werden. '
      '${_say('Versuche', 'Versuchen Sie')} es noch einmal.';

  @override
  String get couldNotCheckFill =>
      'Stube konnte nicht prüfen, ob damit ein geteiltes Album gefüllt wird. '
      '${_say('Deine', 'Ihre')} Fotos und Videos werden vielleicht mit anderen '
      'geteilt.\nNeue Fotos in einem geteilten Album werden automatisch '
      'geteilt, mit ihrem Standort.';

  @override
  String willBeShared(
    String title, {
    required bool household,
    int people = 0,
  }) => 'Fotos in „$title“ werden mit ${_who(household, people)} geteilt.';

  @override
  String get newAreShared =>
      'Neue Fotos werden automatisch geteilt, mit ihrem Standort.';

  @override
  String get turnOn => 'Einschalten';

  @override
  String get couldNotCheckShared =>
      'Stube konnte nicht prüfen, ob diese Alben geteilt sind.';

  @override
  String isShared(String title, {required bool household, int people = 0}) =>
      '„$title“ ist mit ${_who(household, people)} geteilt.';

  @override
  String get newFromTheseAreShared =>
      'Neue Fotos aus diesen Alben werden automatisch geteilt, mit ihrem '
      'Standort.';

  @override
  String get allPhotos => 'Alle Fotos';

  @override
  String get allPhotosNote =>
      '${_say('Deine', 'Ihre')} Mediathek und alle geteilten Alben. iCloud '
      'behält von geteilten Alben eventuell kleinere Kopien, und sie können '
      'Fotos anderer enthalten.';

  @override
  String selected({required bool folders}) => 'Ausgewählte ${_what(folders)}';

  @override
  String reading({required bool folders}) =>
      '${_say('Deine', 'Ihre')} ${_what(folders)} werden gelesen …';

  @override
  String notListed({required bool folders}) =>
      '${_say('Deine', 'Ihre')} ${_what(folders)} konnten nicht aufgelistet '
      'werden.';

  @override
  String get sharedNotListed => _say(
    'Deine geteilten Alben konnten nicht aufgelistet werden.',
    'Ihre geteilten Alben konnten nicht aufgelistet werden.',
  );

  @override
  String get sharedHidden =>
      'Geteilte Alben werden nicht aufgelistet, solange Stube nur ausgewählte '
      'Fotos sieht.';

  @override
  String get sharedCopies =>
      'iCloud behält hier eventuell kleinere Kopien, und Alben können Fotos '
      'anderer enthalten.';

  @override
  String nothingToChoose(String device, {required bool folders}) =>
      'Auf diesem ${_noun(device)} gibt es '
      '${folders ? 'keine Ordner' : 'keine Alben'} mit Fotos.';

  @override
  String get mine => 'Meine Alben';

  @override
  String get sharedSegment => 'Geteilt';

  @override
  String get automaticSegment => 'Automatisch';

  @override
  String albumsSelected(int n) => switch (n) {
    0 => 'Keine Alben ausgewählt',
    1 => '1 Album ausgewählt',
    _ => '${n.german} Alben ausgewählt',
  };

  @override
  String get sharedAlbums => 'Geteilte Alben';

  @override
  String get automaticGroups => 'Automatische Gruppen';

  @override
  String get other => 'Sonstige';

  @override
  String items(int count, String figure) =>
      count == 1 ? '1 Objekt' : '$figure Objekte';

  @override
  String unreadFromCloud(int n) => '${n.german} nicht aus iCloud lesbar';

  @override
  String get sharedUnseen =>
      'Ein geteiltes Album, das Stube gerade nicht sieht';

  @override
  String sharedGone(String device) =>
      'Ein geteiltes Album, das nicht mehr auf diesem ${_noun(device)} ist';

  @override
  String albumGone(String device) =>
      'Ein Album, das nicht mehr auf diesem ${_noun(device)} ist';

  @override
  String get folderEmpty => 'Ein Ordner, in dem gerade keine Fotos sind';

  @override
  String get keepAutomatically => 'Automatisch weiter sichern';

  @override
  String deviceDecides(String device) =>
      '${_say('Dein', 'Ihr')} ${_noun(device)} entscheidet, wann; das kann '
      'Stunden dauern. Stube Photos muss dafür nicht offen sein.';

  @override
  String get savedForNextStart =>
      'Gespeichert. Es gilt ab dem nächsten Start von Stube Photos.';

  @override
  String stillStopping(int n) => n == 1
      ? 'Wird noch angehalten: 1 Objekt wird noch gesendet.'
      : 'Wird noch angehalten: ${n.german} Objekte werden noch gesendet.';

  @override
  String scheduleFailed(ScheduleFailure failure, String device) {
    final dein = '${_say('Dein', 'Ihr')} ${_noun(device)}';
    return switch (failure) {
      // A switch that the iPhone's general one holds off is greyed out on the app's page.
      ScheduleFailure.refreshDenied =>
        '${scheduleFailed(ScheduleFailure.refreshRestricted, device)} Ist der '
            'Schalter ausgegraut, ${_say('schalte', 'schalten Sie')} zuerst '
            'unter Einstellungen > Allgemein die Hintergrundaktualisierung ein.',
      ScheduleFailure.refreshRestricted =>
        'Die Hintergrundaktualisierung ist für Stube Photos ausgeschaltet, '
            'deshalb sichert ${_say('dein', 'Ihr')} ${_noun(device)} nur, '
            'während die App geöffnet ist.',
      ScheduleFailure.schedule =>
        '$dein konnte die automatische Sicherung nicht einplanen. '
            '${_say('Nutze', 'Nutzen Sie')} „Jetzt sichern“. Stube Photos '
            'versucht es beim nächsten Start wieder.',
      ScheduleFailure.cancel =>
        '$dein konnte eine geplante Sicherung nicht absagen. Stube Photos '
            'versucht es beim nächsten Start wieder.',
    };
  }

  @override
  String overdueSince(String day) =>
      'Die automatische Sicherung ist seit dem $day nicht fertig geworden.';

  @override
  String get openBackup => 'Sicherung öffnen';

  @override
  String lastTry(String reason) => 'Letzter Versuch: $reason';

  @override
  String goneSinceRestore(int n) => n == 1
      ? '1 Objekt ist seit der Wiederherstellung nicht mehr bei Stube.'
      : '${n.german} Objekte sind seit der Wiederherstellung nicht mehr bei Stube.';

  @override
  String albumHoldsUp({required bool saidRestore}) =>
      'Ein geteiltes Album hält die Prüfung '
      '${_say('deiner', 'Ihrer')} Fotos auf'
      '${saidRestore ? '' : ', nachdem Stube wiederhergestellt wurde'}.';

  @override
  String get stuckSwitch => 'Melden, wenn die Sicherung hängt';

  @override
  String get stuckSwitchNote =>
      'Eine Mitteilung, wenn Fotos einen Tag lang warten und nichts gesichert '
      'wurde. Fotos, die seit dem letzten Start von Stube Photos dazukamen, '
      'zählen noch nicht mit.';

  @override
  String get stuckNotAllowed =>
      'Mitteilungen sind für Stube Photos ausgeschaltet.';

  @override
  String get openNotificationSettings => 'Einstellungen öffnen';

  @override
  String get stuckChannel => 'Sicherung hängt';

  @override
  String get stuckTitle => 'Die Sicherung hängt';

  @override
  String get stuckBody =>
      'Seit einem Tag wurde nichts gesichert. ${_say('Öffne', 'Öffnen Sie')} '
      'Stube Photos, um nachzusehen.';
}

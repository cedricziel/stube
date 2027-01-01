import '../backup/backup_access.dart';
import '../backup/device_folder_name.dart' show DeviceFolderNameFault;
import '../backup/existing_device_folders.dart' show DeviceFoldersProblem;
import '../backup/library_source.dart' show LibraryAccess;
import '../counts.dart';
import 'backup_setup_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupSetupWords extends BackupSetupWords {
  /// Creates the words.
  const GermanBackupSetupWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  String get _tryAgain =>
      '${_say('Versuche', 'Versuchen Sie')} es noch einmal.';

  String get _yours => _say('Deine', 'Ihre');

  @override
  String get notNow => 'Nicht jetzt';

  @override
  String access(BackupAccess access, String device) {
    switch (access.media) {
      case LibraryAccess.notDetermined:
        return 'Die Sicherung darf ${_say('deine', 'Ihre')} Fotos und Videos '
            'noch nicht lesen.';
      case LibraryAccess.denied:
        return 'Der Zugriff auf Fotos und Videos ist aus. Deshalb können sie '
            'nicht gesichert werden.';
      case LibraryAccess.restricted:
        return 'Einschränkungen auf ${_say('deinem', 'Ihrem')} '
            '${_noun(device)} sperren den Zugriff auf Fotos und Videos. '
            'Deshalb können sie nicht gesichert werden.';
      case LibraryAccess.full:
      case LibraryAccess.limited:
        final items = switch (access.selectedCount) {
          null => 'nur die ausgewählten Fotos und Videos',
          1 => 'nur 1 ausgewähltes Foto oder Video',
          final n => 'nur ${n.german} ausgewählte Fotos und Videos',
        };
        final scope = access.selectedOnly
            ? 'Stube Photos darf $items lesen. '
                  '${_say('Erlaube', 'Erlauben Sie')} den Zugriff auf alle, '
                  'damit nichts fehlt.'
            : 'Stube Photos darf alle Fotos und Videos lesen.';
        return access.location
            ? '$scope Fotos behalten ihren Standort.'
            : '$scope Fotos warten, bis ${_say('du', 'Sie')} den Zugriff auf '
                  'ihren Standort ${_say('erlaubst', 'erlauben')}. Videos '
                  'warten nicht.';
    }
  }

  @override
  String get checkingAccess =>
      'Der Zugriff auf ${_say('deine', 'Ihre')} Fotos und Videos wird geprüft';

  @override
  String get accessUnchecked =>
      'Der Zugriff auf ${_say('deine', 'Ihre')} Fotos und Videos konnte nicht '
      'geprüft werden.';

  @override
  String get explanationTitle => _say(
    'Sichere deine Fotos und Videos',
    'Sichern Sie Ihre Fotos und Videos',
  );

  @override
  String explanation(String device) =>
      'Stube Photos liest ${_say('deine', 'Ihre')} Fotos und Videos, um sie '
      'bei Stube zu sichern, und ändert oder löscht sie nie. Gleich fragt '
      '${_say('dein', 'Ihr')} ${_noun(device)}, welche Stube Photos lesen darf.';

  @override
  String get allPhotos => 'Alle Fotos';

  @override
  String get allPhotosMeans =>
      'Alle ${_say('deine', 'Ihre')} Fotos und Videos können gesichert '
      'werden, auch neue.';

  @override
  String get selectedPhotos => 'Ausgewählte Fotos';

  @override
  String get selectedPhotosMeans =>
      'Gesichert werden nur die, die ${_say('du auswählst', 'Sie auswählen')}.';

  @override
  String get dontAllow => 'Nicht erlauben';

  @override
  String get dontAllowMeans =>
      'Es wird nichts gesichert. ${_say('Du kannst', 'Sie können')} den '
      'Zugriff später in den Einstellungen erlauben.';

  @override
  String get locationTitle => 'Aufnahmeort';

  @override
  String get locationExplanation =>
      'Android fragt vielleicht auch, ob Stube Photos sehen darf, wo Fotos '
      'aufgenommen wurden. Bitte ${_say('erlaube', 'erlauben Sie')} das: Sonst '
      'werden nur ${_say('deine', 'Ihre')} Videos gesichert, und '
      '${_say('deine', 'Ihre')} Fotos warten.';

  @override
  String get allow => 'Zugriff erlauben';

  @override
  String get asking => 'Wird gefragt …';

  @override
  String get settingsButton => 'Einstellungen öffnen';

  @override
  String settingsNotOpened(String device) =>
      'Die Einstellungen konnten nicht geöffnet werden. '
      '${_say('Versuche es noch einmal oder öffne sie auf deinem ${_noun(device)}. Prüfe dann erneut.', 'Versuchen Sie es noch einmal oder öffnen Sie sie auf Ihrem ${_noun(device)}. Prüfen Sie dann erneut.')}';

  @override
  String accessChanged({required bool beforeStart}) {
    final when = beforeStart
        ? 'bevor ${_say('deine', 'Ihre')} Sicherung begonnen hat'
        : 'während ${_say('du', 'Sie')} die Sicherung eingerichtet '
              '${_say('hast', 'haben')}';
    return 'Was Stube Photos lesen darf, hat sich geändert, $when. Bitte '
        '${_say('prüfe', 'prüfen Sie')} die Einstellungen noch einmal.';
  }

  @override
  String folderUnavailable(String name) =>
      '„$name“ kann gerade nicht fortgesetzt werden: Der Ordner hat sich '
      'geändert, ist geteilt oder konnte nicht geprüft werden. '
      '${_say('Deine Auswahl ist dafür gespeichert. Versuche', 'Ihre Auswahl ist dafür gespeichert. Versuchen Sie')} '
      'es noch einmal, wenn er wieder da ist.';

  @override
  String get folderGone =>
      'Der Ordner hat sich geändert oder kann nicht mehr fortgesetzt werden. '
      'Es wurde nichts eingerichtet. '
      '${_say('Wähle', 'Wählen Sie')} noch einmal.';

  @override
  String get savedChanged =>
      '$_yours gespeicherte Sicherung hat sich inzwischen geändert oder konnte '
      'nicht geprüft werden. Es wurde nichts gestartet. Bitte '
      '${_say('sieh', 'sehen Sie')} sie '
      '${_say('dir', 'sich')} noch einmal an.';

  @override
  String get savedGone =>
      '$_yours gespeicherte Sicherung ist nicht mehr da oder war schon fertig '
      'eingerichtet. Es wurde nichts gestartet.';

  @override
  String get lookAgain => 'Noch einmal nachsehen';

  @override
  String get leave => 'Verlassen';

  @override
  String notStarted(String name, {String? access}) => access == null
      ? '„$name“ ist mit den bestätigten Einstellungen eingerichtet, aber die '
            'erste Sicherung hat nicht begonnen. Es wird noch nichts '
            'gesichert.'
      : '„$name“ ist eingerichtet, aber der Zugriff auf '
            '${_say('deine', 'Ihre')} Mediathek hat sich vor der ersten '
            'Sicherung geändert. $access Es wird noch nichts gesichert.';

  @override
  String continuedNotStarted(String name) =>
      '„$name“ wird mit den bestätigten Einstellungen fortgesetzt, aber die '
      'Sicherung hat nicht begonnen. Es wird noch nichts gesichert.';

  @override
  String startingBackup({required bool first}) => first
      ? '$_yours erste Sicherung wird gestartet …'
      : '$_yours Sicherung wird gestartet …';

  @override
  String get starting => 'Wird gestartet …';

  @override
  String get startWithAccess => 'Mit diesem Zugriff sichern';

  @override
  String get leaveWithoutStarting => 'Verlassen, ohne zu starten';

  @override
  String get continueTitle => 'Diese Sicherung fortsetzen';

  @override
  String nameLabel(String device) => 'Name dieses ${_noun(device)}s';

  @override
  String savedIn({required bool continued}) => continued
      ? 'Neue Fotos und Videos werden in diesem Ordner bei Stube gesichert, '
            'neben dem, was schon da ist:'
      : '$_yours Fotos und Videos werden in diesem Ordner bei Stube '
            'gesichert:';

  @override
  String nameTaken(String name) =>
      'Den Ordner „$name“ gibt es bei Stube schon. '
      '${_say('Wähle', 'Wählen Sie')} einen anderen Namen.';

  @override
  String nameFault(DeviceFolderNameFault fault) => switch (fault) {
    DeviceFolderNameFault.empty => 'Ein Name fehlt.',
    DeviceFolderNameFault.edgeWhitespace =>
      'Ein Name darf nicht mit einem Leerzeichen beginnen oder enden.',
    DeviceFolderNameFault.tooLong =>
      'Ein Name darf höchstens 255 Byte lang sein.',
    DeviceFolderNameFault.dot => 'Ein Name darf nicht „.“ oder „..“ sein.',
    DeviceFolderNameFault.separator =>
      'Ein Name darf „/“ und „\\“ nicht enthalten.',
    DeviceFolderNameFault.control =>
      'Ein Name darf keine Steuerzeichen enthalten.',
  };

  @override
  String get whatToBackUp => 'Was gesichert wird';

  @override
  String get pickAnAlbum =>
      '${_say('Wähle', 'Wählen Sie')} mindestens ein Album aus.';

  @override
  String get from => 'Ab wann gesichert wird';

  @override
  String get allTime => 'Von Anfang an';

  @override
  String fromDay(String day, {required bool today}) =>
      today ? 'Ab heute ($day)' : 'Ab dem $day';

  @override
  String get noCountYet =>
      'Die Anzahl erscheint, sobald Stube Photos ${_say('deine', 'Ihre')} '
      'Mediathek lesen darf.';

  @override
  String get counting => 'Wird gezählt …';

  @override
  String get notCounted => 'Die Fotos und Videos konnten nicht gezählt werden.';

  @override
  String get countAgain => 'Noch einmal zählen';

  @override
  String covers(int n, String? day) => switch ((n, day)) {
    (0, null) => 'Noch nichts zu sichern.',
    (0, final day) => 'Ab dem $day noch nichts zu sichern.',
    (1, null) => '1 Foto oder Video insgesamt',
    (1, final day) => '1 Foto oder Video ab dem $day',
    (_, null) => '${n.german} Fotos und Videos insgesamt',
    (_, final day) => '${n.german} Fotos und Videos ab dem $day',
  };

  @override
  String get batteryAndVideos => 'Akku und Videos';

  @override
  String pauseToSavePower({required bool android}) =>
      android ? 'Im Energiesparmodus anhalten' : 'Im Stromsparmodus anhalten';

  @override
  String get automatic => 'Automatische Sicherung';

  @override
  String deviceDecides(String device, {bool? wifiOnly}) {
    final networks = switch (wifiOnly) {
      null => '',
      true => ' Nur im WLAN.',
      false => ' In den oben gewählten Netzwerken.',
    };
    return '${_say('Dein', 'Ihr')} ${_noun(device)} entscheidet, wann; das '
        'kann Stunden dauern.$networks';
  }

  @override
  String get notSetUp =>
      'Die Sicherung konnte nicht eingerichtet werden. '
      '${_say('Prüfe die Angaben und versuche', 'Prüfen Sie die Angaben und versuchen Sie')} '
      'es noch einmal.';

  @override
  String get chooseAnother => 'Andere Sicherung wählen';

  @override
  String get lookingForEarlier => 'Frühere Sicherungen werden gesucht';

  @override
  String asNew(String device) => 'Dieses ${_noun(device)} neu einrichten';

  @override
  String earlierUnknown(DeviceFoldersProblem problem, String device) {
    final orNew = _say(
      'Versuche es noch einmal oder richte dieses ${_noun(device)} neu ein.',
      'Versuchen Sie es noch einmal oder richten Sie dieses ${_noun(device)} '
          'neu ein.',
    );
    return switch (problem) {
      DeviceFoldersProblem.unavailable =>
        'Frühere Sicherungen konnten nicht gesucht werden: Stube war nicht '
            'erreichbar. $orNew',
      DeviceFoldersProblem.shared =>
        '${_say('Dein', 'Ihr')} Ordner „Photos“ ist geteilt. Deshalb können '
            'frühere Sicherungen darin nicht fortgesetzt werden. '
            '${_say('Ändere die Freigabe und versuche es noch einmal, oder richte dieses ${_noun(device)} neu ein.', 'Ändern Sie die Freigabe und versuchen Sie es noch einmal, oder richten Sie dieses ${_noun(device)} neu ein.')}',
      DeviceFoldersProblem.sessionChanged =>
        '${_say('Dein', 'Ihr')} Konto hat sich geändert, während frühere '
            'Sicherungen gesucht wurden. $_tryAgain',
      DeviceFoldersProblem.changed =>
        'Ein Ordner hat sich geändert, während er geprüft wurde. $orNew',
      DeviceFoldersProblem.unverified =>
        'Frühere Sicherungen konnten nicht geprüft werden. $orNew',
    };
  }

  @override
  String get noEarlier =>
      'In ${_say('deinem', 'Ihrem')} Ordner „Photos“ wurde keine frühere '
      'Sicherung gefunden.';

  @override
  String withheld(int n, {required bool alone}) {
    final where = alone ? ' in ${_say('deinem', 'Ihrem')} Ordner „Photos“' : '';
    return n == 1
        ? '1 anderer Ordner$where kann nicht fortgesetzt werden: Er ist '
              'geteilt oder konnte nicht geprüft werden.'
        : '${n.german} andere Ordner$where können nicht fortgesetzt werden: Sie sind '
              'geteilt oder konnten nicht geprüft werden.';
  }

  @override
  String get continueEarlier => 'Eine frühere Sicherung fortsetzen?';

  @override
  String earlierFolders(String device) {
    final noun = _noun(device);
    return 'Diese Ordner in ${_say('deinem', 'Ihrem')} Ordner „Photos“ könnten '
        'frühere Sicherungen sein, von diesem $noun oder einem anderen. Ist '
        'eine davon von diesem $noun, '
        '${_say('kannst du', 'können Sie')} sie fortsetzen. Es ist nichts '
        'vorausgewählt.';
  }

  @override
  String continueBackupOf(String name) => 'Sicherung von $name fortsetzen';

  @override
  String get lookingForSaved => '$_yours gespeicherte Sicherung wird gesucht';

  @override
  String savedProblem(SavedSetupProblem problem) => switch (problem) {
    SavedSetupProblem.unreadable =>
      '$_yours gespeicherte Sicherung konnte nicht gelesen werden. Es wurde '
          'nichts geändert. $_tryAgain',
    SavedSetupProblem.accountChanged =>
      '${_say('Dein', 'Ihr')} Konto hat sich geändert, während '
          '${_say('deine', 'Ihre')} gespeicherte Sicherung geprüft wurde. '
          '$_tryAgain',
    SavedSetupProblem.householdUnknown =>
      '$_yours gespeicherte Sicherung konnte nicht geprüft werden: '
          '${_say('Dein', 'Ihr')} Haushalt ließ sich nicht feststellen. '
          '$_tryAgain',
    SavedSetupProblem.otherHousehold =>
      '$_yours gespeicherte Sicherung gehört zu einem anderen Haushalt als '
          'dem, in dem ${_say('du gerade bist', 'Sie gerade sind')}. Deshalb '
          'kann sie hier nicht fortgesetzt werden.',
    SavedSetupProblem.changed =>
      '$_yours gespeicherte Sicherung hat sich geändert, während sie geprüft '
          'wurde. Es wurde nichts bestätigt. $_tryAgain',
  };

  @override
  String get finishTitle => 'Diese Sicherung weiter einrichten?';

  @override
  String get finishMeaning => _say(
    'Du wolltest eine frühere Sicherung fortsetzen und bist damit nicht '
        'fertig geworden. Es läuft nichts, bis du sie noch einmal bestätigst. '
        'Deine Auswahl wurde so gespeichert:',
    'Sie wollten eine frühere Sicherung fortsetzen und sind damit nicht '
        'fertig geworden. Es läuft nichts, bis Sie sie noch einmal '
        'bestätigen. Ihre Auswahl wurde so gespeichert:',
  );

  @override
  String get folder => 'Ordner';

  @override
  String get checking => 'Wird geprüft …';

  @override
  String savedSwitch(String name, {required bool on}) =>
      '$name: ${on ? 'ja' : 'nein'}';

  @override
  String savedVideos({required bool included}) =>
      'Videos: ${included ? 'werden mitgesichert' : 'werden ausgelassen'}';

  @override
  String savedFrom(String? day) =>
      'Gesichert wird: ${day == null ? 'von Anfang an' : 'ab dem $day'}';

  @override
  String backUpTo(String name) => 'In „$name“ sichern?';

  @override
  String get consent =>
      '$_yours frühere Sicherung wird mit den gespeicherten Einstellungen '
      'fortgesetzt. Es beginnt nichts, bevor ${_say('du', 'Sie')} auf den '
      'Knopf ${_say('drückst', 'drücken')}.';

  @override
  String get consentFailed =>
      '$_yours Sicherung konnte nicht eingerichtet werden. Es wird noch nichts '
      'gesichert. $_tryAgain';
}

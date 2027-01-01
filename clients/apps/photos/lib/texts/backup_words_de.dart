import '../counts.dart';
import '../photos_backup_status.dart';
import 'backup_headline_words.dart';
import 'backup_headline_words_de.dart';
import 'backup_list_words.dart';
import 'backup_list_words_de.dart';
import 'backup_page_words.dart';
import 'backup_page_words_de.dart';
import 'backup_reports_words.dart';
import 'backup_reports_words_de.dart';
import 'backup_rules_words.dart';
import 'backup_rules_words_de.dart';
import 'backup_setup_words.dart';
import 'backup_setup_words_de.dart';
import 'backup_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupWords extends BackupWords {
  /// Creates the words.
  const GermanBackupWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  @override
  BackupHeadlineWords get headline => GermanBackupHeadlineWords(formal: formal);

  @override
  BackupListWords get lists => GermanBackupListWords(formal: formal);

  @override
  BackupPageWords get page => GermanBackupPageWords(formal: formal);

  @override
  BackupRulesWords get rules => GermanBackupRulesWords(formal: formal);

  @override
  BackupReportsWords get reports => GermanBackupReportsWords(formal: formal);

  @override
  BackupSetupWords get setup => GermanBackupSetupWords(formal: formal);

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _again => _say(
    'Tippe dann auf „Jetzt sichern“.',
    'Tippen Sie dann auf „Jetzt sichern“.',
  );

  @override
  String get cardLooking =>
      _say('Deine Fotos werden durchgesehen', 'Ihre Fotos werden durchgesehen');

  @override
  String get cardFinishing => 'Wird abgeschlossen';

  @override
  String cardLeft(int count) => 'Noch ${count.german}';

  @override
  String itemName(BackupItemKind kind, DateTime day) {
    final name = switch (kind) {
      BackupItemKind.photo => 'Foto',
      BackupItemKind.video => 'Video',
      BackupItemKind.livePhoto => 'Live Photo',
      BackupItemKind.other => 'Andere Version',
    };
    String two(int n) => n.toString().padLeft(2, '0');
    return '$name, ${two(day.day)}.${two(day.month)}.${day.year}';
  }

  @override
  String errorCode(String code) => 'Fehlercode: $code';

  // As the subject of a sentence.
  String _start(BackupItemPart part) => switch (part) {
    BackupItemPart.photo => 'Dieses Foto',
    BackupItemPart.video => 'Dieses Video',
    BackupItemPart.livePhoto => 'Dieses Live Photo',
    BackupItemPart.stillHalf => 'Das Foto',
    BackupItemPart.videoHalf => 'Der Videoteil',
    BackupItemPart.otherHalf => 'Die andere Version',
  };

  // As the object of one.
  String _it(BackupItemPart part) => switch (part) {
    BackupItemPart.videoHalf => 'den Videoteil',
    _ => _start(part).replaceFirst('D', 'd'),
  };

  @override
  String failure(
    String? code, {
    required BackupItemPart part,
    required String device,
    required bool android,
  }) {
    final noun = device.startsWith('i') ? device : 'Gerät';
    final dein = _say('Dein $noun', 'Ihr $noun');
    final open = android
        ? _say(
            'Prüfe, ob es sich auf deinem Gerät öffnen lässt, und versuche '
                'es dann erneut.',
            'Prüfen Sie, ob es sich auf Ihrem Gerät öffnen lässt, und '
                'versuchen Sie es dann erneut.',
          )
        : _say(
            'Öffne es einmal in Fotos und versuche es dann erneut.',
            'Öffnen Sie es einmal in Fotos und versuchen Sie es dann erneut.',
          );
    return switch (code) {
      'read-failed' => '$dein konnte ${_it(part)} nicht lesen. $open',
      'source-changed' => '${_start(part)} wurde während des Sendens geändert.',
      'digest-mismatch' =>
        '${_start(part)} kam beschädigt an, deshalb hat Stube nichts davon '
            'behalten.',
      'claim-lost' => 'Stube konnte ${_it(part)} nicht fertig speichern.',
      _ => '${_start(part)} konnte nicht gesichert werden.',
    };
  }

  @override
  String restOnStube(BackupItemPart rest) => '${_start(rest)} ist bei Stube.';

  @override
  String restTooLarge(BackupItemPart rest) => '${_start(rest)} ist zu groß.';

  @override
  String? hold(
    PhotosBackupHold hold, {
    required String device,
    required bool android,
    required bool automatic,
    required bool press,
    required bool short,
  }) {
    // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
    final noun = device.startsWith('i') ? device : 'Gerät';
    final dein = _say('Dein $noun', 'Ihr $noun');
    final cloud = android ? '' : ' oder aus iCloud';
    final ofNoun = noun == 'Gerät' ? 'Geräts' : '${noun}s';
    if (short) {
      final label = switch (hold) {
        PhotosBackupHold.serverBusy => 'Wartet auf Stube',
        PhotosBackupHold.serverStillBusy => 'Stube ist ausgelastet',
        PhotosBackupHold.systemFull => 'Kommt mit der nächsten Sicherung',
        PhotosBackupHold.waitingForSpace =>
          'Nicht genug freier Speicher auf diesem $noun',
        PhotosBackupHold.waitingForOriginal =>
          'Einige Objekte konnten nicht gelesen werden',
        PhotosBackupHold.waitingForLocation => _say(
          'Wartet, bis du den Zugriff auf den Standort erlaubst',
          'Wartet, bis Sie den Zugriff auf den Standort erlauben',
        ),
        PhotosBackupHold.folderShared => 'Der Sicherungsordner ist freigegeben',
        PhotosBackupHold.signInRefused =>
          'Der Server hat die Anmeldung dieses $ofNoun nicht angenommen',
        PhotosBackupHold.folderUnverified =>
          'Der Sicherungsordner konnte nicht geprüft werden',
        PhotosBackupHold.folderNameTaken =>
          'Der Name des Sicherungsordners ist vergeben',
        _ => null,
      };
      if (label != null) return label;
    }
    if (automatic) {
      final next = switch (hold) {
        PhotosBackupHold.notStarted =>
          'Kommt mit der nächsten automatischen Sicherung',
        PhotosBackupHold.stillWaiting =>
          'Wartet noch. Die nächste automatische Sicherung versucht es wieder.',
        PhotosBackupHold.serverStillBusy =>
          'Stube ist ausgelastet, deshalb sind einige Objekte noch nicht '
              'gesichert. Die nächste automatische Sicherung versucht es wieder.',
        PhotosBackupHold.waitingForOriginal =>
          'Einige Objekte konnten nicht von diesem $noun$cloud gelesen werden '
              'und sind noch nicht gesichert. Die nächste automatische Sicherung '
              'versucht es wieder.',
        _ => null,
      };
      if (next != null) return next;
    }
    if (!press) {
      final said = switch (hold) {
        PhotosBackupHold.serverStillBusy =>
          'Stube ist ausgelastet, deshalb sind einige Objekte noch nicht '
              'gesichert.',
        PhotosBackupHold.notStarted => 'Noch nicht gesichert',
        PhotosBackupHold.stillWaiting => 'Wartet noch',
        PhotosBackupHold.waitingForSpace =>
          'Angehalten: $dein ist zu voll, um das nächste Objekt zu senden. '
              '${_say('Gib Speicher frei.', 'Geben Sie Speicher frei.')}',
        PhotosBackupHold.waitingForOriginal =>
          'Einige Objekte konnten nicht von diesem $noun$cloud gelesen werden '
              'und sind noch nicht gesichert.',
        PhotosBackupHold.waitingForLocation => _say(
          'Deine Fotos warten, bis du den Zugriff auf ihren Standort erlaubst: '
              'Öffne die Einstellungen und erlaube Stube Photos, deine Fotos '
              'und ihren Standort zu verwenden.',
          'Ihre Fotos warten, bis Sie den Zugriff auf ihren Standort erlauben: '
              'Öffnen Sie die Einstellungen und erlauben Sie Stube Photos, Ihre '
              'Fotos und ihren Standort zu verwenden.',
        ),
        PhotosBackupHold.unreadableOriginal =>
          'Konnte nicht von diesem $noun$cloud gelesen werden. '
              '${android ? _say('Prüfe, ob es sich auf deinem Gerät öffnen lässt.', 'Prüfen Sie, ob es sich auf Ihrem Gerät öffnen lässt.') : _say('Öffne es einmal in Fotos.', 'Öffnen Sie es einmal in Fotos.')}',
        PhotosBackupHold.originalOffline =>
          'Es muss aus iCloud geladen werden, und es gab keine Verbindung. '
              '${_say('Verbinde dich mit dem WLAN.', 'Verbinden Sie sich mit dem WLAN.')}',
        PhotosBackupHold.originalPhoneFull =>
          '$dein ist zu voll, um es vorzubereiten. '
              '${_say('Gib Speicher frei.', 'Geben Sie Speicher frei.')}',
        PhotosBackupHold.originalCloud =>
          'iCloud hat es nicht geliefert. '
              '${_say('Öffne es in Fotos und warte, bis es geladen ist.', 'Öffnen Sie es in Fotos und warten Sie, bis es geladen ist.')}',
        PhotosBackupHold.originalEdit =>
          'Die bearbeitete Version konnte nicht gelesen werden. '
              '${_say('Prüfe deine Internetverbindung oder öffne es in Fotos und warte, bis es geladen ist.', 'Prüfen Sie Ihre Internetverbindung oder öffnen Sie es in Fotos und warten Sie, bis es geladen ist.')}',
        _ => null,
      };
      if (said != null) return said;
    }
    return switch (hold) {
      PhotosBackupHold.roaming => 'Angehalten: $dein ist im Roaming',
      PhotosBackupHold.batterySaver =>
        android
            ? 'Angehalten: Der Energiesparmodus ist an'
            : 'Angehalten: Der Stromsparmodus ist an',
      PhotosBackupHold.waitingForWifi => 'Wartet auf WLAN',
      PhotosBackupHold.offline => 'Wartet auf eine Verbindung',
      PhotosBackupHold.waitingForCharger => 'Wartet auf das Ladegerät',
      PhotosBackupHold.serverBusy =>
        'Wartet: Stube ist ausgelastet, es wird erneut versucht',
      PhotosBackupHold.serverStillBusy =>
        'Stube ist ausgelastet, deshalb sind einige Objekte noch nicht '
            'gesichert. ${_say('Tippe', 'Tippen Sie')} auf „Jetzt sichern“, um '
            'es später noch einmal zu versuchen.',
      PhotosBackupHold.serverUnreachable => 'Wartet auf Stube',
      PhotosBackupHold.notStarted => _say(
        'Tippe auf „Jetzt sichern“, um weiterzumachen',
        'Tippen Sie auf „Jetzt sichern“, um weiterzumachen',
      ),
      PhotosBackupHold.stillWaiting =>
        'Wartet noch. „Jetzt sichern“ macht weiter.',
      PhotosBackupHold.queued => 'Wartet, bis es an der Reihe ist',
      PhotosBackupHold.systemFull =>
        'Weitere Objekte kommen mit der nächsten Sicherung',
      PhotosBackupHold.retrying =>
        'Es gab ein Problem, es wird erneut versucht',
      PhotosBackupHold.tooLarge => 'Zu groß für Stube',
      PhotosBackupHold.leftOut => 'Von der Sicherung ausgelassen',
      PhotosBackupHold.storageFull || PhotosBackupHold.storageFullInstance =>
        'Angehalten: Der Speicher von Stube ist voll',
      PhotosBackupHold.storageFullAccount => _say(
        'Angehalten: Dein Speicher in Stube ist voll',
        'Angehalten: Ihr Speicher in Stube ist voll',
      ),
      PhotosBackupHold.storageFullHousehold => _say(
        'Angehalten: Der Speicher eures Haushalts in Stube ist voll',
        'Angehalten: Der Speicher Ihres Haushalts in Stube ist voll',
      ),
      PhotosBackupHold.waitingForSpace =>
        'Angehalten: $dein ist zu voll, um das nächste Objekt zu senden. '
            '${_say('Gib Speicher frei und tippe dann', 'Geben Sie Speicher frei und tippen Sie dann')} '
            'auf „Jetzt sichern“.',
      PhotosBackupHold.waitingForOriginal =>
        'Einige Objekte konnten nicht von diesem $noun$cloud gelesen werden und '
            'sind noch nicht gesichert. ${_say('Tippe', 'Tippen Sie')} auf '
            '„Jetzt sichern“, um es noch einmal zu versuchen.',
      PhotosBackupHold.waitingForLocation => _say(
        'Deine Fotos warten, bis du den Zugriff auf ihren Standort erlaubst: '
            'Öffne die Einstellungen und erlaube Stube Photos, deine Fotos und '
            'ihren Standort zu verwenden. Tippe dann auf „Jetzt sichern“.',
        'Ihre Fotos warten, bis Sie den Zugriff auf ihren Standort erlauben: '
            'Öffnen Sie die Einstellungen und erlauben Sie Stube Photos, Ihre '
            'Fotos und ihren Standort zu verwenden. Tippen Sie dann auf „Jetzt '
            'sichern“.',
      ),
      PhotosBackupHold.unreadableOriginal =>
        'Konnte nicht von diesem $noun$cloud gelesen werden. '
            '${android ? _say('Prüfe, ob es sich auf deinem Gerät öffnen lässt.', 'Prüfen Sie, ob es sich auf Ihrem Gerät öffnen lässt.') : _say('Öffne es einmal in Fotos.', 'Öffnen Sie es einmal in Fotos.')} '
            '$_again',
      PhotosBackupHold.originalOffline =>
        'Es muss aus iCloud geladen werden, und es gab keine Verbindung. '
            '${_say('Verbinde dich mit dem WLAN und tippe dann', 'Verbinden Sie sich mit dem WLAN und tippen Sie dann')} '
            'auf „Jetzt sichern“.',
      PhotosBackupHold.originalPhoneFull =>
        '$dein ist zu voll, um es vorzubereiten. '
            '${_say('Gib Speicher frei und tippe dann', 'Geben Sie Speicher frei und tippen Sie dann')} '
            'auf „Jetzt sichern“.',
      PhotosBackupHold.originalCloud =>
        'iCloud hat es nicht geliefert. '
            '${_say('Öffne es in Fotos und warte, bis es geladen ist.', 'Öffnen Sie es in Fotos und warten Sie, bis es geladen ist.')} '
            '$_again',
      PhotosBackupHold.originalEdit =>
        'Die bearbeitete Version konnte nicht gelesen werden. '
            '${_say('Prüfe deine Internetverbindung oder öffne es in Fotos und warte, bis es geladen ist.', 'Prüfen Sie Ihre Internetverbindung oder öffnen Sie es in Fotos und warten Sie, bis es geladen ist.')} '
            '$_again',
      PhotosBackupHold.unreadableShared =>
        'Konnte nicht aus iCloud gelesen werden',
      PhotosBackupHold.signInRequired => _say(
        'Melde dich an, um die Sicherung fortzusetzen',
        'Melden Sie sich an, um die Sicherung fortzusetzen',
      ),
      PhotosBackupHold.signInRefused =>
        'Der Server hat die Anmeldung dieses $ofNoun '
            'nicht angenommen. Es geht nichts verloren, und die nächste '
            'Sicherung versucht es noch einmal. Wenn das öfter passiert, '
            '${_say('bitte die Person, die euren', 'bitten Sie die Person, die Ihren')} '
            'Server betreibt, Datum und Uhrzeit des Servers zu prüfen. Stimmen '
            'beide, ${_say('melde dich', 'melden Sie sich')} ab und wieder an.',
      PhotosBackupHold.accessRequired => _say(
        'Erlaube den Zugriff auf deine Fotos, um die Sicherung fortzusetzen',
        'Erlauben Sie den Zugriff auf Ihre Fotos, um die Sicherung fortzusetzen',
      ),
      PhotosBackupHold.folderMissing => 'Der Sicherungsordner wurde gelöscht',
      PhotosBackupHold.folderShared =>
        'Angehalten: Der Sicherungsordner oder ein Ordner darüber ist '
            'freigegeben. ${_say('Entferne', 'Entfernen Sie')} die Freigabe in '
            'Dateien, um fortzufahren. Bis dahin wird nichts gesendet.',
      PhotosBackupHold.folderUnverified =>
        'Angehalten: Stube Photos konnte nicht prüfen, ob der Sicherungsordner '
            'freigegeben ist, deshalb wird nichts gesendet. Beim nächsten Lauf '
            'wird erneut geprüft. ${_say('Bleibt es so, prüfe den Zugriff dieses Kontos in Dateien.', 'Bleibt es so, prüfen Sie den Zugriff dieses Kontos in Dateien.')}',
      PhotosBackupHold.folderNameTaken =>
        'Angehalten: Ein Ordner mit dem Sicherungsnamen dieses $ofNoun '
            'existiert bereits, und Stube Photos verwendet keinen Ordner, den es '
            'nicht angelegt hat. ${_say('Benenne ihn in Dateien um oder verschiebe ihn und versuche es dann erneut.', 'Benennen Sie ihn in Dateien um oder verschieben Sie ihn und versuchen Sie es dann erneut.')}',
    };
  }
}

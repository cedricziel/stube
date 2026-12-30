import 'backup_page_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupPageWords extends BackupPageWords {
  /// Creates the words.
  const GermanBackupPageWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  String get _then => _say(
    'Tippe dann auf „Jetzt sichern“.',
    'Tippen Sie dann auf „Jetzt sichern“.',
  );

  String get _tap => _say(
    'Tippe auf „Jetzt sichern“, um weiterzumachen.',
    'Tippen Sie auf „Jetzt sichern“, um weiterzumachen.',
  );

  String get _leave =>
      _say('wenn du Stube Photos verlässt', 'wenn Sie Stube Photos verlassen');

  @override
  String anotherRunning(String device) =>
      'Auf diesem ${_noun(device)} läuft schon eine Sicherung. '
      '${_say('Tippe', 'Tippen Sie')} auf „Jetzt sichern“, sobald sie fertig '
      'ist.';

  @override
  String get stoppedByError =>
      'Die Sicherung wurde wegen eines Fehlers abgebrochen. '
      '${_say('Tippe', 'Tippen Sie')} auf „Jetzt sichern“, um es noch einmal '
      'zu versuchen.';

  @override
  String to(String server) => 'nach $server';

  @override
  String get onWifi => 'im WLAN';

  @override
  String get onMobileData => 'über mobile Daten';

  @override
  String get charging => 'wird geladen';

  @override
  String get settingsNotOpened =>
      'Die Einstellungen ließen sich nicht öffnen. ${_say('Öffne sie, erlaube Stube Photos den Zugriff auf deine Fotos und tippe dann auf „Jetzt sichern“.', 'Öffnen Sie sie, erlauben Sie Stube Photos den Zugriff auf Ihre Fotos und tippen Sie dann auf „Jetzt sichern“.')}';

  @override
  String get setUpTitle => 'Sicherung einrichten';

  @override
  String get settingsTitle => 'Einstellungen der Sicherung';

  @override
  String get phoneBackups => 'Sicherungen der Geräte';

  @override
  String lookingFor(String device) =>
      'Sicherung dieses ${device.startsWith('i') ? '${device}s' : 'Geräts'} '
      'wird gesucht';

  @override
  String notSetUp(String device) =>
      'Auf diesem ${_noun(device)} ist keine Sicherung eingerichtet';

  @override
  String nothingYet(String device) =>
      'Von diesem ${_noun(device)} wird noch nichts in dieses Konto gesichert.';

  @override
  String nothingFrom(String device) =>
      'Von diesem ${_noun(device)} wird nichts in dieses Konto gesichert.';

  @override
  String get finishSetup => 'Einrichtung abschließen';

  @override
  String get setUp => 'Sicherung einrichten';

  @override
  String get checkAgain => 'Erneut prüfen';

  @override
  String unresolved(BackupUnresolved reason, String device) {
    final noun = _noun(device);
    return switch (reason) {
      BackupUnresolved.severalDevices =>
        'Stube Photos konnte dieses $noun nicht erkennen und zeigt deshalb '
            'nichts an.',
      BackupUnresolved.otherAccount =>
        'Der Verlauf der Sicherung auf diesem $noun gehört zu einem anderen '
            'Konto.',
      BackupUnresolved.unreadable =>
        'Der Verlauf der Sicherung auf diesem $noun konnte nicht gelesen '
            'werden.',
      BackupUnresolved.unavailable =>
        'Diese Version von Stube Photos kann den Verlauf der Sicherung auf '
            'diesem $noun nicht öffnen.',
    };
  }

  @override
  String leaving(
    String device, {
    required bool android,
    required bool endsWhenLeft,
    required bool automaticOn,
  }) {
    final noun = _noun(device);
    final dein = _say('dein $noun', 'Ihr $noun');
    final sends = _say(
      '„Jetzt sichern“ sendet sie sofort',
      '„Jetzt sichern“ sendet sie sofort',
    );
    const byThemselves = 'Neue Fotos werden von selbst gesichert.';
    final started = _say(
      'Eine Sicherung, die du startest,',
      'Eine Sicherung, die Sie starten,',
    );
    final again = 'Schon Gesendetes wird nicht noch einmal gesendet.';
    final switcher = 'Wird die App im App-Umschalter geschlossen, endet sie';
    const recents = 'Wird sie aus der App-Übersicht geschlossen, endet sie';
    return switch ((android, automaticOn, endsWhenLeft)) {
      (true, true, true) =>
        '$byThemselves $sends, aber $dein bricht das ab, $_leave.',
      (true, true, false) =>
        '$byThemselves $sends und läuft weiter, $_leave. $recents.',
      (true, false, true) =>
        '${_say('Dein', 'Ihr')} $noun lässt eine Sicherung ohne Stube Photos '
            'nicht weiterlaufen. ${_say('Lass', 'Lassen Sie')} die App offen, '
            'bis sie fertig ist. Bricht sie ab, macht „Jetzt sichern“ weiter. '
            '$again',
      (true, false, false) =>
        '$started läuft weiter, $_leave, und zeigt eine Benachrichtigung, wenn '
            '${_say('du das erlaubst', 'Sie das erlauben')}. $recents; „Jetzt '
            'sichern“ macht weiter. $again',
      (false, true, true) =>
        '$byThemselves $sends, bis ${_say('du Stube Photos verlässt', 'Sie Stube Photos verlassen')} '
            'oder sich der Bildschirm sperrt.',
      (false, true, false) =>
        '$byThemselves $sends und läuft weiter, $_leave. ${_say('Dein', 'Ihr')} '
            '$noun zeigt, wie weit sie ist. $switcher.',
      (false, false, true) =>
        '$started bricht ab, $_leave oder sich der Bildschirm sperrt. '
            '${_say('Öffne die Sicherung und tippe', 'Öffnen Sie die Sicherung und tippen Sie')} '
            'auf „Jetzt sichern“, um weiterzumachen. $again',
      (false, false, false) =>
        '$started läuft weiter, $_leave. ${_say('Dein', 'Ihr')} $noun zeigt, '
            'wie weit sie ist. $switcher; „Jetzt sichern“ macht weiter. $again',
    };
  }

  @override
  String stoppedByLeaving({required bool automatic}) =>
      'Die Sicherung wurde abgebrochen, als '
      '${_say('du Stube Photos verlassen hast', 'Sie Stube Photos verlassen haben')}. '
      '${automatic ? 'Der Rest wird von selbst gesichert; „Jetzt sichern“ macht sofort weiter.' : _tap}';

  @override
  String stoppedByChoice({required bool automatic}) =>
      'Die Sicherung wurde abgebrochen, weil sich geändert hat, was gesichert '
      'wird. '
      '${automatic ? 'Der Rest wird von selbst gesichert; „Jetzt sichern“ macht sofort weiter.' : _tap}';

  @override
  String notStarted(BackupNotStarted why, String device) {
    final noun = _noun(device);
    const nothing = 'deshalb wurde nichts gesichert.';
    final later = _say(
      'Versuche es später noch einmal.',
      'Versuchen Sie es später noch einmal.',
    );
    final reopen = _say(
      'Schließe diese Seite und öffne die Sicherung noch einmal.',
      'Schließen Sie diese Seite und öffnen Sie die Sicherung noch einmal.',
    );
    return switch (why) {
      BackupNotStarted.accessOff =>
        'Stube Photos kann ${_say('deine', 'Ihre')} Fotos gerade nicht lesen, '
            '$nothing ${_say('Erlaube den Zugriff in den Einstellungen.', 'Erlauben Sie den Zugriff in den Einstellungen.')} '
            '$_then',
      BackupNotStarted.setupIncomplete =>
        'Die Sicherung wurde auf diesem $noun nicht vollständig eingerichtet, '
            '$nothing ${_say('Richte sie von hier aus noch einmal ein.', 'Richten Sie sie von hier aus noch einmal ein.')}',
      BackupNotStarted.household =>
        '${_say('Dein', 'Ihr')} Haushalt hat sich geändert oder ließ sich '
            'nicht prüfen, $nothing $later',
      BackupNotStarted.off =>
        'Die Sicherung ist aus, $nothing '
            '${_say('Schalte', 'Schalten Sie')} sie in den Einstellungen der '
            'Sicherung ein.',
      BackupNotStarted.signInChanged =>
        '${_say('Deine', 'Ihre')} Anmeldung hat sich geändert, $nothing '
            '$reopen',
      BackupNotStarted.leftApp =>
        'Die Sicherung wurde abgebrochen, als '
            '${_say('du Stube Photos verlassen hast', 'Sie Stube Photos verlassen haben')}, '
            '$nothing $_tap',
      BackupNotStarted.device =>
        'Die Sicherung konnte auf diesem $noun nicht starten, $nothing $later',
      BackupNotStarted.other =>
        'Die Sicherung konnte nicht starten, $nothing '
            '${_say('Versuche', 'Versuchen Sie')} es noch einmal.',
      BackupNotStarted.unknown =>
        'Die Sicherung konnte nicht starten. '
            '${_say('Versuche', 'Versuchen Sie')} es noch einmal.',
    };
  }

  @override
  String get backingUp => 'Wird gesichert …';

  @override
  String get backUpNow => 'Jetzt sichern';

  @override
  String get signIn => 'Anmelden';

  @override
  String get settingsButton => 'Einstellungen öffnen';

  @override
  String get screenStaysOn =>
      'Der Bildschirm bleibt an, solange diese Seite offen ist und die '
      'Sicherung läuft.';

  @override
  String off(String device) =>
      'Die Sicherung ist aus. Von diesem ${_noun(device)} wird nichts Neues '
      'gesichert.';
}

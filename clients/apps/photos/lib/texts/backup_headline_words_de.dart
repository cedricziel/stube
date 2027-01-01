import '../counts.dart';
import 'backup_headline_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung".
class GermanBackupHeadlineWords extends BackupHeadlineWords {
  /// Creates the words.
  const GermanBackupHeadlineWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  String _items(int n) => n == 1 ? '1 Objekt' : '${n.german} Objekte';

  String _were(int n) => n == 1 ? 'ist' : 'sind';

  String get _pressNow =>
      _say('Tippe auf „Jetzt sichern“.', 'Tippen Sie auf „Jetzt sichern“.');

  @override
  String get title => 'Sicherung';

  @override
  String get reading => 'Stand der Sicherung wird gelesen';

  @override
  String stillLooking(String device) =>
      'Die Fotos auf diesem ${_noun(device)} werden noch durchgesehen';

  @override
  String get unreadable => _say(
    'Der Stand deiner Sicherung konnte nicht gelesen werden.',
    'Der Stand Ihrer Sicherung konnte nicht gelesen werden.',
  );

  @override
  String couldNotBeBackedUp(int n) =>
      '${_items(n)} ${n == 1 ? 'konnte' : 'konnten'} nicht gesichert werden';

  @override
  String get allBackedUp => 'Alle Fotos und Videos sind gesichert';

  @override
  String get backedUp => 'Gesichert';

  @override
  String get nothingWaiting => 'Nichts wartet auf die Sicherung';

  @override
  String get checking => 'Noch nicht gesicherte Fotos werden gesucht …';

  @override
  String get carriesOn => 'Die nächste automatische Sicherung macht weiter.';

  @override
  String notRecorded(int n, {required bool automatic}) =>
      '${_items(n)} ${_were(n)} noch nicht gesichert. '
      '${automatic ? carriesOn : _pressNow}';

  @override
  String rangeBackedUp({
    required bool selectedAlbums,
    required bool videosLeftOut,
  }) => switch ((selectedAlbums, videosLeftOut)) {
    (true, true) => _say(
      'Die Fotos in deinen ausgewählten Alben sind gesichert',
      'Die Fotos in Ihren ausgewählten Alben sind gesichert',
    ),
    (true, false) => _say(
      'Deine ausgewählten Alben sind gesichert',
      'Ihre ausgewählten Alben sind gesichert',
    ),
    (false, true) => 'Alle Fotos sind gesichert',
    _ => nothingWaiting,
  };

  @override
  String upToDateFrom(DateTime day) => 'Ab dem ${this.day(day)} gesichert';

  @override
  String selectionBackedUp(int? count, DateTime? from, {required bool videos}) {
    final since = from == null ? '' : ' ab dem ${day(from)}';
    final chosen = _say('du ausgewählt hast', 'Sie ausgewählt haben');
    return switch (count) {
      1 => 'Das Objekt, das $chosen, ist$since gesichert',
      null =>
        'Die Fotos${videos ? ' und Videos' : ''}, die $chosen, sind$since '
            'gesichert',
      final n => 'Die ${n.german} Objekte, die $chosen, sind$since gesichert',
    };
  }

  @override
  String backedUpExcept(int n) => '$backedUp, außer ${_items(n)}';

  @override
  String backedUpLeftOut(int n) => '$backedUp, ${_items(n)} ausgelassen';

  @override
  String get sentWaiting => 'Gesendet, wartet auf Bestätigung';

  @override
  String failedAndWaiting(int failed, int waiting) =>
      '${_items(failed)} fehlgeschlagen, ${_items(waiting)} nicht gesichert';

  @override
  String failedToBackUp(int n) =>
      'Die Sicherung von ${n == 1 ? '1 Objekt' : '${n.german} Objekten'} ist '
      'fehlgeschlagen';

  @override
  String notBackedUp(int n) => '${_items(n)} nicht gesichert';

  @override
  String backingUp(int? total, int done) {
    if (total != null) {
      return total == 1
          ? '1 Objekt wird gesichert'
          : '${total.german} Objekte werden gesichert';
    }
    return done == 0
        ? _say(
            'Deine Fotos werden durchgesehen',
            'Ihre Fotos werden durchgesehen',
          )
        : 'Sicherung läuft, bisher ${done.german} fertig';
  }

  @override
  String unreadShared(int n) =>
      '${_items(n)} ${n == 1 ? 'konnte' : 'konnten'} nicht aus iCloud gelesen '
      'werden. Stube versucht es später wieder.';

  @override
  String get otherPhotosNotBackedUp => _say(
    'Deine anderen Fotos sind nicht gesichert.',
    'Ihre anderen Fotos sind nicht gesichert.',
  );

  @override
  String get otherPhotosNotIncluded => 'Andere Fotos sind nicht dabei.';

  @override
  String videosLeftOut(String device, {required bool livePhotos}) {
    final part = livePhotos
        ? ', und der Videoteil von Live Photos auch nicht'
        : '';
    return 'Videos sind nicht dabei$part. '
        '${_say('Behalte', 'Behalten Sie')} sie auf diesem ${_noun(device)}.';
  }

  @override
  String olderNotIncluded(String device) =>
      'Ältere Fotos und Videos auf diesem ${_noun(device)} sind nicht dabei.';

  @override
  String get lastRunFailed =>
      'Die letzte Sicherung wurde wegen eines Problems abgebrochen.';

  @override
  String nextTry(String when) => 'Nächster Versuch: $when';

  @override
  String keepThem(int n, String device) =>
      '${_items(n)} ${_were(n)} noch nicht gesichert. '
      '${_say('Behalte', 'Behalten Sie')} ${n == 1 ? 'es' : 'sie'} bis dahin auf '
      'diesem ${_noun(device)}.';

  @override
  String keepUnconfirmed(int n, String device) {
    final keep = _say('Behalte', 'Behalten Sie');
    final noun = _noun(device);
    return n == 1
        ? '$keep dieses Objekt auf diesem $noun, bis Stube es bestätigt hat.'
        : '$keep diese ${n.german} Objekte auf diesem $noun, bis Stube sie bestätigt '
              'hat.';
  }

  @override
  String sentConfirming(int n) => 'Gesendet, wird bestätigt: ${_items(n)}';

  @override
  String sent(int n) => '${n.german} gesendet';

  @override
  String waiting(int n) => '${n.german} warten';

  @override
  String get backingUpNow => 'Sicherung läuft';

  @override
  String inThisBackup(int done, int total) =>
      '${done.german} von ${total.german} in dieser Sicherung';

  @override
  String startedAt(String time) => 'seit $time';

  @override
  String get upNext => 'Als Nächstes';

  @override
  String toGo(int n) => 'noch ${n.german}';

  @override
  String get justSaved => 'Gerade gesichert';

  @override
  String get pictureSending => 'Wird gesichert';

  @override
  String get pictureWaiting => 'Wartet auf die Sicherung';

  @override
  String get pictureSaved => 'Gesichert';

  @override
  String get skippedWhenContinued =>
      'Fotos, die schon bei Stube sind, werden beim Weitermachen übersprungen.';

  @override
  String lastBackup(String when) => 'Letzte Sicherung: $when';

  @override
  String get retryFailed =>
      'Diese Objekte konnten nicht erneut versucht werden. '
      '${_say('Versuche', 'Versuchen Sie')} es noch einmal.';

  @override
  String get retrying => 'Wird erneut versucht …';

  @override
  String retry(int n) => '${_items(n)} noch einmal versuchen';

  @override
  String get goesOnByItself => 'Geht von selbst weiter';

  @override
  String get goesOnByItselfOnWifi => 'Geht im WLAN von selbst weiter';

  @override
  String pausedAt(String time) => 'Angehalten um $time';

  @override
  String savedOnStube(int saved, int total, int waiting, String device) =>
      '${saved.german} von ${total == 1 ? '1 Objekt' : '${total.german} Objekten'} '
      '${saved == 1 ? 'ist' : 'sind'} bei Stube gesichert. '
      '${waiting.german} ${waiting == 1 ? 'liegt' : 'liegen'} vorerst nur auf diesem '
      '${_noun(device)}. ${_say('Behalte', 'Behalten Sie')} '
      '${waiting == 1 ? 'es' : 'sie'}, bis die Sicherung fertig ist.';

  @override
  String saved(int n) => '${n.german} gesichert';

  @override
  String get useMobileData => 'Mobile Daten nutzen …';

  @override
  String get allowMobileData => 'Mobile Daten nutzen';

  @override
  String mobileDataQuestion({
    required int items,
    required int? photos,
    required String setting,
  }) =>
      '${switch (photos) {
        null => '${_items(items)} ${items == 1 ? 'wartet' : 'warten'}.',
        1 => '1 Foto wartet.',
        _ => '${photos.german} Fotos warten.',
      }} '
      'Fotos über mobile Daten senden? Das verbraucht '
      '${_say('dein', 'Ihr')} Datenvolumen. Videos warten weiter auf WLAN. '
      '${_say('Du kannst', 'Sie können')} es auf dieser Seite unter '
      '„$setting“ wieder ausschalten.';

  @override
  String get pressToCarryOn => _say(
    'Tippe auf „Jetzt sichern“, um weiterzumachen',
    'Tippen Sie auf „Jetzt sichern“, um weiterzumachen',
  );

  @override
  String get paused => 'Sicherung angehalten';

  @override
  String get waitingHeadline => 'Sicherung wartet';

  @override
  (String, String) accountFull() => (
    _say('Dein Speicher in Stube ist voll', 'Ihr Speicher in Stube ist voll'),
    _say(
      'Gib Speicher frei und versuche es dann erneut.',
      'Geben Sie Speicher frei und versuchen Sie es dann erneut.',
    ),
  );

  @override
  (String, String) householdFull() => (
    _say(
      'Der Speicher eures Haushalts in Stube ist voll',
      'Der Speicher Ihres Haushalts in Stube ist voll',
    ),
    _say(
      'Bitte die Leute in deinem Haushalt, Platz zu schaffen.',
      'Bitten Sie die Personen in Ihrem Haushalt, Platz zu schaffen.',
    ),
  );

  @override
  (String, String) serverFull() => (
    'Der Stube-Server ist voll',
    _say(
      'Bitte die Person, die dein Stube betreibt, Platz zu schaffen.',
      'Bitten Sie die Person, die Ihr Stube betreibt, Platz zu schaffen.',
    ),
  );

  @override
  (String, String) storageFull() => (
    'Der Speicher von Stube ist voll',
    'Die Sicherung geht weiter, sobald wieder Platz ist.',
  );

  @override
  String get now => 'jetzt';

  @override
  String todayAt(String time) => 'heute um $time';

  @override
  String dateAt(String date, String time) => '$date um $time';

  @override
  String day(DateTime day) {
    const months = [
      'Januar', 'Februar', 'März', 'April', 'Mai', 'Juni', //
      'Juli', 'August', 'September', 'Oktober', 'November', 'Dezember', //
    ];
    final local = day.toLocal();
    return '${local.day}. ${months[local.month - 1]} ${local.year}';
  }
}

import '../byte_size.dart';
import '../counts.dart';
import 'backup_list_words.dart';

/// German, with "du" or, when [formal], with "Sie". The phone's backup is "Sicherung", a copy
/// of the server is a "Backup".
class GermanBackupListWords extends BackupListWords {
  /// Creates the words.
  const GermanBackupListWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  // Android calls the device's kind "phone" or "tablet"; in German it is a "Gerät".
  String _noun(String device) => device.startsWith('i') ? device : 'Gerät';

  String _items(int n) => n == 1 ? '1 Objekt' : '${n.german} Objekte';

  String _gone(int n) =>
      '${_items(n)} ${n == 1 ? 'ist' : 'sind'} nicht mehr bei Stube';

  @override
  String more(int n) =>
      'und ${n == 1 ? '1 weiteres Objekt' : '${n.german} weitere Objekte'}';

  @override
  String couldNot(int n) => 'Nicht gesichert · ${n.german}';

  @override
  String withoutEditTitle(int n) => n == 1
      ? '1 Objekt ist ohne ${_say('deine', 'Ihre')} Bearbeitung gesichert'
      : '${n.german} Objekte sind ohne ${_say('deine', 'Ihre')} Bearbeitungen gesichert';

  @override
  String withoutEditNote(int n, String device) =>
      '${n == 1 ? 'Das Original ist' : 'Die Originale sind'} gesichert. '
      'Bearbeitungen oder Zeitlupe von diesem ${_noun(device)} sind noch nicht '
      'dabei.';

  @override
  String tooLargeTitle(int n) => 'Zu groß für Stube · ${n.german}';

  @override
  String tooLargeNote(int n, String device) =>
      'So große Dateien kann Stube nicht annehmen. '
      '${_say('Lösche', 'Löschen Sie')} ${n == 1 ? 'sie' : 'diese'} deshalb '
      'nicht von diesem ${_noun(device)}.';

  @override
  String notConfirmed(int n) => 'Noch nicht bestätigt · ${n.german}';

  @override
  String waitingTitle(int n) => 'Ausstehend · ${n.german}';

  @override
  String resent(int n, {required bool off}) =>
      '${_items(n)} ${n == 1 ? 'fehlte und wird' : 'fehlten und werden'} erneut '
      'gesendet${off ? ', sobald die Sicherung an ist' : ''}.';

  @override
  String get checkingAfterRestore => _say(
    'Es wird geprüft, ob deine Fotos noch da sind …',
    'Es wird geprüft, ob Ihre Fotos noch da sind …',
  );

  @override
  String heldUp(String? album, String device, {required bool android}) {
    final which = album == null
        ? 'ein geteiltes Album'
        : 'das geteilte Album „$album“';
    final list = android ? 'Ordner' : 'Alben';
    final where = '„$list auf diesem ${_noun(device)}“';
    final left = android ? 'das Album' : 'dieses';
    return 'Stube kann $which nicht lesen, deshalb bleibt die Prüfung offen. '
        'Um sie ohne das Album abzuschließen, '
        '${_say('wähle', 'wählen Sie')} unter $where nur einzelne $list aus '
        'und ${_say('lass', 'lassen Sie')} $left weg.';
  }

  @override
  String get unanswered =>
      'Stube hat bei einigen Objekten nicht geantwortet und prüft später '
      'noch einmal.';

  @override
  String get unfinished =>
      'Die Prüfung ist noch nicht fertig. Stube prüft später noch einmal.';

  @override
  String get restoredOlder =>
      'Stube wurde aus einem älteren Backup wiederhergestellt.';

  @override
  String get restored => 'Stube wurde wiederhergestellt.';

  @override
  String allStillThere(String device) =>
      'Alles, was dieses ${_noun(device)} seitdem gesendet hat, ist noch da.';

  @override
  String goneUnseen(int n) =>
      '${_gone(n)}. Stube sieht nicht alle ${_say('deine', 'Ihre')} Fotos und '
      'kann ${n == 1 ? 'es' : 'sie'} deshalb nicht erneut senden.';

  @override
  String goneMissing(int n, String device) =>
      '${_gone(n)} und ${n == 1 ? 'wurde' : 'wurden'} auf diesem '
      '${_noun(device)} nicht gefunden.';

  @override
  String goneNotCovered(int n) =>
      '${_gone(n)} und ${n == 1 ? 'gehört' : 'gehören'} nicht zu dem, was jetzt '
      'gesichert wird.';

  @override
  String mixedUpTitle(String device) =>
      'Falsches Bild auf diesem ${_noun(device)}';

  @override
  String mixedUpNote(int n, String device) => n == 1
      ? 'Dieses ${_noun(device)} gibt für 1 Objekt aus einem geteilten Album '
            'ein anderes Foto oder Video heraus. Es ist deshalb nicht '
            'gesichert. ${_say('Behalte', 'Behalten Sie')} es überall dort, wo '
            'noch das richtige zu sehen ist. Stube prüft es bei späteren '
            'Sicherungen noch einmal.'
      : 'Dieses ${_noun(device)} gibt für ${n.german} Objekte aus geteilten Alben '
            'andere Fotos oder Videos heraus. Sie sind deshalb nicht '
            'gesichert. ${_say('Behalte', 'Behalten Sie')} sie überall dort, '
            'wo noch die richtigen zu sehen sind. Stube prüft sie bei späteren '
            'Sicherungen noch einmal.';

  @override
  String get dismiss => 'Ausblenden';

  @override
  String get tryAgain => 'Noch einmal versuchen';

  @override
  String loadingFromCloud(int percent) => 'Wird aus iCloud geladen: $percent %';

  @override
  String get leaveOut => 'Auslassen';

  @override
  String get backUpOriginal => 'Original sichern';

  @override
  String get takeBack => 'Wieder mitsichern';

  @override
  String leftOutTitle(int n) => 'Ausgelassen · ${n.german}';

  @override
  String leftOutNote(int n, String device) =>
      '${_say('Du hast', 'Sie haben')} ${n == 1 ? 'es' : 'sie'} ausgelassen. '
      '${n == 1 ? 'Es ist' : 'Sie sind'} nicht gesichert, also '
      '${_say('behalte', 'behalten Sie')} ${n == 1 ? 'es' : 'sie'} auf diesem '
      '${_noun(device)}.';

  @override
  String failedCount(int n) => '${n.german} fehlgeschlagen';

  @override
  String left(int n) => 'noch ${n.german}';

  @override
  String progress(String? rest) => rest == null
      ? 'Fortschritt der Sicherung'
      : 'Fortschritt der Sicherung, $rest';

  @override
  String of(String sent, String total) => '$sent von $total';

  @override
  String soFar(String sent) => 'bisher $sent';

  @override
  String size(int bytes) => byteSize(bytes, comma: true);

  @override
  String itemTitle({required bool video}) => video ? 'Video' : 'Foto';

  @override
  String get noPicture => 'Hier gibt es kein Bild von diesem Objekt.';
}

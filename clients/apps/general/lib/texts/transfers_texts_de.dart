import '../sharing/share_upload.dart' show ShareProblem;
import 'transfers_texts.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanTransfersTexts extends TransfersTexts {
  /// Creates the texts.
  const GermanTransfersTexts({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _again =>
      _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.');
  String get _shareAgain =>
      _say('Teile die Datei noch einmal.', 'Teilen Sie die Datei noch einmal.');
  String get _askAdmin => _say(
    'Bitte einen Admin des Haushalts um mehr Platz.',
    'Bitten Sie einen Admin des Haushalts um mehr Platz.',
  );

  @override
  String get cancel => 'Abbrechen';
  @override
  String get close => 'Schließen';
  @override
  String get done => 'Fertig';
  @override
  String get guestTitle => 'Als Gast eine Datei senden';
  @override
  String get guestReceived => 'Datei angekommen';
  @override
  String get guestHow => _say(
    'Kopiere den privaten Link, den du von der Person bekommen hast, die eine Datei möchte.',
    'Kopieren Sie den privaten Link, den Sie von der Person bekommen haben, die eine Datei möchte.',
  );
  @override
  String get guestCheckServer => _say(
    'Frage die Person, von der du den Link hast, ob dieser Server stimmt. Erst wenn du ihn bestätigst, bekommt er deinen Link.',
    'Fragen Sie die Person, von der Sie den Link haben, ob dieser Server stimmt. Erst wenn Sie ihn bestätigen, bekommt er Ihren Link.',
  );
  @override
  String guestFolder(String id) => 'Ordner-ID\n$id';
  @override
  String get guestLimit => _say(
    'Wähle eine Datei mit höchstens 100 MB.',
    'Wählen Sie eine Datei mit höchstens 100 MB.',
  );
  @override
  String get guestPaste => 'Link einfügen';
  @override
  String get guestConfirm => 'Server bestätigen';
  @override
  String get guestChoose => 'Datei wählen';
  @override
  String guestSend({required bool again}) =>
      again ? 'Noch einmal senden' : 'Datei senden';
  @override
  String get working => 'Einen Moment …';
  @override
  String get guestSending => 'Datei wird gesendet';
  @override
  String get guestNoLink => _say(
    'Kopiere zuerst den Link, mit dem jemand um eine Datei bittet. Er beginnt mit https.',
    'Kopieren Sie zuerst den Link, mit dem jemand um eine Datei bittet. Er beginnt mit https.',
  );
  @override
  String get guestClosed => _say(
    'Über diesen Link kann man nichts senden. Frage die Person, von der du ihn hast.',
    'Über diesen Link kann man nichts senden. Fragen Sie die Person, von der Sie ihn haben.',
  );
  @override
  String get guestUncertain => _say(
    'Der Server hat die Datei noch nicht bestätigt. Sende sie von hier aus noch einmal, damit sie nicht doppelt ankommt.',
    'Der Server hat die Datei noch nicht bestätigt. Senden Sie sie von hier aus noch einmal, damit sie nicht doppelt ankommt.',
  );
  @override
  String get guestFull =>
      'Diese Anfrage kann gerade keine weiteren Dateien annehmen. '
      '${_say('Sag der Person Bescheid, die dir', 'Sagen Sie der Person Bescheid, die Ihnen')} '
      'den Link geschickt hat.';
  @override
  String get guestRefused =>
      'Der Server nimmt diese Datei nicht an. $guestLimit';
  @override
  String get guestUnreadable =>
      'Der Link oder die Datei konnte nicht gelesen werden. $_again';
  @override
  String get shareTitle => 'Mit Stube teilen';
  @override
  String shareQuestion(int count, String? household, String host) =>
      '${count == 1 ? 'Diese Datei' : '$count Dateien'} an '
      '${household == null ? 'diesen Haushalt' : '„$household“'} auf $host senden?';
  @override
  String get shareTo => 'Senden an';
  @override
  String get chosen => 'Ausgewählt';
  @override
  String shareGoesTo(String app) => 'Ziel: $app';
  @override
  String get uploading => 'Wird hochgeladen';
  @override
  String get send => 'Senden';
  @override
  String get sending => 'Wird gesendet …';
  @override
  String get shareGone => 'Das Geteilte ist nicht mehr da. $_shareAgain';
  @override
  String get shareAppsUnknown =>
      'Welche Apps Dateien annehmen, konnte nicht geprüft werden. ${_say('Prüfe deine Verbindung und teile', 'Prüfen Sie Ihre Verbindung und teilen Sie')} die Datei noch einmal.';
  @override
  String get shareAppsOther =>
      'Welche Apps Dateien annehmen, konnte nicht geprüft werden. $_shareAgain';
  @override
  String get shareNoApp => 'Keine App nimmt diese Art von Datei an.';
  @override
  String shareExpired(String app) =>
      'Es hat zu lange gedauert, bis „$app“ die Datei übernehmen konnte. $_shareAgain';
  @override
  String shareNotTaken(String app) =>
      'Das Hochladen hat geklappt, aber „$app“ konnte nichts übernehmen. $_again';
  @override
  String shareProblem(
    ShareProblem problem, {
    String? scope,
  }) => switch (problem) {
    ShareProblem.quota => switch (scope) {
      'account' => _say(
        'Dein Speicherplatz ist voll. Lösche Dateien endgültig oder bitte einen Admin des Haushalts um mehr Platz.',
        'Ihr Speicherplatz ist voll. Löschen Sie Dateien endgültig oder bitten Sie einen Admin des Haushalts um mehr Platz.',
      ),
      'household' => 'Der Speicherplatz dieses Haushalts ist voll. $_askAdmin',
      'instance' =>
        'Auf dem Server ist kein Platz mehr. ${_say('Bitte', 'Bitten Sie')} die Person, die ihn betreibt, Platz zu schaffen.',
      _ => 'Dafür ist kein Platz mehr. $_askAdmin',
    },
    ShareProblem.forbidden => _say(
      'Du kannst in diesen Haushalt keine Dateien hochladen.',
      'Sie können in diesen Haushalt keine Dateien hochladen.',
    ),
    ShareProblem.tooLarge => 'Diese Datei ist größer, als der Server erlaubt.',
    ShareProblem.signIn => _say(
      'Deine Anmeldung ist abgelaufen. Melde dich noch einmal an.',
      'Ihre Anmeldung ist abgelaufen. Melden Sie sich noch einmal an.',
    ),
    ShareProblem.offline =>
      'Der Server ist nicht erreichbar. ${_say('Prüfe deine Verbindung und versuche', 'Prüfen Sie Ihre Verbindung und versuchen Sie')} es noch einmal.',
    ShareProblem.unreadable =>
      'Eine geteilte Datei konnte nicht gelesen werden. $_shareAgain',
    ShareProblem.notSupported => 'Mit Hub kann man nur PDF-Dateien teilen.',
    ShareProblem.failed => 'Die Datei konnte nicht hochgeladen werden. $_again',
  };

  @override
  String get copyLoading => '„Eigene Dateien“ werden gelesen';
  @override
  String get copyNotLoaded =>
      '„Eigene Dateien“ konnten nicht gelesen werden. ${_say('Öffne', 'Öffnen Sie')} diese Seite noch einmal.';
  @override
  String get copyNoFolders =>
      'In „Eigene Dateien“ gibt es keinen Ordner, den Stube verwaltet.';
  @override
  String get copying => _say(
    'Dateien werden kopiert und geprüft. Wenn du zurückgehst, hört das Kopieren auf. Unvollständige Dateien können zurückbleiben.',
    'Dateien werden kopiert und geprüft. Wenn Sie zurückgehen, hört das Kopieren auf. Unvollständige Dateien können zurückbleiben.',
  );
  @override
  String get copyHow =>
      '${_say('Wähle', 'Wählen Sie')} einen Ordner aus „Eigene Dateien“ und dann ein privates Ziel, das nicht in einem synchronisierten Ordner liegt. '
      'Jede Kopie enthält auch versteckte Dateien und bleibt auf diesem Mac, selbst wenn der Zugriff endet. Änderungen daran werden nicht synchronisiert.';
  @override
  String get copyChoose => 'Ziel wählen …';
  @override
  String get copyInterrupted =>
      'Das Kopieren wurde unterbrochen. ${_say('Sieh', 'Sehen Sie')} am Ziel nach, ob dort unvollständige Dateien liegen.';
  @override
  String get copyHere => 'Neue Kopie hier speichern';
  @override
  String get copyNone => 'Es wurde nichts kopiert.';
  @override
  String copyVerified(String folder, int files) =>
      '$folder · ${files == 1 ? '1 Datei' : '$files Dateien'} geprüft';
  @override
  String get copyIncomplete => 'Unvollständig';
  @override
  String copyMismatch(String path) => '$path: anders als auf dem Server';
  @override
  String copyUnsafeName(String path) =>
      '$path: etwas mit einem unsicheren Namen ausgelassen';
  @override
  String copySkipped(String path) => '$path: ausgelassen';
  @override
  String copyFailed(String path) =>
      '$path: konnte nicht kopiert oder geprüft werden';
  @override
  String copyChanged(String path) =>
      '$path: Inhalt hat sich währenddessen geändert';
  @override
  String copyUnchecked(String name) =>
      '$name: Ordner konnte nicht geprüft werden';
}

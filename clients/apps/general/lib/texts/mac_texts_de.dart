import 'package:stube_core/reviewed_edit.dart';

import '../mac_enrollment.dart';
import '../mac_stop.dart';
import 'mac_texts.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanMacTexts extends MacTexts {
  /// Creates the texts.
  const GermanMacTexts({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  @override
  String get folderTitle => 'Offline-Ordner';
  @override
  String get home => 'Eigene Dateien';
  @override
  String inHome(String folder) => 'Eigene Dateien / $folder';
  @override
  String inDocuments(String name) => 'Hub-Dokumente / $name';
  @override
  String get about =>
      'Hub holt Dokumente bis 16 MiB und aktualisiert Kopien, die hier nicht geändert wurden. Unterordner werden ausgelassen. Neue Dateien bleiben auf diesem Mac. Nur „Senden“ ersetzt ein Dokument in Dateien.';
  @override
  String get askCreate =>
      '${_say('Kopien bleiben auf diesem Mac, auch wenn du den Ordner nicht mehr öffnen darfst. '
          'Wenn du diesen Mac teilst oder verlierst, könnten andere sie lesen.', 'Kopien bleiben auf diesem Mac, auch wenn Sie den Ordner nicht mehr öffnen dürfen. '
          'Wenn Sie diesen Mac teilen oder verlieren, könnten andere sie lesen.')}\n\n'
      'Einen neuen privaten Ordner in den Dokumenten von Hub auf diesem Mac anlegen?';
  @override
  String get create => 'Private Kopie anlegen';
  @override
  String get checkNow => 'Jetzt prüfen';
  @override
  String get reload => 'Neu laden';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get close => 'Schließen';
  @override
  String get openFinder => 'Im Finder öffnen';
  @override
  String get stopFolder => 'Beenden und Dateien behalten';
  @override
  String get reviewBoth => 'Beide Fassungen ansehen';
  @override
  String get reviewEdit => 'Änderung ansehen';
  @override
  String get recovery => 'Sicherheitskopien öffnen';
  @override
  String get recoveryMeaning =>
      'Frühere Fassungen und Änderungen, die beim Aktualisieren aufgehoben wurden, liegen in den Dokumenten von Hub.';
  @override
  String get unreadable =>
      'Eine nicht gesendete Änderung konnte nicht gelesen werden';
  @override
  String unreadableValue(String name) =>
      'Hub hat die Daten unverändert aufgehoben, in „Hub-Dokumente / $name“. ${_say('Lösche den Ordner, wenn du ihn nicht mehr brauchst.', 'Löschen Sie den Ordner, wenn Sie ihn nicht mehr brauchen.')}';
  @override
  String counts(int pending, int review, String? checked) =>
      '$pending nicht gesendet · $review zu prüfen\n'
      '${checked == null ? 'Noch nicht vollständig geprüft.' : 'Zuletzt vollständig geprüft: $checked'}';
  @override
  String get replaced => _say(
    'Jetzt ist ein anderer Haushalt aktiv. Deine Dateien sind sicher. Geh zurück und wechsle in den Einstellungen den Haushalt, um diesen Ordner zu verwenden.',
    'Jetzt ist ein anderer Haushalt aktiv. Ihre Dateien sind sicher. Gehen Sie zurück und wechseln Sie in den Einstellungen den Haushalt, um diesen Ordner zu verwenden.',
  );
  @override
  String get readingEdit => 'Die Änderung wird gelesen …';
  @override
  String get checkingEdits => 'Änderungen auf diesem Mac werden geprüft …';
  @override
  String get looking => 'Der Offline-Ordner wird gesucht …';
  @override
  String get reportingStop =>
      'Der Server erfährt, dass der Ordner beendet wurde …';
  @override
  String get checkingServer => 'Der Server wird gefragt …';
  @override
  String get settingUpStop =>
      'Das Beenden von einem anderen Gerät wird eingerichtet …';
  @override
  String get checkingAccess => 'Der Zugriff wird geprüft …';
  @override
  String get stopping => 'Der Ordner wird beendet …';
  @override
  String get openingRecovery => 'Sicherheitskopien werden geöffnet …';
  @override
  String get recoveryShown => 'Die Sicherheitskopien sind im Finder zu sehen.';
  @override
  String get checkingHome => '„Eigene Dateien“ werden gelesen …';
  @override
  String get openingFinder => 'Der Finder wird geöffnet …';
  @override
  String get openedFinder => 'Der Ordner ist im Finder geöffnet.';
  @override
  String get copyPaused => _say(
    'Die Prüfung wurde unterbrochen. Deine Dateien sind sicher.',
    'Die Prüfung wurde unterbrochen. Ihre Dateien sind sicher.',
  );
  @override
  String get noFolders =>
      'In „Eigene Dateien“ gibt es keinen passenden Ordner.';
  @override
  String get stopped => 'Beendet. Die Dateien bleiben auf diesem Mac.';
  @override
  String get stoppedUnshared =>
      'Beendet. Die Dateien bleiben auf diesem Mac. Der Server weiß noch nichts davon.';
  @override
  String get editChanged => _say(
    'Die Fassung auf diesem Mac hat sich geändert. Prüfe noch einmal.',
    'Die Fassung auf diesem Mac hat sich geändert. Prüfen Sie noch einmal.',
  );
  @override
  String get siblingChanged => _say(
    'Die aufgehobene Fassung aus Dateien hat sich geändert. Prüfe beide Fassungen noch einmal.',
    'Die aufgehobene Fassung aus Dateien hat sich geändert. Prüfen Sie beide Fassungen noch einmal.',
  );
  @override
  String get ready => _say(
    'Prüfe jetzt, ob es neue oder geänderte Dokumente gibt.',
    'Prüfen Sie jetzt, ob es neue oder geänderte Dokumente gibt.',
  );
  @override
  String get chooseFolder => _say(
    'Wähle einen Ordner aus „Eigene Dateien“.',
    'Wählen Sie einen Ordner aus „Eigene Dateien“.',
  );
  @override
  String held(HeldStop why) => switch (why) {
    HeldStop.unopenable =>
      'Hub kann die gespeicherten Daten einer nicht gesendeten Änderung nicht öffnen und sie deshalb nicht aufheben. ${_say('Starte diesen Mac zuerst neu.', 'Starten Sie diesen Mac zuerst neu.')}',
    HeldStop.unsaved =>
      'Hub konnte eine nicht gesendete Änderung nicht in seinen Dokumenten speichern. ${_say('Schaffe auf diesem Mac zuerst Platz.', 'Schaffen Sie auf diesem Mac zuerst Platz.')}',
  };
  @override
  String paused(HeldStop? why) => [
    'Der Abgleich ruht, bis dieser Ordner beendet ist. ${_say('Deine', 'Ihre')} Dateien sind sicher.',
    if (why != null) held(why),
    _say(
      'Wähle „Beenden und Dateien behalten“.',
      'Wählen Sie „Beenden und Dateien behalten“.',
    ),
  ].join(' ');
  @override
  String stopHeld(HeldStop why) =>
      '${held(why)} ${_say('Beende den Ordner dann noch einmal.', 'Beenden Sie den Ordner dann noch einmal.')} Er ist noch verbunden, und seine Dateien sind sicher.';
  @override
  String get stopNotSaved => _say(
    'Der Ordner konnte nicht beendet werden und ist noch verbunden. Schaffe auf diesem Mac Platz, starte ihn neu und versuche es noch einmal.',
    'Der Ordner konnte nicht beendet werden und ist noch verbunden. Schaffen Sie auf diesem Mac Platz, starten Sie ihn neu und versuchen Sie es noch einmal.',
  );
  @override
  String get stopNotDone => _say(
    'Das Beenden hat nicht ganz geklappt. Der Ordner ist noch verbunden, und seine Dateien sind sicher. Beende ihn noch einmal.',
    'Das Beenden hat nicht ganz geklappt. Der Ordner ist noch verbunden, und seine Dateien sind sicher. Beenden Sie ihn noch einmal.',
  );
  @override
  String get notConfirmed => _say(
    'Dein Server hat diesen Mac nicht bestätigt, deshalb ruht der Abgleich. Deine Dateien sind sicher. '
        'Prüfe jetzt noch einmal. Wenn es dabei bleibt, wähle „Beenden und Dateien behalten“ und lege dann eine neue private Kopie an.',
    'Ihr Server hat diesen Mac nicht bestätigt, deshalb ruht der Abgleich. Ihre Dateien sind sicher. '
        'Prüfen Sie jetzt noch einmal. Wenn es dabei bleibt, wählen Sie „Beenden und Dateien behalten“ und legen Sie dann eine neue private Kopie an.',
  );
  @override
  String get refused => _say(
    'Du darfst diesen Ordner nicht öffnen, oder es gibt ihn nicht mehr. Deine Dateien auf diesem Mac bleiben hier.',
    'Sie dürfen diesen Ordner nicht öffnen, oder es gibt ihn nicht mehr. Ihre Dateien auf diesem Mac bleiben hier.',
  );
  @override
  String get notFinished => _say(
    'Das hat nicht ganz geklappt. Prüfe deine Verbindung und den privaten Ordner. Änderungen auf diesem Mac sind sicher.',
    'Das hat nicht ganz geklappt. Prüfen Sie Ihre Verbindung und den privaten Ordner. Änderungen auf diesem Mac sind sicher.',
  );
  @override
  String progress(int done, int total) => '$done von $total Objekten geprüft.';
  @override
  String result({
    required int verified,
    required int skipped,
    required int different,
    required bool reported,
  }) =>
      '$verified gleich · $skipped ausgelassen · $different verschieden. '
      '${different > 0 ? 'Beide Fassungen wurden aufgehoben. ' : ''}'
      '${reported ? '' : 'Der Server weiß noch nichts davon.'}';
  @override
  String get remoteStop => 'Von einem anderen Gerät beenden';
  @override
  String remoteStopOff({required bool signIn}) =>
      'Nicht eingerichtet. Dieser Ordner lässt sich nur auf diesem Mac beenden.'
      '${signIn ? _say(' Melde dich so an, dass Hub hochladen darf, um das zu ändern.', ' Melden Sie sich so an, dass Hub hochladen darf, um das zu ändern.') : ''}';
  @override
  String get remoteStopOn => _say(
    'Mit deinen anderen Geräten kannst du diesen Ordner beenden.',
    'Mit Ihren anderen Geräten können Sie diesen Ordner beenden.',
  );
  @override
  String get remoteStopAsked =>
      'Der Ordner soll beendet werden. Der Abgleich ruht.';
  @override
  String get remoteStopWaiting => _say(
    'Dein Server hat diesen Mac noch nicht bestätigt. Der Abgleich wartet darauf.',
    'Ihr Server hat diesen Mac noch nicht bestätigt. Der Abgleich wartet darauf.',
  );
  @override
  String get remoteStopMissing =>
      'Das Beenden von einem anderen Gerät geht gerade nicht. '
      'Vielleicht braucht ${_say('dein', 'Ihr')} Server ein Update. Dieser Ordner wird weiter abgeglichen wie bisher.';
  @override
  String get remoteStopFailed =>
      'Das Beenden von einem anderen Gerät konnte nicht eingerichtet werden. Dieser Ordner wird weiter abgeglichen wie bisher.';
  @override
  String get remoteStopAbout => _say(
    'Erlaube deinen anderen Geräten, den Abgleich dieses Ordners auf diesem Mac zu beenden. '
        'Deine Dateien und nicht gesendete Änderungen bleiben auf diesem Mac.\n\n'
        'Hub fragt dann vor jeder Übertragung deinen Server, und der Abgleich wartet, wenn der Server nicht antwortet. '
        'Um das auszuschalten, beende den Ordner und lege eine neue private Kopie an.',
    'Erlauben Sie Ihren anderen Geräten, den Abgleich dieses Ordners auf diesem Mac zu beenden. '
        'Ihre Dateien und nicht gesendete Änderungen bleiben auf diesem Mac.\n\n'
        'Hub fragt dann vor jeder Übertragung Ihren Server, und der Abgleich wartet, wenn der Server nicht antwortet. '
        'Um das auszuschalten, beenden Sie den Ordner und legen Sie eine neue private Kopie an.',
  );
  @override
  String get otherMacs => 'Für diesen Ordner schon eingerichtet';
  @override
  String get stopRequested => 'soll beendet werden';
  @override
  String get whichMac => 'Welcher Mac ist das?';
  @override
  String get whichMacAbout => _say(
    'Dein Server speichert diese Wahl, einen zufälligen Code und wann dieser Mac zuletzt geprüft hat, aber nie den Namen deines Computers.',
    'Ihr Server speichert diese Wahl, einen zufälligen Code und wann dieser Mac zuletzt geprüft hat, aber nie den Namen Ihres Computers.',
  );
  @override
  String label(MacLabel label) => switch (label) {
    MacLabel.home => 'Mac zu Hause',
    MacLabel.work => 'Mac für die Arbeit',
    MacLabel.travel => 'Mac für unterwegs',
    MacLabel.shared => 'Gemeinsamer Mac',
    MacLabel.other => 'Anderer Mac',
  };
  @override
  String get allowRemoteStop => 'Erlauben';
  @override
  String get bothChanged =>
      'Beide Fassungen wurden geändert. Mit „Beide behalten“ bleibt die Datei auf dem Mac, wie sie ist, und die Fassung aus Dateien liegt bei den Sicherheitskopien.';
  @override
  String filesVersion(int version) => 'Version $version aus Dateien';
  @override
  String get showCopy => 'Aufgehobene Fassung im Finder zeigen';
  @override
  String get copyNotShown => _say(
    'Die aufgehobene Fassung lässt sich nicht im Finder zeigen. Schließe diese Ansicht und prüfe noch einmal.',
    'Die aufgehobene Fassung lässt sich nicht im Finder zeigen. Schließen Sie diese Ansicht und prüfen Sie noch einmal.',
  );
  @override
  String get stopSending => 'Anhalten';
  @override
  String get keepBoth => 'Beide behalten';
  @override
  String get send => 'Senden';
  @override
  String get sendMac => 'Fassung vom Mac senden';
  @override
  String get replaces => 'Ersetzt die Datei für alle, die sie öffnen dürfen.';
  @override
  String get preparing =>
      'Der Zugriff wird geprüft und die Änderung vorbereitet …';
  @override
  String sending(int bytes) => 'Wird gesendet … $bytes Byte sind angekommen.';
  @override
  String outcome(EditOutcome outcome) => switch (outcome) {
    EditOutcome.verified =>
      'Die Fassung in Dateien ist jetzt gleich wie auf diesem Mac.',
    EditOutcome.laterEdit => 'Die geprüfte Fassung ist in Dateien angekommen. Auf diesem Mac gibt es schon eine neuere Änderung.',
    EditOutcome.review => _say(
      'Sieh dir beide Fassungen an, bevor du noch einmal sendest. Deine Änderung ist noch auf diesem Mac.',
      'Sehen Sie sich beide Fassungen an, bevor Sie noch einmal senden. Ihre Änderung ist noch auf diesem Mac.',
    ),
    EditOutcome.retained => _say(
      'Deine Änderung bleibt auf diesem Mac. Hub weiß nicht, ob sie in Dateien angekommen ist. Sieh dir beide Fassungen an, bevor du noch einmal sendest.',
      'Ihre Änderung bleibt auf diesem Mac. Hub weiß nicht, ob sie in Dateien angekommen ist. Sehen Sie sich beide Fassungen an, bevor Sie noch einmal senden.',
    ),
    EditOutcome.noSpace => _say(
      'Deine Änderung bleibt auf diesem Mac.',
      'Ihre Änderung bleibt auf diesem Mac.',
    ),
  };
  @override
  String unreadableNote(String name) =>
      'Beim Beenden des Ordners „$name“ konnte Hub eine nicht gesendete Änderung nicht lesen.\n\n'
      'Was Hub davon gespeichert hatte, liegt unverändert in „Unreadable edit.data“. Ist diese Datei leer, war nichts mehr davon da. '
      'Das Beenden ändert die Dokumente in „$name“ nicht. ${_say('Sieh dort zuerst nach deiner Änderung.', 'Sehen Sie dort zuerst nach Ihrer Änderung.')}\n\n'
      '${_say('Lösche diesen Ordner, wenn du ihn nicht mehr brauchst.', 'Löschen Sie diesen Ordner, wenn Sie ihn nicht mehr brauchen.')}\n';
}

import 'package:stube_core/stube_core.dart' show StepUpProblem;

import '../files_place.dart' show FilesPlaceFailure, FilesPlaceStatus;
import '../watch_direct.dart' show WatchDirectFailure, WatchDirectStatus;
import 'devices_texts.dart';
import 'members_texts_de.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanDevicesTexts extends DevicesTexts {
  /// Creates the texts.
  const GermanDevicesTexts({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _again =>
      _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.');

  @override
  String app(String id) => switch (id) {
    'calendar' => 'Kalender',
    'contacts' => 'Kontakte',
    'files' => 'Dateien',
    'music' => 'Musik',
    'photos' => 'Fotos',
    'tasks' => 'Aufgaben',
    _ => const EnglishDevicesTexts().app(id),
  };
  @override
  String get loading => 'Wird geladen';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get done => 'Fertig';
  @override
  String stepUp(StepUpProblem problem) =>
      GermanMembersTexts(formal: formal).stepUp(problem);
  @override
  String get waitingForSignIn =>
      _say('Hub wartet auf deine Anmeldung', 'Hub wartet auf Ihre Anmeldung');
  @override
  String connectTitle(String app) => 'Handy verbinden';
  @override
  String connectIntro(String app) => _say(
    'Verbinde dein Handy mit „$app“.',
    'Verbinden Sie Ihr Handy mit „$app“.',
  );
  @override
  String get phoneNotLoaded =>
      '${_say('Was dein Handy braucht', 'Was Ihr Handy braucht')}, konnte nicht geladen werden.';
  @override
  String get noAnswer => 'Es kam keine Antwort. $_again';
  @override
  String get notConfirmed => 'Der Server hat das nicht bestätigt. $_again';
  @override
  String disconnected(String name) => '$name kann sich nicht mehr anmelden.';
  @override
  String get neverUsed => 'Nie verwendet';
  @override
  String lastUsed(String when) => 'Zuletzt verwendet am $when';
  @override
  String get reachable =>
      'Das Handy muss diese Adresse erreichen können, auch unterwegs.';
  @override
  String unreachable({required bool secure}) =>
      'Ein Handy kann diese Adresse nicht verwenden, weil sie ${secure ? 'nur auf dem Server selbst funktioniert' : 'nicht mit https beginnt'}. '
      'Wer diesen Server betreibt, kann sie ändern.';

  // "Private" and "Household" are what the server calls the two collections on the device. The
  // check looks in Stube, so it says "Privat" and "Haushalt" as Contacts does. The other quoted
  // names are Apple's own.
  @override
  List<String> steps(
    PhoneSystem system,
    String app,
    String account, {
    bool reminders = false,
  }) {
    if (reminders) return _reminders(system);
    final contacts = account == 'CardDAV';
    final check = _say(
      'Speichere auf dem Gerät einen Testkontakt und sieh dann in Stube nach, ob er in „Privat“ oder in „Haushalt“ steht.',
      'Speichern Sie auf dem Gerät einen Testkontakt und sehen Sie dann in Stube nach, ob er in „Privat“ oder in „Haushalt“ steht.',
    );
    final own = contacts ? 'Kontakte' : 'Termine';
    final apple = [
      _say(
        'Verwende in „$app“ den Eintrag „Private“ für deine eigenen $own und „Household“ für gemeinsame. Lehne ab, wenn das Gerät etwas zusammenführen oder hochladen will.',
        'Verwenden Sie in „$app“ den Eintrag „Private“ für Ihre eigenen $own und „Household“ für gemeinsame. Lehnen Sie ab, wenn das Gerät etwas zusammenführen oder hochladen will.',
      ),
      if (contacts)
        '$check ${_say('Wenn du das ändern willst, wähle', 'Wenn Sie das ändern wollen, wählen Sie')} in den Einstellungen von „$app“ einen anderen Standardaccount.',
    ];
    return switch (system) {
      PhoneSystem.android => [
        _say(
          'Installiere aus deinem App-Store eine App, die $account synchronisiert.',
          'Installieren Sie aus Ihrem App-Store eine App, die $account synchronisiert.',
        ),
        '${_say('Füge', 'Fügen Sie')} in dieser App ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.',
        _say(
          'Wähle „Private“ und „Household“ aus und lass die App synchronisieren. Beide erscheinen dann in der App „$app“ auf deinem Handy.',
          'Wählen Sie „Private“ und „Household“ aus und lassen Sie die App synchronisieren. Beide erscheinen dann in der App „$app“ auf Ihrem Handy.',
        ),
        if (contacts) check,
      ],
      PhoneSystem.mac => [
        '${_say('Öffne', 'Öffnen Sie')} auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.',
        '${_say('Klicke', 'Klicken Sie')} auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „$account-Account“.',
        '${_say('Gib', 'Geben Sie')} Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, ${_say('wähle', 'wählen Sie')} „Manuell“.',
        ...apple,
      ],
      PhoneSystem.iphone => [
        '${_say('Öffne', 'Öffnen Sie')} auf dem iPhone „Einstellungen“, dann „Apps“, „$app“ und „${contacts ? 'Kontakteaccounts' : 'Kalender-Accounts'}“.',
        '${_say('Tippe', 'Tippen Sie')} auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „${contacts ? 'CardDAV-Account hinzufügen' : 'CalDAV-Account'}“.',
        '${_say('Gib Serveradresse, Benutzername und App-Passwort ein und sichere', 'Geben Sie Serveradresse, Benutzername und App-Passwort ein und sichern Sie')} den Account.',
        ...apple,
      ],
    };
  }

  List<String> _reminders(PhoneSystem system) => switch (system) {
    PhoneSystem.iphone => [
      '${_say('Öffne', 'Öffnen Sie')} auf dem iPhone „Einstellungen“, dann „Apps“, „Erinnerungen“ und „Erinnerungen-Accounts“.',
      '${_say('Tippe', 'Tippen Sie')} auf „Account hinzufügen“, dann auf „Andere“ und auf „CalDAV-Account“.',
      _say(
        'Gib Serveradresse, Benutzername und App-Passwort ein. Schalte „Erinnerungen“ ein und sichere den Account.',
        'Geben Sie Serveradresse, Benutzername und App-Passwort ein. Schalten Sie „Erinnerungen“ ein und sichern Sie den Account.',
      ),
      _say(
        'Deine Listen erscheinen in „Erinnerungen“ mit den Namen, die sie in Stube haben. Lehne ab, wenn das Gerät etwas zusammenführen oder hochladen will.',
        'Ihre Listen erscheinen in „Erinnerungen“ mit den Namen, die sie in Stube haben. Lehnen Sie ab, wenn das Gerät etwas zusammenführen oder hochladen will.',
      ),
    ],
    PhoneSystem.mac => [
      '${_say('Öffne', 'Öffnen Sie')} auf dem Mac die Systemeinstellungen und dort „Internetaccounts“.',
      '${_say('Klicke', 'Klicken Sie')} auf „Account hinzufügen“, dann auf „Anderen Account hinzufügen“ und auf „CalDAV-Account“.',
      '${_say('Gib', 'Geben Sie')} Benutzername, App-Passwort und Serveradresse ein. Wenn der Mac nach dem Accounttyp fragt, ${_say('wähle', 'wählen Sie')} „Manuell“.',
      _say(
        'Schalte „Erinnerungen“ ein. Dort erscheinen deine Listen mit den Namen, die sie in Stube haben. Lehne ab, wenn der Mac etwas zusammenführen oder hochladen will.',
        'Schalten Sie „Erinnerungen“ ein. Dort erscheinen Ihre Listen mit den Namen, die sie in Stube haben. Lehnen Sie ab, wenn der Mac etwas zusammenführen oder hochladen will.',
      ),
    ],
    PhoneSystem.android => [
      '${_say('Installiere', 'Installieren Sie')} die Apps DAVx5 und Tasks.org. DAVx5 synchronisiert ${_say('deine', 'Ihre')} Listen, und Tasks.org zeigt sie an.',
      '${_say('Füge', 'Fügen Sie')} in DAVx5 ein Konto mit Serveradresse, Benutzername und App-Passwort hinzu.',
      _say(
        'Wähle deine Listen aus und lass DAVx5 synchronisieren. Sie erscheinen dann in Tasks.org.',
        'Wählen Sie Ihre Listen aus und lassen Sie DAVx5 synchronisieren. Sie erscheinen dann in Tasks.org.',
      ),
    ],
  };

  @override
  String androidNeeds(String account) =>
      'Android kann $account nicht von selbst und braucht dafür eine zusätzliche App.';
  @override
  String alsoOpens(String apps) => 'Öffnet auch $apps';
  @override
  String disconnect([String? name]) =>
      name == null ? 'Trennen' : '$name trennen';
  @override
  String disconnectQuestion(String name, String apps) =>
      '$name trennen? Das Gerät synchronisiert dann nicht mehr. Was es schon geladen hat, kann darauf bleiben.'
      '${apps.isEmpty ? '' : ' Es öffnet dann auch $apps nicht mehr.'}';
  @override
  String get disconnecting => 'Wird getrennt';
  @override
  String get disconnectPhone => 'Handy trennen';
  @override
  String get setUpAdvice => _say(
    '„Dieses Gerät einrichten“ verbindet die Apps, die schon darauf sind, zum Beispiel den Kalender. Du wählst aus, was sie zeigen, und tippst weder Adresse noch Passwort ein. Für Fotos und Dateien gibt es eigene Apps von Stube.',
    '„Dieses Gerät einrichten“ verbindet die Apps, die schon darauf sind, zum Beispiel den Kalender. Sie wählen aus, was sie zeigen, und tippen weder Adresse noch Passwort ein. Für Fotos und Dateien gibt es eigene Apps von Stube.',
  );
  @override
  String get setUpContinues => _say(
    'Die Einrichtung geht im Browser weiter. Folge den Schritten dort.',
    'Die Einrichtung geht im Browser weiter. Folgen Sie den Schritten dort.',
  );
  @override
  String get byHand => 'Von Hand verbinden';
  @override
  String get byHandAdvice => _say(
    'Erstelle ein App-Passwort für das Handy. Gib es dort dann mit diesen Werten ein.',
    'Erstellen Sie ein App-Passwort für das Handy. Geben Sie es dort dann mit diesen Werten ein.',
  );
  @override
  String get passwordOnce =>
      'Das App-Passwort ist nur jetzt zu sehen. ${_say('Gib', 'Geben Sie')} es mit den anderen Werten auf dem Handy ein.';
  @override
  String get server => 'Serveradresse';
  @override
  String get username => 'Benutzername';
  @override
  String get password => 'App-Passwort';
  @override
  String get phones => 'Verbundene Handys';
  @override
  String get noPhones => 'Noch kein Handy verbunden.';
  @override
  String unconfirmed(String name) =>
      'Der Server hat das App-Passwort für $name nicht bestätigt. Vielleicht gibt es jetzt eines, das niemand verwendet. Wenn es in dieser Liste steht, '
      '${_say('wähle „Trennen“ und erstelle', 'wählen Sie „Trennen“ und erstellen Sie')} ein neues.';
  @override
  String get createPassword => 'App-Passwort erstellen';
  @override
  String get creatingPassword => 'App-Passwort wird erstellt';
  @override
  String get slow => _say(
    'Es gibt noch keine Antwort. Du kannst warten oder abbrechen. Wenn du abbrichst, gibt es vielleicht ein App-Passwort, das niemand verwendet. Du kannst es hier trennen.',
    'Es gibt noch keine Antwort. Sie können warten oder abbrechen. Wenn Sie abbrechen, gibt es vielleicht ein App-Passwort, das niemand verwendet. Sie können es hier trennen.',
  );
  @override
  String get stopWaiting => 'Nicht länger warten';
  @override
  String get phoneName => 'Name des Handys';
  @override
  String get create => 'Erstellen';
  @override
  String get setUpTitle => 'Dieses Gerät einrichten';
  @override
  String get setUpNotLoaded =>
      'Was dieses Gerät verwenden kann, konnte nicht geladen werden.';
  @override
  String get browserNotOpened =>
      'Der Browser konnte nicht geöffnet werden. $_again';
  @override
  String get setUpNotStarted =>
      'Die Einrichtung konnte nicht beginnen. $_again';
  @override
  String setUpHow({required bool android}) => android
      ? 'Android braucht dafür eine zusätzliche App. ${_say('Installiere', 'Installieren Sie')} zuerst die App DAVx5. Die Einrichtung geht dann im Browser weiter. Die Seite dort öffnet DAVx5, und alles ist schon eingetragen.'
      : 'Die Einrichtung geht im Standardbrowser weiter. Das muss Safari sein. Auf der Seite dort ${_say('bekommst du eine Datei für dieses Gerät und siehst, wie du sie installierst', 'bekommen Sie eine Datei für dieses Gerät und sehen, wie Sie sie installieren')}.';
  @override
  String get removeOld => _say(
    'Hast du eine dieser Apps früher schon von Hand auf diesem Gerät eingerichtet? Dann entferne diesen Account dort zuerst. Sonst siehst du alles doppelt.',
    'Haben Sie eine dieser Apps früher schon von Hand auf diesem Gerät eingerichtet? Dann entfernen Sie diesen Account dort zuerst. Sonst sehen Sie alles doppelt.',
  );
  @override
  String get deviceName => 'Name des Geräts';
  @override
  String replaces(String name) =>
      '$name ist schon verbunden. Die neue Verbindung ersetzt die alte, sobald das Gerät sie verwendet. Für ein anderes Gerät ${_say('gib', 'geben Sie')} einen anderen Namen ein.';
  @override
  String keeps(String name) => _say(
    'Eine Verbindung namens $name öffnet eine App, die du hier nicht ausgewählt hast, und bleibt deshalb bestehen. Du kannst sie in der Liste der verbundenen Handys trennen.',
    'Eine Verbindung namens $name öffnet eine App, die Sie hier nicht ausgewählt haben, und bleibt deshalb bestehen. Sie können sie in der Liste der verbundenen Handys trennen.',
  );
  @override
  String get leftOut => _say(
    'Eine App, die du weglässt, wird von diesem Gerät entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.',
    'Eine App, die Sie weglassen, wird von diesem Gerät entfernt, wenn eine frühere Einrichtung sie dort hinzugefügt hat.',
  );
  @override
  String get openingSetUp => 'Die Einrichtung wird geöffnet';
  @override
  String goOn({required bool replaces}) =>
      replaces ? 'Ersetzen und weiter' : 'Weiter';
  @override
  String filesPlace({required bool finder}) =>
      finder ? 'Im Finder anzeigen' : 'In „Dateien“ anzeigen';
  @override
  String filesPlaceState(FilesPlaceStatus status) => switch (status) {
    FilesPlaceStatus.on => 'Ein',
    FilesPlaceStatus.disabled => 'Vom Mac ausgeschaltet',
    FilesPlaceStatus.ended => 'Abgemeldet',
    FilesPlaceStatus.busy => connecting,
    FilesPlaceStatus.off || FilesPlaceStatus.unknown => 'Aus',
  };
  @override
  String filesPlaceMeaning(
    FilesPlaceStatus status, {
    required bool finder,
  }) => switch (status) {
    FilesPlaceStatus.on =>
      'Stube ist ${_in(finder)}. Auch andere Apps finden ${_say('deine', 'Ihre')} Dateien dort, zum Beispiel als Anhang einer E-Mail.',
    FilesPlaceStatus.disabled =>
      'Stube ist in den Einstellungen ${_say('deines', 'Ihres')} Mac ausgeschaltet. ${_say('Öffne', 'Öffnen Sie')} die Systemeinstellungen, ${_say('suche', 'suchen Sie')} nach „Erweiterungen“ und ${_say('schalte', 'schalten Sie')} Stube Hub dort ein.',
    FilesPlaceStatus.ended =>
      'Die Anmeldung für ${finder ? 'den Finder' : 'die App „Dateien“'} ist beendet. ${_say('Deine', 'Ihre')} Dateien sind dort nicht mehr zu sehen.',
    _ when finder =>
      '${_say('Sieh deine', 'Sehen Sie Ihre')} Dateien und geteilten Ordner im Finder. Andere Apps können sie öffnen und anhängen, ohne Hub zu öffnen.',
    _ =>
      '${_say('Sieh deine', 'Sehen Sie Ihre')} Dateien und geteilten Ordner in der App „Dateien“ auf diesem Gerät und ${_say('hänge', 'hängen Sie')} sie an eine E-Mail oder Nachricht an, ohne Hub zu öffnen.',
  };
  @override
  String filesPlaceKept(List<String> folders) =>
      'Einige Änderungen sind vielleicht nicht auf ${_say('deinem', 'Ihrem')} Server angekommen. ${_say('Dein', 'Ihr')} Mac hat sie in ${folders.map((f) => '„$f“').join(', ')} aufbewahrt. ${_say('Kopiere', 'Kopieren Sie')} zurück nach Stube, was ${_say('du brauchst', 'Sie brauchen')}.';
  @override
  String get filesPlaceKeptState => 'Änderungen prüfen';
  @override
  String get showFolder => 'Ordner zeigen';
  static String _in(bool finder) =>
      finder ? 'im Finder' : 'in der App „Dateien“';
  @override
  String get filesPlaceEnds =>
      'Eine Abmeldung von Hub oder ein Wechsel des Haushalts schaltet das aus.';
  @override
  String filesPlaceFailed(
    FilesPlaceFailure failure, {
    required bool finder,
  }) => switch (failure) {
    FilesPlaceFailure.outdated =>
      '${_say('Dein', 'Ihr')} Server braucht dafür zuerst eine Aktualisierung.',
    FilesPlaceFailure.server =>
      'Der Server hat es nicht erlaubt oder nicht geantwortet. $_again',
    FilesPlaceFailure.device =>
      'Das ließ sich ${_in(finder)} nicht ändern. $_again',
  };
  @override
  String get watchDirect => 'Watch ohne iPhone nutzen';
  @override
  String watchDirectState(WatchDirectStatus status) => switch (status) {
    WatchDirectStatus.on => 'Verbunden',
    WatchDirectStatus.connecting => connecting,
    _ => 'Aus',
  };
  @override
  String watchDirectMeaning(WatchDirectStatus status) => switch (status) {
    WatchDirectStatus.on || WatchDirectStatus.ending =>
      '${_say('Deine', 'Ihre')} Watch ist mit ${_say('deinem', 'Ihrem')} Server verbunden. Geteilte Listen und fällige Aufgaben gehen dort auch bei ausgeschaltetem iPhone. Für „Heute“ muss das iPhone in der Nähe sein.',
    _ =>
      '${_say('Nutze', 'Nutzen Sie')} geteilte Listen und fällige Aufgaben auf der Apple Watch, während das iPhone zu Hause liegt oder ausgeschaltet ist. Zum Einschalten ${_say('öffne', 'öffnen Sie')} Hub auf der Watch und ${_say('halte', 'halten Sie')} sie in die Nähe des iPhone.',
  };
  @override
  String get watchDirectEnds =>
      'Die Watch bekommt eine eigene Anmeldung, nur für Aufgaben und Kalender. Eine Abmeldung von Hub oder ein Wechsel des Haushalts beendet sie. ${_say('Du kannst', 'Sie können')} auch „Stube on Apple Watch“ unter „$sessions“ beenden.';
  @override
  String watchDirectFailed(WatchDirectFailure failure) => switch (failure) {
    WatchDirectFailure.outdated =>
      '${_say('Dein', 'Ihr')} Server braucht dafür zuerst eine Aktualisierung. Bis dahin nutzt die Watch weiter das iPhone.',
    WatchDirectFailure.watch =>
      'Das iPhone erreicht die Watch nicht. ${_say('Öffne', 'Öffnen Sie')} Hub auf der Watch und ${_say('halte', 'halten Sie')} sie in die Nähe. $_again',
    WatchDirectFailure.address =>
      'Die Watch erreicht ${_say('deinen', 'Ihren')} Server nicht unter seiner öffentlichen Adresse. ${_say('Prüfe', 'Prüfen Sie')}, ob die Adresse auch unterwegs funktioniert und mit https beginnt. $_again',
    WatchDirectFailure.later =>
      'Das iPhone erreicht die Watch nicht. Sie schaltet das aus, sobald Hub dort wieder in der Nähe des iPhone geöffnet ist. Um den Zugriff sofort zu beenden, ${_say('beende', 'beenden Sie')} „Stube on Apple Watch“ unter „$sessions“.',
    WatchDirectFailure.refused =>
      '${_say('Dein', 'Ihr')} Server oder die Watch hat es nicht erlaubt. $_again',
  };
  @override
  String get turnOn => 'Einschalten';
  @override
  String get turnOff => 'Ausschalten';
  @override
  String get signInAgain => 'Neu anmelden';
  @override
  String get connecting => 'Wird verbunden';
  @override
  String get sessions => 'Sitzungen und Geräte';
  @override
  String get checkingSessions => 'Sitzungen werden geprüft';
  @override
  String get sessionsDenied => _say(
    'Kein Zugriff. Prüfe dein Konto und lade neu.',
    'Kein Zugriff. Prüfen Sie Ihr Konto und laden Sie neu.',
  );
  @override
  String get sessionsNotLoaded =>
      '${_say('Deine', 'Ihre')} Sitzungen konnten nicht geprüft werden. ${_say('Lade neu, um zu sehen, welche noch angemeldet sind.', 'Laden Sie neu, um zu sehen, welche noch angemeldet sind.')}';
  @override
  String get noSessions => 'Keine aktiven Sitzungen gefunden.';
  @override
  String get thisDevice => 'Dieses Gerät';
  @override
  String signedIn(String when) => 'Angemeldet am $when';
  @override
  String get signOut => 'Abmelden';
  @override
  String signOutOf(String client, String when) =>
      'Von $client abmelden, angemeldet seit $when';
  @override
  String signOutQuestion(String client, String when) =>
      'Von $client abmelden? Angemeldet seit $when.';
  @override
  String moment(String date, String time) => '$date, $time';
  @override
  String confirmSignOut([String? what]) =>
      what == null ? 'Jetzt abmelden' : 'Bestätigen: $what';
  @override
  String get reload => 'Neu laden';
}

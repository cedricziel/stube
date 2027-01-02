import '../files_link.dart';
import 'devices_texts.dart';
import 'devices_texts_de.dart';
import 'hub_texts.dart';
import 'list_share_texts.dart';
import 'list_share_texts_de.dart';
import 'mac_texts.dart';
import 'mac_texts_de.dart';
import 'members_texts.dart';
import 'members_texts_de.dart';
import 'tasks_texts.dart';
import 'tasks_texts_de.dart';
import 'transfers_texts.dart';
import 'transfers_texts_de.dart';

/// Hub in German with "du".
class GermanHubTexts extends HubTexts {
  /// Creates the texts.
  const GermanHubTexts();

  @override
  MembersTexts get members => const GermanMembersTexts();
  @override
  DevicesTexts get devices => const GermanDevicesTexts();
  @override
  MacTexts get mac => const GermanMacTexts();
  @override
  TransfersTexts get transfers => const GermanTransfersTexts();
  @override
  String copyValue(String label) => '$label kopieren';
  @override
  String valueCopied(String label) => '$label kopiert';
  @override
  String valueNotCopied(String label) => 'Das Kopieren hat nicht geklappt.';
  @override
  TasksTexts get tasksTexts => const GermanTasksTexts();
  @override
  ListShareTexts get listShare => const GermanListShareTexts();
  @override
  String get welcome =>
      'Die Dateien und Apps deiner Familie, auf eurem eigenen Server zu Hause.';
  @override
  String get loading => 'Wird geladen';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get notPrivate =>
      'Stube Hub kann deine Anmeldung nicht aus den Backups dieses Geräts heraushalten und speichert sie deshalb hier nicht. Es wurde nichts gespeichert.';
  @override
  String get notStarted =>
      'Stube Hub konnte nicht starten. Es wurde nichts geändert. Versuche es noch einmal.';
  @override
  String get accountsUnreadable =>
      'Stube Hub kann die Konten auf diesem Gerät gerade nicht lesen. Es wurde nichts geändert. Versuche es noch einmal.';
  @override
  String get accountUnavailable =>
      'Ein Konto auf diesem Gerät lässt sich gerade nicht verwenden. Es wurde nichts entfernt. Versuche es noch einmal.';
  @override
  String get signInAgain => 'Melde dich noch einmal an, um weiterzumachen.';
  @override
  String get signInAgainForApps =>
      'Melde dich noch einmal an, damit Stube Hub deine Apps lesen kann.';
  @override
  String leftHousehold(String household) =>
      'Du hast „$household“ verlassen. $signInAgain';
  @override
  String get signedOutDataLeft =>
      'Du bist abgemeldet, aber einige gespeicherte Daten konnten nicht von diesem Gerät entfernt werden.';
  @override
  String get webDataLeft =>
      'Die Anmeldedaten der Webseiten konnten noch nicht von diesem Gerät entfernt werden. Stube Hub versucht es wieder.';
  @override
  String signOutOf(String address) => 'Von $address abmelden?';
  @override
  String get signOutMeaning =>
      'Stube Hub vergisst deine Anmeldung auf diesem Gerät. Deine Daten bleiben auf dem Server.';
  @override
  String unsavedNotes(int count) =>
      'Text in ${count == 1 ? '1 Notiz' : '$count Notizen'} ist nur auf diesem Gerät. Beim Abmelden wird er gelöscht.';
  @override
  String unsavedElsewhere(int count) =>
      '${count == 1 ? '1 Notiz ist' : '$count Notizen sind'} in einem anderen Haushalt. Wechsle zuerst dorthin, um den Text zu speichern.';
  @override
  String get saveFirst => 'Erst speichern';
  @override
  String get signOutAndDelete => 'Abmelden und löschen';
  @override
  String get unsavedTextLeft =>
      'Du bist abgemeldet, aber der ungespeicherte Text deiner Notizen konnte nicht von diesem Gerät gelöscht werden. Melde dich noch einmal an und ab, um ihn zu löschen.';
  @override
  String get settingsOfYou => 'Du';
  @override
  String get settingsOfHome => 'Dieses Zuhause';
  @override
  String get settingsOfApp => 'Stube';
  @override
  String get signedInUnnamed => 'Du bist angemeldet';
  @override
  String signedInAs(String name) => 'Angemeldet als $name';
  @override
  String get signingOut => 'Abmeldung läuft …';
  @override
  String get signOutBusy =>
      'Die Abmeldung war nicht möglich, weil dieses Konto gerade verwendet wird. Du bist noch angemeldet. Versuche es noch einmal.';
  @override
  String get signOutKeptSignIn =>
      'Deine Anmeldung konnte nicht von diesem Gerät entfernt werden. Melde dich noch einmal ab.';
  @override
  String get signOutUnfinished =>
      'Die Abmeldung wurde nicht fertig. Vielleicht bist du noch angemeldet. Versuche es noch einmal.';
  @override
  String copyAddress(String? app) =>
      app == null ? 'Serveradresse kopieren' : 'Adresse von $app kopieren';
  @override
  String addressCopied({required bool app}) =>
      app ? 'Adresse der App kopiert' : 'Serveradresse kopiert';
  @override
  String addressNotCopied({required bool app}) => app
      ? 'Die Adresse der App konnte nicht kopiert werden.'
      : 'Die Serveradresse konnte nicht kopiert werden.';
  @override
  String shareAddress(String? app) =>
      app == null ? 'Serveradresse teilen' : 'Adresse von $app teilen';
  @override
  String get shareNotOpened =>
      'Das Teilen konnte nicht geöffnet werden. Versuche es noch einmal.';
  @override
  String get household => 'Haushalt';
  @override
  String get householdLoading => 'Wird geladen …';
  @override
  String get householdUnknown => 'Unbekannt';
  @override
  String get chooseHousehold => 'Anderen Haushalt wählen';
  @override
  String get switchHousehold => 'Haushalt wechseln';
  @override
  String get filterHouseholds => 'Haushalte filtern';
  @override
  String get clearHouseholdFilter => 'Filter leeren';
  @override
  String get noMatchingHouseholds => 'Kein Haushalt passt dazu';
  @override
  String get currentHousehold => 'Aktuell';
  @override
  String get refreshHouseholds => 'Haushalte neu laden';
  @override
  String get householdsNotLoaded =>
      'Deine Haushalte konnten nicht geladen werden.';
  @override
  String get signInOnceMore => 'Noch einmal anmelden';
  @override
  String get householdMembers => 'Mitglieder des Haushalts';
  @override
  String get peopleAndRoles => 'Personen und Rollen';
  @override
  String noLongerMember(String household) =>
      'Du bist kein Mitglied von „$household“ mehr. Der Haushalt wurde aus deiner Liste entfernt.';
  @override
  String householdNeedsSignIn(String household) =>
      'Um „$household“ zu öffnen, melde dich noch einmal an.';
  @override
  String householdNotSwitched(String household) =>
      'Der Wechsel zu „$household“ hat nicht funktioniert.';
  @override
  String stillIn(String household) => 'Du bist weiter in „$household“.';
  @override
  String get apps => 'Apps';
  @override
  String appsOn(int count) => '$count eingeschaltet';
  @override
  String get searchHousehold => 'Im Haushalt suchen';
  @override
  String get files => 'Dateien';
  @override
  String get photos => 'Fotos';
  @override
  String get music => 'Musik';
  @override
  String get tasks => 'Aufgaben';
  @override
  String get calendar => 'Kalender';
  @override
  String get contacts => 'Kontakte';
  @override
  String both(String first, String last) => '$first und $last';
  @override
  String get sessions => 'Sitzungen und Geräte';
  @override
  String get sessionsMeaning =>
      'Anmeldungen prüfen oder ein anderes Gerät abmelden';
  @override
  String get offlineFolder => 'Offline-Ordner';
  @override
  String get offlineFolderMeaning =>
      'Eine private Kopie auf diesem Mac behalten';
  @override
  String get checkedCopy => 'Geprüfte Kopie eines Ordners';
  @override
  String get checkedCopyMeaning =>
      'Eine neue Kopie vom Server speichern und prüfen';
  @override
  String get openLink => 'Link öffnen';
  @override
  String openLinkMeaning({required bool files}) => files
      ? 'Adresse einer App, eines Ordners oder einer Datei'
      : 'Adresse einer App';
  @override
  String get backups => 'Backups';
  @override
  String get backupStatusFailed =>
      'Der Stand der Backups konnte nicht geladen werden.';
  @override
  String get backupStatusAgain => 'Serverstatus neu laden';
  @override
  String get noBackup => 'Noch kein Backup verzeichnet';
  @override
  String get noBackupAdvice =>
      'Prüfe, ob geplante Backups eingeschaltet sind und ein getrennter Speicher angeschlossen ist.';
  @override
  String get noGoodBackup => 'Noch kein gelungenes Backup verzeichnet.';
  @override
  String lastGoodBackup(String when) => 'Letztes gelungenes Backup: $when';
  @override
  String lastUpdateCopied(String when) =>
      'Letztes Update: $when. Vorher wurde eine Kopie der Datenbank gemacht.';
  @override
  String lastUpdateNoDestination(String when) =>
      'Das letzte Update ($when) lief ohne Kopie der Datenbank, weil kein Ziel für Backups eingerichtet ist.';
  @override
  String lastUpdateNoStep(String when) =>
      'Das letzte Update ($when) lief ohne den Schritt, der vorher eine Kopie der Datenbank macht. Die Anleitung zu Backups beschreibt, wie man ihn einrichtet.';
  @override
  String lastUpdateWithoutCopy(String when, String? reason) =>
      'Achtung: Das letzte Update ($when) lief ohne Kopie der Datenbank, weil sie nicht gemacht werden konnte: ${reason == null ? 'kein Grund verzeichnet' : '„$reason“'}.';
  @override
  String get backupsStopped =>
      'Es werden keine Backups mehr gemacht. Prüfe den Zeitplan und schließe den bisherigen Speicher wieder an.';
  @override
  String get backupFull =>
      'Das Ziel für Backups ist voll. Schaffe dort Platz oder wähle ein anderes Ziel.';
  @override
  String get backupFailed =>
      'Der letzte Versuch ist fehlgeschlagen. Sieh im Protokoll des Backup-Dienstes nach und schließe den bisherigen Speicher vor dem nächsten Versuch wieder an.';
  @override
  String get checkAgain => 'Noch einmal prüfen';
  @override
  String get howToRecover => 'So stellst du Stube wieder her';
  @override
  String get hideRecovery => 'Anleitung ausblenden';
  @override
  String get recoverySteps =>
      'Auch wenn ein Backup als gelungen verzeichnet ist, kann die Kopie inzwischen fehlen. Lass den alten Server ausgeschaltet. Wer den Server betreibt, prüft zuerst auf einem leeren Ersatzserver eine vertrauenswürdige Kopie vollständig und stellt sie dann mit dem getrennt aufbewahrten Schlüssel wieder her. Wenn einer der Schritte fehlschlägt, bleibt der Ersatzserver vom Netz.\n\nSpätere Änderungen gehen verloren. Schließe externe Medien getrennt wieder an. Prüfe Mitglieder, Freigaben und Anmeldungen. Widerrufe wiederhergestellte Sitzungen und App-Passwörter, die nicht mehr gelten sollen, bevor du den Zugang wieder öffnest.';

  @override
  String get home => 'Start';
  @override
  String get settings => 'Einstellungen';
  @override
  String get accountAndSettings => 'Konto und Einstellungen';
  @override
  String get search => 'Suche';
  @override
  String get tasksInProgress => 'Läuft gerade';
  @override
  String returnTo(String app) => 'Zurück zu $app';
  @override
  String turnedOff(String app) => 'Die App $app wurde ausgeschaltet';
  @override
  String switchedTo(String household) => 'Jetzt bei „$household“';
  @override
  String switchedWithDataLeft(String household) =>
      'Jetzt bei „$household“. Anmeldedaten von Webseiten des vorherigen Haushalts '
      'konnten noch nicht entfernt werden. Stube Hub versucht es wieder.';
  @override
  String switchingTo(String household) => 'Wechsel zu „$household“ …';
  @override
  String notifications(int unread) =>
      unread < 1 ? 'Mitteilungen' : 'Mitteilungen, $unread ungelesen';
  @override
  String notificationsOver(int count) =>
      'Mitteilungen, mehr als $count ungelesen';
  @override
  String greeting(int hour, String name) => _named(switch (hour) {
    < 12 => 'Guten Morgen',
    < 18 => 'Guten Tag',
    _ => 'Guten Abend',
  }, name);
  @override
  String get noApps => 'Für diesen Haushalt ist keine App eingeschaltet.';
  @override
  String get today => 'Heute';
  @override
  String todayLine(int events, int tasks, {required bool overdue}) {
    final parts = [
      if (events > 0)
        '${upToNine(events)} ${events == 1 ? 'Termin' : 'Termine'}',
      if (tasks > 0)
        '${upToNine(tasks)} ${tasks == 1 ? 'Aufgabe' : 'Aufgaben'} '
            '${overdue ? 'überfällig' : 'fällig'}',
    ];
    return 'Heute: ${parts.join(', ')}';
  }

  @override
  String todayMore(int count, String app) => 'Noch $count in $app';
  @override
  String get allDay => 'Ganztägig';
  @override
  String until(String time) => 'Bis $time';
  @override
  String get birthday => 'Geburtstag';
  @override
  String get untitledEvent => 'Termin ohne Titel';
  @override
  String get overdue => 'Überfällig';
  @override
  String get dueToday => 'Heute fällig';
  @override
  String get assignedToNobody => 'niemand eingetragen';
  @override
  String get recentFiles => 'Mach weiter, wo du warst';
  @override
  String get ownFiles => 'Eigene Dateien';
  @override
  String filesOf(String? owner) =>
      owner == null ? 'Geteilte Dateien' : 'Dateien von $owner';
  @override
  String changed(String age) => 'Geändert · $age';
  @override
  String ago(Duration gap) => switch (gap) {
    Duration(inMinutes: < 1) => 'gerade eben',
    Duration(inHours: < 1, :final inMinutes) => 'vor $inMinutes Min.',
    Duration(inDays: < 1, :final inHours) => 'vor $inHours Std.',
    Duration(:final inDays) => 'vor $inDays ${inDays == 1 ? 'Tag' : 'Tagen'}',
  };
  @override
  String dateIn(String date, int year) => '$date $year';
  @override
  String newPhotos(String? person) =>
      person == null ? 'Neue Fotos' : 'Neue Fotos von $person';
  @override
  String newIn(int count, String album) => '$count neu in $album';
  @override
  String get openAlbum => 'Album öffnen';

  @override
  String get runsNative => 'Nativ';
  @override
  String get runsWeb => 'Web';
  @override
  String get runsInBrowser => 'Browser';
  @override
  String appDetails(String mode, String version) => '$mode · Version $version';
  @override
  String get appList => 'Apps';
  @override
  String get refreshApps => 'Apps neu laden';
  @override
  String get refreshingApps => 'Apps werden neu geladen';
  @override
  String get noAppsOn => 'Keine App ist eingeschaltet';
  @override
  String get noAppsOnMeaning =>
      'Hier erscheinen die Apps, die dein Haushalt einschaltet.';
  @override
  String get filterApps => 'Apps filtern';
  @override
  String get clearAppFilter => 'Filter leeren';
  @override
  String get noMatchingApps => 'Keine App passt dazu';
  @override
  String get offForHousehold => 'In diesem Haushalt ausgeschaltet';
  @override
  String get turnOn => 'Einschalten';
  @override
  String turnOnApp(String app) => '$app einschalten';
  @override
  String turnOnDenied(String app) =>
      'Du kannst $app nicht einschalten. Bitte die Haushaltsleitung oder einen Admin darum.';
  @override
  String turnOnWaits(String app) =>
      'Die Daten von $app werden noch gelöscht. Schalte die App danach ein.';
  @override
  String turnOnFailed(String app) =>
      'Die App $app konnte nicht eingeschaltet werden. Versuche es noch einmal.';
  @override
  String get openInHub => 'In Hub öffnen';
  @override
  String openAppInHub(String app) => '$app in Hub öffnen';
  @override
  String get openInBrowser => 'Im Browser öffnen';
  @override
  String openAppInBrowser(String app) => '$app im Browser öffnen';
  @override
  String notOpenedInBrowser(String app) =>
      'Die App $app konnte nicht im Browser geöffnet werden.';
  @override
  String tryAgainWith(String app) => '$app noch einmal versuchen';
  @override
  String get opensInBrowser => 'Öffnet sich in deinem Browser.';
  @override
  String get itOpensInBrowser => 'Die App öffnet sich in deinem Browser.';
  @override
  String get browserIsSeparate =>
      'Dein Browser hat eine eigene Anmeldung und ist vielleicht in einem anderen Haushalt als Hub. Prüfe dort den Haushalt, bevor du etwas hinzufügst oder änderst.';
  @override
  String get copyShortcut => 'Kurzbefehl-Link kopieren';
  @override
  String copyShortcutFor(String app) => 'Kurzbefehl-Link für $app kopieren';
  @override
  String get shortcutCopied => 'Kurzbefehl-Link kopiert';
  @override
  String get shortcutNotCopied =>
      'Der Kurzbefehl-Link konnte nicht kopiert werden.';
  @override
  String openingApp(String app) => 'Die App $app wird geöffnet …';
  @override
  String appNotOpened(String app) => 'Die App $app wurde nicht geöffnet';
  @override
  String appCannotOpen(String app) =>
      'Die App $app konnte nicht geöffnet werden';
  @override
  String get webSignInDiffers =>
      'Die Anmeldung für Webseiten auf diesem Gerät gehört zu einem anderen Konto oder Haushalt als Hub. Deshalb wurde nichts geladen.';
  @override
  String get answerDiffers =>
      'Der Server hat für ein anderes Konto oder einen anderen Haushalt geantwortet, als in Hub angemeldet ist. Deshalb wurde nichts geladen.';
  @override
  String get checkConnection =>
      'Prüfe deine Verbindung und versuche es noch einmal.';
  @override
  String appSignInEnded(String app) =>
      'Deine Anmeldung für $app ist abgelaufen.';
  @override
  String appAddedLater(String app) =>
      'Du hast dich angemeldet, bevor es die App $app gab. Melde dich noch einmal an, um sie zu verwenden.';
  @override
  String noAccess(String app) => 'Kein Zugriff auf $app';
  @override
  String noAccessMeaning(String app) =>
      'Du hast in diesem Haushalt keinen Zugriff auf $app. Bitte einen Admin des Haushalts darum.';
  @override
  String appNotInHub(String app) =>
      'Die App $app gibt es auf diesem Server nicht für Hub.';
  @override
  String appNotOffered(String app) =>
      'Dieser Server bietet diesem Haushalt die App $app nicht an.';
  @override
  String appNeedsUpdate(String app) =>
      'Die App $app braucht eine neuere Version von Hub.';
  @override
  String appClosed(String app) => 'Die App $app wurde geschlossen';
  @override
  String get webSessionEnded => 'Die Anmeldung der Webseite ist abgelaufen.';
  @override
  String get oldWebDataLeft =>
      'Frühere Anmeldedaten von Webseiten konnten noch nicht von diesem Gerät entfernt werden. Deshalb wurde nichts geladen.';
  @override
  String get lastPageOpen =>
      'Die vorige Seite ist noch nicht geschlossen. Deshalb wurde nichts geladen.';
  @override
  String get noWebView => 'Hub konnte keine Webseite anzeigen.';

  @override
  String get notificationSettings => 'Einstellungen für Mitteilungen';
  @override
  String get chooseNotifications => 'Mitteilungen wählen';
  @override
  String get loadingNotifications => 'Mitteilungen werden geladen';
  @override
  String get notificationsNotLoaded =>
      'Die Mitteilungen konnten nicht geladen werden';
  @override
  String get moreNotificationsNotLoaded =>
      'Weitere Mitteilungen konnten nicht geladen werden.';
  @override
  String get notificationsNotRefreshed =>
      'Die Liste konnte nicht aktualisiert werden und ist vielleicht veraltet.';
  @override
  String get markAllRead => 'Alle als gelesen markieren';
  @override
  String get notMarkedRead =>
      'Die Mitteilungen konnten nicht als gelesen markiert werden.';
  @override
  String get noNotifications => 'Keine Mitteilungen';
  @override
  String get showMore => 'Mehr anzeigen';
  @override
  String fromPerson(String name) => 'Von $name';
  @override
  String get fromFormerMember => 'Von einem früheren Mitglied';
  @override
  String get unread => 'Ungelesen';
  @override
  String dismiss(String notice) => 'Entfernen: $notice';
  @override
  String get notDismissed => 'Die Mitteilung konnte nicht entfernt werden.';
  @override
  String get noLongerAvailable => 'Das ist nicht mehr verfügbar.';
  @override
  String get notOpened =>
      'Das konnte nicht geöffnet werden. Versuche es noch einmal.';
  @override
  String get loadingNotificationSettings =>
      'Einstellungen für Mitteilungen werden geladen';
  @override
  String get notificationSettingsNotLoaded =>
      'Die Einstellungen für Mitteilungen konnten nicht geladen werden';
  @override
  String get settingNotChanged =>
      'Die Einstellung konnte nicht geändert werden.';
  @override
  String get nothingToSwitch => 'Noch nichts zum Einstellen';
  @override
  String get notifyAbout => 'Worüber möchtest du informiert werden?';
  @override
  String get searchWords => 'Suchbegriffe';
  @override
  String get startSearch => 'Suchen';
  @override
  String get notSearched => 'Der Haushalt konnte nicht durchsucht werden';
  @override
  String get resultNotOpened => 'Das Ergebnis konnte nicht geöffnet werden.';
  @override
  String get someResultsElsewhere =>
      'Einige Ergebnisse lassen sich nicht in Hub öffnen.';
  @override
  String get nextResults => 'Weitere Ergebnisse';
  @override
  String get noMatches => 'Keine Treffer';
  @override
  String get privatePlace => 'Privat';
  @override
  String get untitled => 'Ohne Titel';
  @override
  String get note => 'Notiz';
  @override
  String get taskList => 'Liste';
  @override
  String get album => 'Album';
  @override
  String get person => 'Person';
  @override
  String get track => 'Titel';
  @override
  String get artist => 'Interpret';
  @override
  String get appsNotLoaded => 'Deine Apps konnten nicht geladen werden';
  @override
  String get appsNotRefreshed =>
      'Deine Apps konnten nicht aktualisiert werden.';
  @override
  String get openOfflineFolder => 'Offline-Ordner öffnen';
  @override
  String get endedFolder => 'Der vorherige Ordner wird nicht mehr abgeglichen';
  @override
  String endedFolderValue(String name) =>
      'Der Abgleich wurde auf diesem Mac oder von einem anderen Gerät beendet. '
      'Vorheriger Ordner: Hub-Dokumente / $name. '
      'Änderungen dort bleiben auf diesem Mac. '
      'Für einen neuen Abgleich eine neue private Kopie erstellen.';

  @override
  String get sharedTooLong =>
      'Der geteilte Text ist zu lang. Füge nur den Link ein.';
  @override
  String get link => 'Link';
  @override
  String get clearLink => 'Link leeren';
  @override
  String get useLinkOnly => 'Nur den Link verwenden';
  @override
  String get opening => 'Wird geöffnet …';
  @override
  String get reviewShortcut => 'Kurzbefehl prüfen';
  @override
  String get open => 'Öffnen';
  @override
  String fileOrFolder({required bool folder}) => folder ? 'Ordner' : 'Datei';
  @override
  String get linkNotOpened =>
      'Der Link konnte nicht geöffnet werden. Versuche es noch einmal.';
  @override
  String get linkNotInBrowser =>
      'Der Link konnte nicht im Browser geöffnet werden.';
  @override
  String get linkNotForHub =>
      'Diesen Link kann Hub nicht öffnen. Öffne ihn noch einmal dort, wo du ihn bekommen hast.';
  @override
  String get linkInOtherHousehold =>
      'Öffne den Link noch einmal im aktuellen Haushalt.';
  @override
  String get appHasNoTab =>
      'Diese App hat keinen Tab in Hub. Sieh unter Einstellungen → Apps nach.';
  @override
  String get noMusicHere => 'Musik ist in diesem Haushalt nicht verfügbar.';
  @override
  String get pasteAppAddress =>
      'Füge die Adresse einer App aus Einstellungen → Apps auf diesem Server ein.';
  @override
  String get noFilesHere =>
      'Hub kann diesen Link nicht öffnen. Die App Dateien ist hier nicht verfügbar.';
  @override
  String linkIntro({
    required String host,
    required bool shared,
    required bool files,
    required bool photos,
    required bool music,
  }) => shared
      ? 'Eine andere App hat das geteilt. Prüfe, ob es ${_linkKinds('ein', files: files, photos: photos, music: music)} auf $host ist, und öffne es dann.'
      : 'Füge ${_linkKinds('einen', files: files, photos: photos, music: music)} auf $host ein.';
  @override
  String linkRefused(
    FilesLinkRefusal refusal, {
    required String host,
    String? household,
    bool pasted = true,
  }) => switch (refusal) {
    FilesLinkRefusal.empty =>
      pasted
          ? 'Füge zuerst die Adresse einer App oder einen Link aus Dateien ein.'
          : _noWebAddress,
    FilesLinkRefusal.notALink =>
      pasted
          ? 'Das ist kein Weblink. Füge einen einzelnen, vollständigen Link ein.'
          : _noWebAddress,
    FilesLinkRefusal.unsafe =>
      'Dieser Link kann nicht geöffnet werden: Er enthält Anmeldedaten oder wird anders aufgerufen als $host. Kopiere ihn noch einmal aus Dateien.',
    FilesLinkRefusal.notFiles => 'Hub kann diesen Link nicht öffnen. Verwende einen Link zu einem Ordner oder einer Datei.',
    FilesLinkRefusal.notCanonical => 'Das ist kein Link zu einem Ordner oder einer Datei, den Hub öffnen kann. Kopiere ihn noch einmal aus der Adresszeile von Dateien.',
    FilesLinkRefusal.denied =>
      'Du hast ${_inHousehold(household)} keinen Zugriff auf Dateien. Bitte einen Admin des Haushalts darum.',
    FilesLinkRefusal.notFound =>
      'Dieser Ordner oder diese Datei ist ${_inHousehold(household)} nicht verfügbar. Vielleicht wurde der Inhalt gelöscht oder nicht mit dir geteilt, oder er gehört zu einem anderen Haushalt.',
    FilesLinkRefusal.unavailable => 'Der Link konnte nicht geprüft werden. Prüfe deine Verbindung und versuche es noch einmal.',
    FilesLinkRefusal.signInAgain =>
      'Deine Anmeldung ist abgelaufen. Melde dich noch einmal an.',
    FilesLinkRefusal.otherServer =>
      'Dieser Link gehört zu einem anderen Server. Hub öffnet nur Links zu $host.',
    FilesLinkRefusal.filesOff =>
      'Die App Dateien ist ${_inHousehold(household)} nicht eingeschaltet.',
    FilesLinkRefusal.filesUnsupported => 'Die App Dateien auf diesem Server kann diesen Link noch nicht in Hub öffnen.',
  };
}

/// Hub in German with "Sie": only the texts that differ.
class FormalGermanHubTexts extends GermanHubTexts {
  /// Creates the texts.
  const FormalGermanHubTexts();

  @override
  MembersTexts get members => const GermanMembersTexts(formal: true);
  @override
  DevicesTexts get devices => const GermanDevicesTexts(formal: true);
  @override
  MacTexts get mac => const GermanMacTexts(formal: true);
  @override
  TransfersTexts get transfers => const GermanTransfersTexts(formal: true);
  @override
  TasksTexts get tasksTexts => const FormalGermanTasksTexts();
  @override
  ListShareTexts get listShare => const GermanListShareTexts(formal: true);
  @override
  String get welcome =>
      'Die Dateien und Apps Ihrer Familie, auf Ihrem eigenen Server zu Hause.';
  @override
  String get notPrivate =>
      'Stube Hub kann Ihre Anmeldung nicht aus den Backups dieses Geräts heraushalten und speichert sie deshalb hier nicht. Es wurde nichts gespeichert.';
  @override
  String get notStarted =>
      'Stube Hub konnte nicht starten. Es wurde nichts geändert. Versuchen Sie es noch einmal.';
  @override
  String get accountsUnreadable =>
      'Stube Hub kann die Konten auf diesem Gerät gerade nicht lesen. Es wurde nichts geändert. Versuchen Sie es noch einmal.';
  @override
  String get accountUnavailable =>
      'Ein Konto auf diesem Gerät lässt sich gerade nicht verwenden. Es wurde nichts entfernt. Versuchen Sie es noch einmal.';
  @override
  String get signInAgain =>
      'Melden Sie sich noch einmal an, um weiterzumachen.';
  @override
  String get signInAgainForApps =>
      'Melden Sie sich noch einmal an, damit Stube Hub Ihre Apps lesen kann.';
  @override
  String leftHousehold(String household) =>
      'Sie haben „$household“ verlassen. $signInAgain';
  @override
  String get signedOutDataLeft =>
      'Sie sind abgemeldet, aber einige gespeicherte Daten konnten nicht von diesem Gerät entfernt werden.';
  @override
  String get signOutMeaning =>
      'Stube Hub vergisst Ihre Anmeldung auf diesem Gerät. Ihre Daten bleiben auf dem Server.';
  @override
  String unsavedElsewhere(int count) =>
      '${count == 1 ? '1 Notiz ist' : '$count Notizen sind'} in einem anderen Haushalt. Wechseln Sie zuerst dorthin, um den Text zu speichern.';
  @override
  String get unsavedTextLeft =>
      'Sie sind abgemeldet, aber der ungespeicherte Text Ihrer Notizen konnte nicht von diesem Gerät gelöscht werden. Melden Sie sich noch einmal an und ab, um ihn zu löschen.';
  @override
  String get settingsOfYou => 'Sie';
  @override
  String get signedInUnnamed => 'Sie sind angemeldet';
  @override
  String get signOutBusy =>
      'Die Abmeldung war nicht möglich, weil dieses Konto gerade verwendet wird. Sie sind noch angemeldet. Versuchen Sie es noch einmal.';
  @override
  String get signOutKeptSignIn =>
      'Ihre Anmeldung konnte nicht von diesem Gerät entfernt werden. Melden Sie sich noch einmal ab.';
  @override
  String get signOutUnfinished =>
      'Die Abmeldung wurde nicht fertig. Vielleicht sind Sie noch angemeldet. Versuchen Sie es noch einmal.';
  @override
  String get shareNotOpened =>
      'Das Teilen konnte nicht geöffnet werden. Versuchen Sie es noch einmal.';
  @override
  String get householdsNotLoaded =>
      'Ihre Haushalte konnten nicht geladen werden.';
  @override
  String noLongerMember(String household) =>
      'Sie sind kein Mitglied von „$household“ mehr. Der Haushalt wurde aus Ihrer Liste entfernt.';
  @override
  String householdNeedsSignIn(String household) =>
      'Um „$household“ zu öffnen, melden Sie sich noch einmal an.';
  @override
  String stillIn(String household) => 'Sie sind weiter in „$household“.';
  @override
  String get noBackupAdvice =>
      'Prüfen Sie, ob geplante Backups eingeschaltet sind und ein getrennter Speicher angeschlossen ist.';
  @override
  String get backupsStopped =>
      'Es werden keine Backups mehr gemacht. Prüfen Sie den Zeitplan und schließen Sie den bisherigen Speicher wieder an.';
  @override
  String get backupFull =>
      'Das Ziel für Backups ist voll. Schaffen Sie dort Platz oder wählen Sie ein anderes Ziel.';
  @override
  String get backupFailed =>
      'Der letzte Versuch ist fehlgeschlagen. Sehen Sie im Protokoll des Backup-Dienstes nach und schließen Sie den bisherigen Speicher vor dem nächsten Versuch wieder an.';
  @override
  String get howToRecover => 'So stellen Sie Stube wieder her';
  @override
  String get recoverySteps =>
      'Auch wenn ein Backup als gelungen verzeichnet ist, kann die Kopie inzwischen fehlen. Lassen Sie den alten Server ausgeschaltet. Wer den Server betreibt, prüft zuerst auf einem leeren Ersatzserver eine vertrauenswürdige Kopie vollständig und stellt sie dann mit dem getrennt aufbewahrten Schlüssel wieder her. Wenn einer der Schritte fehlschlägt, bleibt der Ersatzserver vom Netz.\n\nSpätere Änderungen gehen verloren. Schließen Sie externe Medien getrennt wieder an. Prüfen Sie Mitglieder, Freigaben und Anmeldungen. Widerrufen Sie wiederhergestellte Sitzungen und App-Passwörter, die nicht mehr gelten sollen, bevor Sie den Zugang wieder öffnen.';

  @override
  String get recentFiles => 'Machen Sie weiter, wo Sie waren';

  @override
  String get noAppsOnMeaning =>
      'Hier erscheinen die Apps, die Ihr Haushalt einschaltet.';
  @override
  String turnOnDenied(String app) =>
      'Sie können $app nicht einschalten. Bitten Sie die Haushaltsleitung oder einen Admin darum.';
  @override
  String turnOnWaits(String app) =>
      'Die Daten von $app werden noch gelöscht. Schalten Sie die App danach ein.';
  @override
  String turnOnFailed(String app) =>
      'Die App $app konnte nicht eingeschaltet werden. Versuchen Sie es noch einmal.';
  @override
  String get opensInBrowser => 'Öffnet sich in Ihrem Browser.';
  @override
  String get itOpensInBrowser => 'Die App öffnet sich in Ihrem Browser.';
  @override
  String get browserIsSeparate =>
      'Ihr Browser hat eine eigene Anmeldung und ist vielleicht in einem anderen Haushalt als Hub. Prüfen Sie dort den Haushalt, bevor Sie etwas hinzufügen oder ändern.';
  @override
  String get checkConnection =>
      'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.';
  @override
  String appSignInEnded(String app) =>
      'Ihre Anmeldung für $app ist abgelaufen.';
  @override
  String appAddedLater(String app) =>
      'Sie haben sich angemeldet, bevor es die App $app gab. Melden Sie sich noch einmal an, um sie zu verwenden.';
  @override
  String noAccessMeaning(String app) =>
      'Sie haben in diesem Haushalt keinen Zugriff auf $app. Bitten Sie einen Admin des Haushalts darum.';

  @override
  String get notOpened =>
      'Das konnte nicht geöffnet werden. Versuchen Sie es noch einmal.';
  @override
  String get notifyAbout => 'Worüber möchten Sie informiert werden?';
  @override
  String get appsNotLoaded => 'Ihre Apps konnten nicht geladen werden';
  @override
  String get appsNotRefreshed => 'Ihre Apps konnten nicht aktualisiert werden.';

  @override
  String get sharedTooLong =>
      'Der geteilte Text ist zu lang. Fügen Sie nur den Link ein.';
  @override
  String get linkNotOpened =>
      'Der Link konnte nicht geöffnet werden. Versuchen Sie es noch einmal.';
  @override
  String get linkNotForHub =>
      'Diesen Link kann Hub nicht öffnen. Öffnen Sie ihn noch einmal dort, wo Sie ihn bekommen haben.';
  @override
  String get linkInOtherHousehold =>
      'Öffnen Sie den Link noch einmal im aktuellen Haushalt.';
  @override
  String get appHasNoTab =>
      'Diese App hat keinen Tab in Hub. Sehen Sie unter Einstellungen → Apps nach.';
  @override
  String get pasteAppAddress =>
      'Fügen Sie die Adresse einer App aus Einstellungen → Apps auf diesem Server ein.';
  @override
  String linkIntro({
    required String host,
    required bool shared,
    required bool files,
    required bool photos,
    required bool music,
  }) => shared
      ? 'Eine andere App hat das geteilt. Prüfen Sie, ob es ${_linkKinds('ein', files: files, photos: photos, music: music)} auf $host ist, und öffnen Sie es dann.'
      : 'Fügen Sie ${_linkKinds('einen', files: files, photos: photos, music: music)} auf $host ein.';
  @override
  String linkRefused(
    FilesLinkRefusal refusal, {
    required String host,
    String? household,
    bool pasted = true,
  }) => switch (refusal) {
    FilesLinkRefusal.empty =>
      pasted
          ? 'Fügen Sie zuerst die Adresse einer App oder einen Link aus Dateien ein.'
          : _noWebAddress,
    FilesLinkRefusal.notALink =>
      pasted
          ? 'Das ist kein Weblink. Fügen Sie einen einzelnen, vollständigen Link ein.'
          : _noWebAddress,
    FilesLinkRefusal.unsafe =>
      'Dieser Link kann nicht geöffnet werden: Er enthält Anmeldedaten oder wird anders aufgerufen als $host. Kopieren Sie ihn noch einmal aus Dateien.',
    FilesLinkRefusal.notFiles => 'Hub kann diesen Link nicht öffnen. Verwenden Sie einen Link zu einem Ordner oder einer Datei.',
    FilesLinkRefusal.notCanonical => 'Das ist kein Link zu einem Ordner oder einer Datei, den Hub öffnen kann. Kopieren Sie ihn noch einmal aus der Adresszeile von Dateien.',
    FilesLinkRefusal.denied =>
      'Sie haben ${_inHousehold(household)} keinen Zugriff auf Dateien. Bitten Sie einen Admin des Haushalts darum.',
    FilesLinkRefusal.notFound =>
      'Dieser Ordner oder diese Datei ist ${_inHousehold(household)} nicht verfügbar. Vielleicht wurde der Inhalt gelöscht oder nicht mit Ihnen geteilt, oder er gehört zu einem anderen Haushalt.',
    FilesLinkRefusal.unavailable => 'Der Link konnte nicht geprüft werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
    FilesLinkRefusal.signInAgain =>
      'Ihre Anmeldung ist abgelaufen. Melden Sie sich noch einmal an.',
    _ => super.linkRefused(
      refusal,
      host: host,
      household: household,
      pasted: pasted,
    ),
  };
}

String _named(String greeting, String name) =>
    name.isEmpty ? greeting : '$greeting, $name';

const _noWebAddress =
    'Dieser Link enthält keine Webadresse, die Hub öffnen kann.';

String _inHousehold(String? name) =>
    name == null ? 'in diesem Haushalt' : 'im Haushalt „$name“';

/// What the field for a link takes. [a] is the article of "Link" in the sentence around it.
String _linkKinds(
  String a, {
  required bool files,
  required bool photos,
  required bool music,
}) {
  final shown = [
    if (files) ...['einem Ordner', 'einer Datei'],
    if (photos) ...['einem Foto', 'einem Album'],
    if (music) 'einem Musiktitel',
  ];
  const address = 'eine Adresse aus Einstellungen → Apps';
  if (shown.isEmpty) return address;
  final last = shown.removeLast();
  final list = shown.isEmpty ? last : '${shown.join(', ')} oder $last';
  return '$address oder $a Link zu $list';
}

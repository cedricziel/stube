import 'package:stube_ui/stube_ui.dart' show shownAddress;

import '../account_selection.dart' show SignOutRecoveryStatus;
import '../counts.dart';
import 'backup_words.dart';
import 'backup_words_de.dart';
import 'photos_texts.dart';

/// Photos in German with "du".
class GermanPhotosTexts extends PhotosTexts {
  /// Creates the texts.
  const GermanPhotosTexts();

  @override
  BackupWords get backupWords => const GermanBackupWords();

  @override
  String get welcome =>
      'Die Fotos deiner Familie, auf eurem eigenen Server zu Hause.';
  @override
  String get opening => 'Stube Photos wird geöffnet';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get useDifferentAddress => 'Andere Adresse verwenden';
  @override
  String get notPrivate =>
      'Dein Konto kann auf diesem Gerät gerade nicht privat bleiben. Versuche es noch einmal.';
  @override
  String get noStorage =>
      'Stube Photos kann den Speicher dieses Geräts nicht verwenden. Versuche es noch einmal.';
  @override
  String get signInUnreadable =>
      'Deine gespeicherte Anmeldung konnte auf diesem Gerät nicht gelesen werden. Versuche es noch einmal.';
  @override
  String get choiceUnreadable =>
      'Die gespeicherte Auswahl des Kontos konnte nicht gelesen werden. Versuche es noch einmal, bevor du ein Konto öffnest.';
  @override
  String get accountsBusy =>
      'Deine gespeicherten Konten werden gerade verwendet. Versuche es gleich noch einmal.';
  @override
  String get accountsUnreadable =>
      'Deine gespeicherten Konten konnten auf diesem Gerät nicht gelesen werden. Versuche es noch einmal.';
  @override
  String get someAccountsUnreadable =>
      'Einige gespeicherte Kontodaten auf diesem Gerät konnten nicht gelesen werden.';
  @override
  String get accountUnusable =>
      'Ein gespeichertes Konto auf diesem Gerät lässt sich nicht verwenden. Gib deine Serveradresse ein, um dich wieder anzumelden.';
  @override
  String get accountInUse =>
      'Dein Konto wird gerade verwendet. Versuche es gleich noch einmal.';
  @override
  String get accountNeedsSignIn =>
      'Dieses Konto braucht eine neue Anmeldung, bevor es sich öffnen lässt. Gib seine Serveradresse ein oder öffne ein anderes Konto.';
  @override
  String get signedOut => 'Du wurdest abgemeldet. Melde dich wieder an.';
  @override
  String get signInUnfinished =>
      'Deine letzte Anmeldung wurde nicht fertig. Melde dich noch einmal an.';
  @override
  String get signInUnfinishedServerUnknown =>
      'Deine letzte Anmeldung wurde nicht fertig, und ihr Server ist auf diesem Gerät nicht gespeichert. Gib seine Adresse ein, um dich wieder anzumelden.';
  @override
  String get serverUnknown =>
      'Der Server dieses Kontos ist auf diesem Gerät nicht gespeichert. Gib seine Adresse ein, um dich wieder anzumelden.';
  @override
  String get setupChanged =>
      'Die Anmeldung dieses Servers ist nicht die, bei der du dich angemeldet hast. Deshalb verwendet die App sie nicht. Prüfe die Adresse.';
  @override
  String unreachable(Uri server) =>
      '${shownAddress(server)} ist nicht erreichbar. Prüfe deine Verbindung und versuche es noch einmal.';
  @override
  String notStube(Uri server) =>
      '${shownAddress(server)} hat nicht wie ein Stube-Server geantwortet. In einem öffentlichen WLAN oder hinter einem Proxy melde dich zuerst im Netz an und versuche es dann noch einmal, oder verwende eine andere Adresse.';
  @override
  String setupWrong(Uri server) =>
      'Die Anmeldung von ${shownAddress(server)} war gerade nicht richtig eingerichtet. Versuche es noch einmal oder verwende eine andere Adresse.';
  @override
  String insecure(Uri server) =>
      '${shownAddress(server)} ist nicht sicher. Deshalb verwendet die App diese Adresse nicht.';
  @override
  String notSaved(Uri server) =>
      '${shownAddress(server)} konnte auf diesem Gerät nicht gespeichert werden. Versuche es noch einmal.';
  @override
  String unchecked(Uri server) =>
      '${shownAddress(server)} konnte gerade nicht geprüft werden. Versuche es noch einmal.';
  @override
  String insecureClaim(Uri server) =>
      '${shownAddress(server)} hat auf eine Adresse verwiesen, die nicht sicher ist. Verwende eine andere Adresse.';
  @override
  String get savedHere => 'Auf diesem Gerät gespeichert:';
  @override
  String get claimsNow => 'Der Server nennt jetzt diese Adresse:';
  @override
  String keep(Uri old) => '${shownAddress(old)} behalten';
  @override
  String moved(Uri old, Uri moved) =>
      '${shownAddress(old)} sagt, dass es jetzt unter ${shownAddress(moved)} zu finden ist. Mach nur weiter, wenn du das erwartest.';
  @override
  String accountStays(Uri old, Uri moved) =>
      'Dein Konto auf ${shownAddress(old)} bleibt, wie es ist. Auf ${shownAddress(moved)} meldest du dich neu an.';
  @override
  String kept(Uri old) =>
      '${shownAddress(old)} wurde behalten. Versuche es noch einmal, um den Server zu prüfen, oder verwende eine andere Adresse.';
  @override
  String switchFailed(Uri old, Uri moved) =>
      'Der Wechsel von ${shownAddress(old)} zu ${shownAddress(moved)} hat gerade nicht funktioniert. Versuche es noch einmal.';
  @override
  String movedNotStube(Uri moved) =>
      '${shownAddress(moved)} hat nicht wie ein Stube-Server geantwortet. Es wurde nichts geändert. In einem öffentlichen WLAN oder hinter einem Proxy melde dich zuerst im Netz an und versuche es dann noch einmal, oder verwende eine andere Adresse.';
  @override
  String movedSetupWrong(Uri moved) =>
      'Die Anmeldung von ${shownAddress(moved)} lässt sich nicht verwenden. Es wurde nichts geändert. Verwende eine andere Adresse.';
  @override
  String followed(Uri old, Uri moved) =>
      'Du hast den Wechsel von ${shownAddress(old)} zu ${shownAddress(moved)} gewählt. Melde dich bei ${shownAddress(moved)} an.';
  @override
  String get followsServer => 'Du hast den Wechsel zu diesem Server gewählt.';
  @override
  String dontFollow(Uri server) => 'Nicht zu ${shownAddress(server)} wechseln';
  @override
  String get choiceNotSaved =>
      'Deine Auswahl konnte auf diesem Gerät nicht gespeichert werden. Versuche es noch einmal.';
  @override
  String addedStillMoving(Uri added, String pending) =>
      '${shownAddress(added)} wurde hinzugefügt. Der begonnene Wechsel zu ${shownAddress(Uri.parse(pending))} ist auf diesem Gerät noch gespeichert.';
  @override
  String get unnamedAccount => 'Konto';
  @override
  String get accountLooksAlike =>
      'Dieses Konto sieht genauso aus wie ein anderes gespeichertes Konto und lässt sich nicht unterscheiden.';
  @override
  String accountOn(String who, String server, String? email) =>
      '$who${email == null ? '' : ' ($email)'} auf $server';
  @override
  String get accountUnavailable => 'Dieses Konto ist gerade nicht verfügbar.';
  @override
  String get backup => 'Sicherung';
  @override
  String get removeUnfinishedImports => 'Unfertige Importe entfernen';
  @override
  String get signInAgainForLibrary =>
      'Melde dich wieder an, um deine Fotos zu sehen';
  @override
  String get signInAgainForBackup =>
      'Melde dich wieder an, um die Sicherung fortzusetzen';
  @override
  String otherAccountForBackup(String name) =>
      'Das war ein anderes Konto. Melde dich als $name an, um die Sicherung dieses Geräts fortzusetzen.';
  @override
  String get cancelSignIn => 'Anmeldung abbrechen';
  @override
  String get signOutUnchecked =>
      'Stube hat diese Sitzung beendet, aber Stube Photos konnte einen Teil der gespeicherten Anmeldung auf diesem Gerät nicht prüfen oder entfernen. Wähle ein Konto oder melde dich wieder an.';
  @override
  String signOut(SignOutRecoveryStatus status) => switch (status) {
    SignOutRecoveryStatus.completed => 'Du bist auf diesem Gerät abgemeldet. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.revocationUnconfirmed => 'Du bist auf diesem Gerät abgemeldet, aber Stube konnte nicht bestätigen, dass die Sitzung beendet ist. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.revokedSecret => 'Stube hat diese Sitzung beendet, aber ein Teil der gespeicherten Anmeldung konnte nicht von diesem Gerät entfernt werden. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.record => 'Die Sitzung ist beendet, aber Stube Photos konnte das Konto nicht vollständig von diesem Gerät entfernen. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.cache => 'Die Sitzung ist beendet, aber Stube Photos konnte die Kopien zum Ansehen nicht vollständig entfernen. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.pending || SignOutRecoveryStatus.interrupted => 'Die Abmeldung wurde vielleicht nicht fertig. Wähle ein Konto oder melde dich wieder an.',
    SignOutRecoveryStatus.secret => 'Das Konto ist vielleicht noch angemeldet. Wähle es, um dich noch einmal abzumelden, oder wähle ein anderes Konto.',
  };
  @override
  String open(String who, String server, String? email) =>
      '$who${email == null ? '' : ' ($email)'} auf $server öffnen';
  @override
  String openSignedIn(String who, String server, String? email) =>
      '$who${email == null ? '' : ' ($email)'} öffnen (schon auf $server angemeldet)';
  @override
  String get signOutQuestion => 'Von Stube Photos abmelden?';
  @override
  String get settings => 'Einstellungen';

  @override
  String get signedIn => 'Angemeldet';

  @override
  String get photoBackup => 'Fotosicherung';

  @override
  String get whatIsBackedUp => 'Was gesichert ist und wann';

  @override
  String get sharedPhotos => 'Geteilte Fotos';

  @override
  String get sharedPhotosValue => 'Fortschritt und was ausgelassen wurde';

  @override
  String get unusableCopies =>
      'Stube Photos hat Kopien, die es nicht verwenden kann';

  @override
  String get account => 'Konto';

  @override
  String switchTo(String who) => 'Zu $who wechseln';

  @override
  String get about => 'Info';

  @override
  String get server => 'Server';

  @override
  String get version => 'Version';

  @override
  String get setUpBackup => 'Sicherung einrichten';

  @override
  String get backupProblem => 'Problem bei der Sicherung';

  @override
  String backingUp(int count) => switch (count) {
    0 => 'Wird gesichert',
    1 => '1 wird gesichert',
    _ => '${count.german} werden gesichert',
  };

  @override
  String get backupNeedsYou => 'Sicherung braucht dich';

  @override
  String backupFailed(int count) => '${count.german} fehlgeschlagen';

  @override
  String get checkBackup => 'Sicherung prüfen';

  @override
  String get backupOverdue => 'Sicherung überfällig';

  @override
  String toBackUp(int count) => '${count.german} noch zu sichern';

  @override
  String backedUp(String when) => 'Gesichert $when';

  @override
  String get library => 'Mediathek';

  @override
  String get albums => 'Alben';

  @override
  String get search => 'Suche';

  @override
  String get newAlbum => 'Neues Album';

  @override
  String accountOf(String name) => 'Konto, $name';

  @override
  String get nextChoiceNotSaved =>
      'Angemeldet. Dieses Gerät konnte nicht speichern, welches Konto beim nächsten Mal geöffnet werden soll.';

  @override
  String get choiceNotRead =>
      'Die gespeicherte Auswahl des Kontos konnte nicht gelesen werden. Das Konto wurde nicht gewechselt.';

  @override
  String get switchNeedsSignIn =>
      'Dieses Konto braucht eine neue Anmeldung, bevor es geöffnet werden kann.';

  @override
  String get switchNotChecked =>
      'Dieses Konto konnte nicht noch einmal geprüft werden. Das Konto wurde nicht gewechselt.';

  @override
  String get switchNotPossible =>
      'Zu diesem Konto lässt sich gerade nicht wechseln.';

  @override
  String get switchChanged =>
      'Dieses Konto hat sich geändert, während die Auswahl offen war. Wähle noch einmal.';

  @override
  String get otherAccountSignedIn =>
      'Mit dieser Anmeldung wurde das Konto nicht wieder geöffnet. Es wurde kein Konto gewechselt.';

  @override
  String get notSignedOut =>
      'Die Auswahl des nächsten Kontos konnte nicht gespeichert werden. Dieses Konto wurde nicht abgemeldet.';

  @override
  String get signOutBusy =>
      'Dieses Konto ist gerade beschäftigt und noch angemeldet. Versuche noch einmal, es abzumelden.';

  @override
  String get signOutNotVerified =>
      'Stube Photos konnte nicht prüfen, ob dieses Konto abgemeldet ist. Es ist noch angemeldet. Versuche es noch einmal.';

  @override
  String get signInNotRemoved =>
      'Dieses Konto ist noch angemeldet. Stube Photos konnte die gespeicherte Anmeldung nicht sicher entfernen. Versuche es noch einmal.';

  @override
  String get needsYouShort => 'Braucht dich';

  @override
  String get problemShort => 'Problem';

  @override
  String get backedUpShort => 'Gesichert';

  // Without "vor", so that it fits beside "Mediathek" on a phone.
  @override
  String backedUpDaysAgo(int days) => days == 1 ? '1 Tag' : '$days Tage';

  @override
  String get justNow => 'gerade eben';

  @override
  String minutesAgo(int minutes) => 'vor $minutes Min.';

  @override
  String todayAt(String time) => 'heute um $time';

  @override
  String yesterdayAt(String time) => 'gestern um $time';

  @override
  String dateAt(String date, String time) => 'am $date um $time';

  @override
  String get signOutStopsBackup =>
      'Solange du abgemeldet bist, wird nichts gesichert.';

  @override
  String get signOutUncounted =>
      'Stube Photos kann gerade nicht feststellen, ob alles gesichert ist. Beim Abmelden wird hier nichts gelöscht, und solange du abgemeldet bist, wird nichts gesichert.';

  @override
  String get signOutKeeps =>
      'Fotos, die schon in Stube sind, bleiben dort. Wenn du dich wieder anmeldest, werden sie nicht noch einmal gesendet.';

  @override
  String get signOutStopsShares =>
      'Geteiltes, das noch hinzugefügt wird, bricht ab, und du musst es noch einmal teilen. Die Originale bleiben, wo sie sind.';

  @override
  String signOutWaiting(int count) => count == 1
      ? '1 Objekt ist noch nicht gesichert. Beim Abmelden wird es nicht gelöscht, und solange du abgemeldet bist, wird nichts gesichert.'
      : '${count.german} Objekte sind noch nicht gesichert. Beim Abmelden werden sie nicht gelöscht, und solange du abgemeldet bist, wird nichts gesichert.';

  @override
  String signOutAtLeast(int count) => 'Mindestens ${signOutWaiting(count)}';

  @override
  String get shareNewPhotosQuestion => 'Auch neue Fotos teilen?';

  @override
  String get sharingUnknown =>
      'Stube konnte nicht prüfen, ob dabei ein geteiltes Album gefüllt wird. Neue Fotos in einem geteilten Album werden automatisch geteilt, mit dem darin gespeicherten Standort.';

  @override
  String get newPhoneAlbumPhotosShared =>
      'Neue Fotos aus den Alben dieses Geräts werden automatisch geteilt, mit dem darin gespeicherten Standort.';

  @override
  String get turnOff => 'Ausschalten';

  @override
  String get turnOffBackupQuestion => 'Sicherung ausschalten?';

  @override
  String get turnOffBackupMeaning =>
      'Von diesem Gerät wird nichts Neues mehr gesichert. Was in Stube und auf diesem Gerät ist, bleibt.';

  @override
  String get readingSettings => 'Sicherungseinstellungen werden gelesen';

  @override
  String get saved => 'Gespeichert.';

  @override
  String get backupOff =>
      'Die Sicherung ist aus. Was in Stube und auf diesem Gerät ist, bleibt.';

  @override
  String get turnBackupOn => 'Sicherung einschalten';

  @override
  String get albumsInStube => 'Alben in Stube';

  @override
  String get createPhoneAlbums => 'Meine Telefonalben in Stube anlegen';

  @override
  String get onlyAdded =>
      'Fotos und Videos werden nur hinzugefügt. In Stube wird nichts gelöscht.';

  @override
  String get turnOffBackup => 'Sicherung ausschalten';

  @override
  String get backedUpStays => 'Was schon gesichert ist, bleibt';
}

/// Photos in German with "Sie": only the texts that differ.
class FormalGermanPhotosTexts extends GermanPhotosTexts {
  /// Creates the texts.
  const FormalGermanPhotosTexts();

  @override
  BackupWords get backupWords => const GermanBackupWords(formal: true);

  @override
  String get welcome =>
      'Die Fotos Ihrer Familie, auf Ihrem eigenen Server zu Hause.';
  @override
  String get notPrivate =>
      'Ihr Konto kann auf diesem Gerät gerade nicht privat bleiben. Versuchen Sie es noch einmal.';
  @override
  String get noStorage =>
      'Stube Photos kann den Speicher dieses Geräts nicht verwenden. Versuchen Sie es noch einmal.';
  @override
  String get signInUnreadable =>
      'Ihre gespeicherte Anmeldung konnte auf diesem Gerät nicht gelesen werden. Versuchen Sie es noch einmal.';
  @override
  String get choiceUnreadable =>
      'Die gespeicherte Auswahl des Kontos konnte nicht gelesen werden. Versuchen Sie es noch einmal, bevor Sie ein Konto öffnen.';
  @override
  String get accountsBusy =>
      'Ihre gespeicherten Konten werden gerade verwendet. Versuchen Sie es gleich noch einmal.';
  @override
  String get accountsUnreadable =>
      'Ihre gespeicherten Konten konnten auf diesem Gerät nicht gelesen werden. Versuchen Sie es noch einmal.';
  @override
  String get accountUnusable =>
      'Ein gespeichertes Konto auf diesem Gerät lässt sich nicht verwenden. Geben Sie Ihre Serveradresse ein, um sich wieder anzumelden.';
  @override
  String get accountInUse =>
      'Ihr Konto wird gerade verwendet. Versuchen Sie es gleich noch einmal.';
  @override
  String get accountNeedsSignIn =>
      'Dieses Konto braucht eine neue Anmeldung, bevor es sich öffnen lässt. Geben Sie seine Serveradresse ein oder öffnen Sie ein anderes Konto.';
  @override
  String get signedOut => 'Sie wurden abgemeldet. Melden Sie sich wieder an.';
  @override
  String get signInUnfinished =>
      'Ihre letzte Anmeldung wurde nicht fertig. Melden Sie sich noch einmal an.';
  @override
  String get signInUnfinishedServerUnknown =>
      'Ihre letzte Anmeldung wurde nicht fertig, und ihr Server ist auf diesem Gerät nicht gespeichert. Geben Sie seine Adresse ein, um sich wieder anzumelden.';
  @override
  String get serverUnknown =>
      'Der Server dieses Kontos ist auf diesem Gerät nicht gespeichert. Geben Sie seine Adresse ein, um sich wieder anzumelden.';
  @override
  String get setupChanged =>
      'Die Anmeldung dieses Servers ist nicht die, bei der Sie sich angemeldet haben. Deshalb verwendet die App sie nicht. Prüfen Sie die Adresse.';
  @override
  String unreachable(Uri server) =>
      '${shownAddress(server)} ist nicht erreichbar. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.';
  @override
  String notStube(Uri server) =>
      '${shownAddress(server)} hat nicht wie ein Stube-Server geantwortet. In einem öffentlichen WLAN oder hinter einem Proxy melden Sie sich zuerst im Netz an und versuchen Sie es dann noch einmal, oder verwenden Sie eine andere Adresse.';
  @override
  String setupWrong(Uri server) =>
      'Die Anmeldung von ${shownAddress(server)} war gerade nicht richtig eingerichtet. Versuchen Sie es noch einmal oder verwenden Sie eine andere Adresse.';
  @override
  String notSaved(Uri server) =>
      '${shownAddress(server)} konnte auf diesem Gerät nicht gespeichert werden. Versuchen Sie es noch einmal.';
  @override
  String unchecked(Uri server) =>
      '${shownAddress(server)} konnte gerade nicht geprüft werden. Versuchen Sie es noch einmal.';
  @override
  String insecureClaim(Uri server) =>
      '${shownAddress(server)} hat auf eine Adresse verwiesen, die nicht sicher ist. Verwenden Sie eine andere Adresse.';
  @override
  String moved(Uri old, Uri moved) =>
      '${shownAddress(old)} sagt, dass es jetzt unter ${shownAddress(moved)} zu finden ist. Machen Sie nur weiter, wenn Sie das erwarten.';
  @override
  String accountStays(Uri old, Uri moved) =>
      'Ihr Konto auf ${shownAddress(old)} bleibt, wie es ist. Auf ${shownAddress(moved)} melden Sie sich neu an.';
  @override
  String kept(Uri old) =>
      '${shownAddress(old)} wurde behalten. Versuchen Sie es noch einmal, um den Server zu prüfen, oder verwenden Sie eine andere Adresse.';
  @override
  String switchFailed(Uri old, Uri moved) =>
      'Der Wechsel von ${shownAddress(old)} zu ${shownAddress(moved)} hat gerade nicht funktioniert. Versuchen Sie es noch einmal.';
  @override
  String movedNotStube(Uri moved) =>
      '${shownAddress(moved)} hat nicht wie ein Stube-Server geantwortet. Es wurde nichts geändert. In einem öffentlichen WLAN oder hinter einem Proxy melden Sie sich zuerst im Netz an und versuchen Sie es dann noch einmal, oder verwenden Sie eine andere Adresse.';
  @override
  String movedSetupWrong(Uri moved) =>
      'Die Anmeldung von ${shownAddress(moved)} lässt sich nicht verwenden. Es wurde nichts geändert. Verwenden Sie eine andere Adresse.';
  @override
  String followed(Uri old, Uri moved) =>
      'Sie haben den Wechsel von ${shownAddress(old)} zu ${shownAddress(moved)} gewählt. Melden Sie sich bei ${shownAddress(moved)} an.';
  @override
  String get followsServer => 'Sie haben den Wechsel zu diesem Server gewählt.';
  @override
  String get choiceNotSaved =>
      'Ihre Auswahl konnte auf diesem Gerät nicht gespeichert werden. Versuchen Sie es noch einmal.';
  @override
  String get signInAgainForLibrary =>
      'Melden Sie sich wieder an, um Ihre Fotos zu sehen';
  @override
  String get signInAgainForBackup =>
      'Melden Sie sich wieder an, um die Sicherung fortzusetzen';
  @override
  String otherAccountForBackup(String name) =>
      'Das war ein anderes Konto. Melden Sie sich als $name an, um die Sicherung dieses Geräts fortzusetzen.';
  @override
  String get signOutUnchecked =>
      'Stube hat diese Sitzung beendet, aber Stube Photos konnte einen Teil der gespeicherten Anmeldung auf diesem Gerät nicht prüfen oder entfernen. Wählen Sie ein Konto oder melden Sie sich wieder an.';
  @override
  String signOut(SignOutRecoveryStatus status) => switch (status) {
    SignOutRecoveryStatus.completed => 'Sie sind auf diesem Gerät abgemeldet. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.revocationUnconfirmed => 'Sie sind auf diesem Gerät abgemeldet, aber Stube konnte nicht bestätigen, dass die Sitzung beendet ist. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.revokedSecret => 'Stube hat diese Sitzung beendet, aber ein Teil der gespeicherten Anmeldung konnte nicht von diesem Gerät entfernt werden. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.record => 'Die Sitzung ist beendet, aber Stube Photos konnte das Konto nicht vollständig von diesem Gerät entfernen. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.cache => 'Die Sitzung ist beendet, aber Stube Photos konnte die Kopien zum Ansehen nicht vollständig entfernen. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.pending || SignOutRecoveryStatus.interrupted => 'Die Abmeldung wurde vielleicht nicht fertig. Wählen Sie ein Konto oder melden Sie sich wieder an.',
    SignOutRecoveryStatus.secret => 'Das Konto ist vielleicht noch angemeldet. Wählen Sie es, um sich noch einmal abzumelden, oder wählen Sie ein anderes Konto.',
  };

  @override
  String get switchChanged =>
      'Dieses Konto hat sich geändert, während die Auswahl offen war. Wählen Sie noch einmal.';

  @override
  String get signOutBusy =>
      'Dieses Konto ist gerade beschäftigt und noch angemeldet. Versuchen Sie noch einmal, es abzumelden.';

  @override
  String get signOutNotVerified =>
      'Stube Photos konnte nicht prüfen, ob dieses Konto abgemeldet ist. Es ist noch angemeldet. Versuchen Sie es noch einmal.';

  @override
  String get signInNotRemoved =>
      'Dieses Konto ist noch angemeldet. Stube Photos konnte die gespeicherte Anmeldung nicht sicher entfernen. Versuchen Sie es noch einmal.';

  @override
  String get needsYouShort => 'Braucht Sie';

  @override
  String get backupNeedsYou => 'Sicherung braucht Sie';

  @override
  String get signOutStopsBackup =>
      'Solange Sie abgemeldet sind, wird nichts gesichert.';

  @override
  String get signOutUncounted =>
      'Stube Photos kann gerade nicht feststellen, ob alles gesichert ist. Beim Abmelden wird hier nichts gelöscht, und solange Sie abgemeldet sind, wird nichts gesichert.';

  @override
  String get signOutKeeps =>
      'Fotos, die schon in Stube sind, bleiben dort. Wenn Sie sich wieder anmelden, werden sie nicht noch einmal gesendet.';

  @override
  String get signOutStopsShares =>
      'Geteiltes, das noch hinzugefügt wird, bricht ab, und Sie müssen es noch einmal teilen. Die Originale bleiben, wo sie sind.';

  @override
  String signOutWaiting(int count) => count == 1
      ? '1 Objekt ist noch nicht gesichert. Beim Abmelden wird es nicht gelöscht, und solange Sie abgemeldet sind, wird nichts gesichert.'
      : '${count.german} Objekte sind noch nicht gesichert. Beim Abmelden werden sie nicht gelöscht, und solange Sie abgemeldet sind, wird nichts gesichert.';
}

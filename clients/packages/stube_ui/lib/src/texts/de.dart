import 'package:stube_core/stube_core.dart';

import '../media/stube_media_grid.dart' show StubeMediaItem;
import '../states/stube_toast.dart' show StubeToastKind;
import 'stube_texts.dart';

/// The shared screens in German with "du". `de_formal.dart` has the texts that differ with "Sie".
class GermanTexts extends StubeTexts {
  /// Creates the texts.
  const GermanTexts();

  @override
  String get close => 'Schließen';
  @override
  String get connectToYours => 'Mit deinem Stube verbinden';
  @override
  String get haveInvitation => 'Ich habe einen Einladungslink';
  @override
  String get sendAsGuest => 'Als Gast eine Datei senden';

  @override
  String get findYourStube => 'Finde dein Stube';
  @override
  String get addressIntro =>
      'Gib die Adresse ein, die du zu Hause verwendest. Wer Stube eingerichtet hat, kann sie dir sagen.';
  @override
  String get serverAddress => 'Serveradresse';
  @override
  String get connect => 'Verbinden';
  @override
  String get connecting => 'Wird verbunden …';
  @override
  String get savedServers => 'Gespeicherte Server';
  @override
  String get filterServers => 'Server filtern';
  @override
  String get clearServerFilter => 'Filter entfernen';
  @override
  String get noMatchingServers => 'Kein passender Server';
  @override
  String copy(String what) => '$what kopieren';

  @override
  String get useInvitation => 'Einladung verwenden';
  @override
  String get invitationIntro =>
      'Füge den Link ein, den du bekommen hast. Im Browser trittst du dann bei.';
  @override
  String get invitationLink => 'Einladungslink';
  @override
  String get openInvitation => 'Einladung öffnen';
  @override
  String get opening => 'Wird geöffnet …';
  @override
  String get notAnInvitation =>
      'Das ist kein Einladungslink. Füge den ganzen Link ein.';
  @override
  String get browserNotOpened =>
      'Der Browser ließ sich nicht öffnen. Versuche es noch einmal.';
  @override
  String get joinedComeBack =>
      'Komm hierher zurück, wenn du beigetreten bist, und melde dich an.';

  @override
  String get untrustedCertificate =>
      'Das Sicherheitszertifikat dieses Servers ist nicht vertrauenswürdig.';
  @override
  String get notConnected =>
      'Dieser Server ist nicht erreichbar. Versuche es noch einmal.';
  @override
  String addServerProblem(
    AddServerProblem problem,
    String? server,
  ) => switch (problem) {
    AddServerProblem.storageFailed =>
      '${server ?? 'Dieser Server'} konnte auf diesem Gerät nicht gespeichert werden. Versuche es noch einmal.',
    AddServerProblem.httpsRequired => 'Diese Adresse ist nicht sicher. Verwende eine, die mit https:// beginnt.',
    AddServerProblem.notAStubeServer => 'Unter dieser Adresse hat kein Stube-Server geantwortet. Prüfe die Schreibweise und versuche es noch einmal.',
    AddServerProblem.signInConfigurationInvalid => 'Dieser Server hat geantwortet, aber seine Anmeldung ist nicht richtig eingerichtet. Deshalb kann die App ihm nicht vertrauen.',
    AddServerProblem.unreachable => 'Die App hat diesen Server nicht erreicht. Prüfe die Adresse und deine Verbindung und versuche es dann noch einmal.',
  };

  @override
  String get usePublicAddress => 'Öffentliche Adresse des Servers verwenden?';
  @override
  String get youEntered => 'Eingegeben:';
  @override
  String get serverSaysPublic => 'Der Server nennt diese öffentliche Adresse:';
  @override
  String get cancel => 'Abbrechen';
  @override
  String use(String address) => '$address verwenden';

  @override
  String signInTo(String address) => 'Bei $address anmelden';
  @override
  String get signIn => 'Anmelden';
  @override
  String get signInWithBrowser => 'Im Browser anmelden';
  @override
  String get signInOpensBrowser =>
      'Es öffnet sich ein Browserfenster. Dort funktionieren deine Passkeys und gespeicherten Anmeldungen.';
  @override
  String get useDifferentAddress => 'Andere Adresse verwenden';
  @override
  String get found => 'Gefunden';
  @override
  String get signInUnfinished =>
      'Die Anmeldung wurde nicht fertig. Versuche es noch einmal.';
  @override
  String get signInIncomplete =>
      'Die Anmeldung wurde nicht abgeschlossen. Versuche es noch einmal, wenn du dich anmelden möchtest.';
  @override
  String get signInMismatch =>
      'Diese Anmeldung gehört nicht zu diesem Konto. Es wurde nichts gespeichert.';
  @override
  String signInNotStarted(String message) {
    final code = RegExp(r' \[[^\]]+\]$').stringMatch(message) ?? '';
    return '${signInProblem(SignInProblem.browserLaunchFailed)}$code';
  }

  @override
  String signInProblem(SignInProblem problem) => switch (problem) {
    SignInProblem.stateMismatch => 'Diese Anmeldung passt nicht zu der, die hier begonnen hat. Es wurde nichts gespeichert. Versuche es noch einmal.',
    SignInProblem.issuerMismatch => 'Diese Anmeldung kam von einer anderen Stelle. Es wurde nichts gespeichert. Versuche es noch einmal oder verwende eine andere Adresse.',
    SignInProblem.accessDenied => 'Der Server hat die Anmeldung abgelehnt. Versuche es noch einmal oder frage die Person, die ihn betreibt.',
    SignInProblem.authorizationFailed =>
      'Der Server konnte die Anmeldung nicht starten. Versuche es noch einmal.',
    SignInProblem.tokenRequestFailed => 'Der Server hat die Anmeldung nicht abgeschlossen. Versuche es noch einmal.',
    SignInProblem.invalidIdToken => 'Die Antwort des Servers ist nicht vertrauenswürdig. Es wurde nichts gespeichert. Versuche es noch einmal oder verwende eine andere Adresse.',
    SignInProblem.browserLaunchFailed ||
    SignInProblem.authenticationSessionFailed ||
    SignInProblem.authenticationSessionCancelled => 'Die Anmeldung konnte nicht starten. Kehre zu Stube zurück und versuche es noch einmal.',
  };
  @override
  String adoptFailure(AdoptFailure failure) => switch (failure) {
    AdoptFailure.serverNotReady => 'Die Anmeldung dieses Servers ist noch nicht bereit. Versuche es noch einmal oder verwende eine andere Adresse.',
    AdoptFailure.issuerMismatch => 'Die Anmeldung dieses Servers passt nicht zu seiner Adresse. Es wurde nichts gespeichert. Verwende eine andere Adresse.',
    AdoptFailure.noRefreshToken => 'Der Server lässt diese App nicht angemeldet bleiben. Es wurde nichts gespeichert. Versuche es noch einmal.',
    AdoptFailure.invalidAccount => 'Der Server hat nicht mitgeteilt, wer sich angemeldet hat. Es wurde nichts gespeichert. Versuche es noch einmal.',
    AdoptFailure.accountLocked => 'Für dieses Konto läuft schon eine Anmeldung. Versuche es gleich noch einmal.',
    AdoptFailure.storageUnavailable => 'Die Anmeldung konnte nicht gespeichert werden, weil der Speicher dieses Geräts nicht verfügbar ist. Versuche es noch einmal.',
    AdoptFailure.accountNotSaved => 'Die Anmeldung konnte auf diesem Gerät nicht gespeichert werden. Versuche es noch einmal.',
    AdoptFailure.inconsistent => 'Die Anmeldung wurde nicht vollständig gespeichert. Versuche es noch einmal, um sie abzuschließen.',
    AdoptFailure.abandoned =>
      'Diese Anmeldung endete, bevor sie gespeichert werden konnte.',
  };
  @override
  String get signOut => 'Abmelden';
  @override
  String get licenses => 'Lizenzen';
  @override
  String get licensesMeaning => 'Open-Source-Software und Schriften';
  @override
  String get language => 'Sprache';
  @override
  String get deviceLanguage => 'Wie auf diesem Gerät';
  @override
  String get deviceLanguageAdvice =>
      'Jedes Gerät verwendet seine eigene Sprache.';
  @override
  String get currentLanguage => 'Aktuell';
  @override
  String get languageNotSaved =>
      'Die Sprache konnte nicht gespeichert werden. Prüfe deine Verbindung und versuche es noch einmal.';

  @override
  String get more => 'Mehr';
  @override
  String get allApps => 'Alle Apps';
  @override
  String countNew(int count) => '$count neu';
  @override
  String moreThanNew(int count) => 'mehr als $count neu';

  @override
  String get retry => 'Noch einmal versuchen';
  @override
  String get back => 'Zurück';
  @override
  String get moreActions => 'Weitere Aktionen';

  static String? _length(Duration? length) {
    final total = length?.inSeconds ?? 0;
    if (total <= 0) return null;
    String unit(int count, String name) =>
        '$count $name${count == 1 ? '' : 'n'}';
    return [
      if (total >= 3600) unit(total ~/ 3600, 'Stunde'),
      if (total % 3600 >= 60) unit(total % 3600 ~/ 60, 'Minute'),
      if (total % 60 > 0) unit(total % 60, 'Sekunde'),
    ].join(' ');
  }

  @override
  String mediaLabel(StubeMediaItem item) => [
    ?item.caption,
    if (item.failed) 'nicht geladen',
    if (item.video) 'Video' else if (item.hasMotion) 'Foto mit Bewegung',
    if (item.video) ?_length(item.duration),
    if (item.favourite) 'Favorit',
    if (item.isNew) 'neu',
  ].join(', ');
  @override
  String retryThumbnail(String label) => 'Kleines Bild neu laden, $label';
  @override
  String get newMark => 'Neu';
  @override
  String toastKind(StubeToastKind kind) => switch (kind) {
    StubeToastKind.info => 'Hinweis',
    StubeToastKind.success => 'Erledigt',
    StubeToastKind.error => 'Fehler',
  };
  @override
  String get photosPerRow => 'Fotos pro Reihe';
  @override
  String get offlineSaved => 'Offline. Zu sehen ist, was hier gespeichert ist';
  @override
  String get notRefreshed =>
      'Nicht aktualisiert. Der Stand ist vielleicht veraltet.';
  @override
  String retryIn(int seconds) => 'Noch einmal versuchen in $seconds s';
  @override
  String traceId(String id) => 'Fehler-ID: $id';
  @override
  ({String title, String? detail}) problem(
    String type, {
    required String title,
    String? detail,
  }) => switch (type) {
    'urn:stube:problem:unauthenticated' => (
      title: 'Melde dich noch einmal an',
      detail: 'Der Server hat deine Anmeldung nicht angenommen.',
    ),
    'urn:stube:problem:rate-limited' => (
      title: 'Zu oft versucht',
      detail: 'Warte einen Moment und versuche es dann noch einmal.',
    ),
    'urn:stube:problem:not-ready' => (
      title: 'Stube startet noch',
      detail: 'Versuche es in einer Minute noch einmal.',
    ),
    'urn:stube:problem:blobs:storage-unavailable' => (
      title: 'Der Speicher ist nicht verfügbar',
      detail: 'Versuche es später noch einmal.',
    ),
    'urn:stube:problem:internal' => (
      title: 'Auf dem Server ist etwas schiefgegangen',
      detail: 'Versuche es später noch einmal.',
    ),
    'urn:stube:problem:session-refresh-unavailable' => (
      title: 'Die Anmeldung konnte nicht erneuert werden',
      detail: 'Prüfe deine Verbindung und versuche es noch einmal.',
    ),
    'urn:stube:problem:forbidden' => (
      title: 'Das ist nicht erlaubt',
      detail: null,
    ),
    'urn:stube:problem:not-found' => (
      title: 'Nicht gefunden',
      detail: 'Vielleicht wurde es gelöscht, oder du hast keinen Zugriff mehr.',
    ),
    'urn:stube:problem:validation' => (
      title: 'Etwas stimmt hier noch nicht',
      detail: 'Prüfe deine Angaben und versuche es noch einmal.',
    ),
    'urn:stube:problem:step-up-required' => (
      title: 'Bestätige zuerst, dass du es bist',
      detail: 'Melde dich neu an und versuche es noch einmal.',
    ),
    'urn:stube:problem:household-required' => (
      title: 'Kein Haushalt gewählt',
      detail: 'Wähle einen Haushalt und versuche es noch einmal.',
    ),
    'urn:stube:problem:method-not-allowed' => (
      title: 'Dieser Server kann das nicht',
      detail: 'Vielleicht braucht er ein Update.',
    ),
    'urn:stube:problem:conflict' => (
      title: 'Das passt nicht zum aktuellen Stand',
      detail: 'Lade neu und versuche es noch einmal.',
    ),
    'urn:stube:problem:precondition-failed' => (
      title: 'Das wurde inzwischen geändert',
      detail: 'Lade neu und versuche es noch einmal.',
    ),
    'urn:stube:problem:cannot-calculate-changes' => (
      title: 'Dieser Stand ist zu alt',
      detail: 'Lade neu.',
    ),
    'urn:stube:problem:payload-too-large' => (
      title: 'Das ist zu groß',
      detail: 'So viel auf einmal nimmt der Server nicht an.',
    ),
    'urn:stube:problem:idempotency-key-reused' => (
      title: 'Das wurde schon einmal gesendet',
      detail: 'Lade neu und sieh nach, bevor du es noch einmal versuchst.',
    ),
    'urn:stube:problem:insufficient-storage' => (
      title: 'Der Speicherplatz reicht nicht',
      detail: 'Auf dem Server ist nicht genug Platz dafür.',
    ),
    'urn:stube:problem:unavailable' => (
      title: 'Der Server antwortet nicht',
      detail: 'Prüfe deine Verbindung und versuche es noch einmal.',
    ),
    'urn:stube:problem:search:invalid-cursor' => (
      title: 'Diese Suche ist nicht mehr aktuell',
      detail: 'Suche noch einmal.',
    ),
    _ => (title: 'Das ging nicht', detail: _serverSays(detail ?? title)),
  };

  static String? _serverSays(String? words) =>
      words == null ? null : 'Der Server meldet: „$words“';
}

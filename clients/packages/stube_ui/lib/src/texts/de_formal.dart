import 'package:stube_core/stube_core.dart';

import 'de.dart';

/// The shared screens in German with "Sie": only the texts that differ from "du".
class FormalGermanTexts extends GermanTexts {
  /// Creates the texts.
  const FormalGermanTexts();

  @override
  String get connectToYours => 'Mit Ihrem Stube verbinden';

  @override
  String get findYourStube => 'Finden Sie Ihr Stube';

  @override
  String get addressIntro =>
      'Geben Sie die Adresse ein, die Sie zu Hause verwenden. Wer Stube eingerichtet hat, kann sie Ihnen sagen.';

  @override
  String get invitationIntro =>
      'Fügen Sie den Link ein, den Sie bekommen haben. Im Browser treten Sie dann bei.';

  @override
  String get notAnInvitation =>
      'Das ist kein Einladungslink. Fügen Sie den ganzen Link ein.';

  @override
  String get browserNotOpened =>
      'Der Browser ließ sich nicht öffnen. Versuchen Sie es noch einmal.';

  @override
  String get joinedComeBack =>
      'Kommen Sie hierher zurück, wenn Sie beigetreten sind, und melden Sie sich an.';

  @override
  String get notConnected =>
      'Dieser Server ist nicht erreichbar. Versuchen Sie es noch einmal.';

  @override
  String addServerProblem(
    AddServerProblem problem,
    String? server,
  ) => switch (problem) {
    AddServerProblem.storageFailed =>
      '${server ?? 'Dieser Server'} konnte auf diesem Gerät nicht gespeichert werden. Versuchen Sie es noch einmal.',
    AddServerProblem.httpsRequired => 'Diese Adresse ist nicht sicher. Verwenden Sie eine, die mit https:// beginnt.',
    AddServerProblem.notAStubeServer => 'Unter dieser Adresse hat kein Stube-Server geantwortet. Prüfen Sie die Schreibweise und versuchen Sie es noch einmal.',
    AddServerProblem.signInConfigurationInvalid => 'Dieser Server hat geantwortet, aber seine Anmeldung ist nicht richtig eingerichtet. Deshalb kann die App ihm nicht vertrauen.',
    AddServerProblem.unreachable => 'Die App hat diesen Server nicht erreicht. Prüfen Sie die Adresse und Ihre Verbindung und versuchen Sie es dann noch einmal.',
  };

  @override
  String get signInOpensBrowser =>
      'Es öffnet sich ein Browserfenster. Dort funktionieren Ihre Passkeys und gespeicherten Anmeldungen.';

  @override
  String get signInUnfinished =>
      'Die Anmeldung wurde nicht fertig. Versuchen Sie es noch einmal.';

  @override
  String get signInIncomplete =>
      'Die Anmeldung wurde nicht abgeschlossen. Versuchen Sie es noch einmal, wenn Sie sich anmelden möchten.';

  @override
  String signInProblem(SignInProblem problem) => switch (problem) {
    SignInProblem.stateMismatch => 'Diese Anmeldung passt nicht zu der, die hier begonnen hat. Es wurde nichts gespeichert. Versuchen Sie es noch einmal.',
    SignInProblem.issuerMismatch => 'Diese Anmeldung kam von einer anderen Stelle. Es wurde nichts gespeichert. Versuchen Sie es noch einmal oder verwenden Sie eine andere Adresse.',
    SignInProblem.accessDenied => 'Der Server hat die Anmeldung abgelehnt. Versuchen Sie es noch einmal oder fragen Sie die Person, die ihn betreibt.',
    SignInProblem.authorizationFailed => 'Der Server konnte die Anmeldung nicht starten. Versuchen Sie es noch einmal.',
    SignInProblem.tokenRequestFailed => 'Der Server hat die Anmeldung nicht abgeschlossen. Versuchen Sie es noch einmal.',
    SignInProblem.invalidIdToken => 'Die Antwort des Servers ist nicht vertrauenswürdig. Es wurde nichts gespeichert. Versuchen Sie es noch einmal oder verwenden Sie eine andere Adresse.',
    SignInProblem.browserLaunchFailed ||
    SignInProblem.authenticationSessionFailed ||
    SignInProblem.authenticationSessionCancelled => 'Die Anmeldung konnte nicht starten. Kehren Sie zu Stube zurück und versuchen Sie es noch einmal.',
  };

  @override
  String adoptFailure(AdoptFailure failure) => switch (failure) {
    AdoptFailure.serverNotReady => 'Die Anmeldung dieses Servers ist noch nicht bereit. Versuchen Sie es noch einmal oder verwenden Sie eine andere Adresse.',
    AdoptFailure.issuerMismatch => 'Die Anmeldung dieses Servers passt nicht zu seiner Adresse. Es wurde nichts gespeichert. Verwenden Sie eine andere Adresse.',
    AdoptFailure.noRefreshToken => 'Der Server lässt diese App nicht angemeldet bleiben. Es wurde nichts gespeichert. Versuchen Sie es noch einmal.',
    AdoptFailure.invalidAccount => 'Der Server hat nicht mitgeteilt, wer sich angemeldet hat. Es wurde nichts gespeichert. Versuchen Sie es noch einmal.',
    AdoptFailure.accountLocked => 'Für dieses Konto läuft schon eine Anmeldung. Versuchen Sie es gleich noch einmal.',
    AdoptFailure.storageUnavailable => 'Die Anmeldung konnte nicht gespeichert werden, weil der Speicher dieses Geräts nicht verfügbar ist. Versuchen Sie es noch einmal.',
    AdoptFailure.accountNotSaved => 'Die Anmeldung konnte auf diesem Gerät nicht gespeichert werden. Versuchen Sie es noch einmal.',
    AdoptFailure.inconsistent => 'Die Anmeldung wurde nicht vollständig gespeichert. Versuchen Sie es noch einmal, um sie abzuschließen.',
    AdoptFailure.abandoned =>
      'Diese Anmeldung endete, bevor sie gespeichert werden konnte.',
  };
  @override
  String get languageNotSaved =>
      'Die Sprache konnte nicht gespeichert werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.';

  @override
  ({String title, String? detail}) problem(
    String type, {
    required String title,
    String? detail,
  }) => switch (type) {
    'urn:stube:problem:unauthenticated' => (
      title: 'Sie sind nicht mehr angemeldet',
      detail: 'Melden Sie sich an und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:rate-limited' => (
      title: 'Zu oft versucht',
      detail: 'Warten Sie einen Moment und versuchen Sie es dann noch einmal.',
    ),
    'urn:stube:problem:not-ready' => (
      title: 'Stube startet noch',
      detail: 'Versuchen Sie es in einer Minute noch einmal.',
    ),
    'urn:stube:problem:blobs:storage-unavailable' => (
      title: 'Der Speicher ist nicht verfügbar',
      detail: 'Versuchen Sie es später noch einmal.',
    ),
    'urn:stube:problem:internal' => (
      title: 'Auf dem Server ist etwas schiefgegangen',
      detail: 'Versuchen Sie es später noch einmal.',
    ),
    'urn:stube:problem:session-refresh-unavailable' => (
      title: 'Die Anmeldung konnte nicht erneuert werden',
      detail: 'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:not-found' => (
      title: 'Nicht gefunden',
      detail:
          'Vielleicht wurde es gelöscht, oder Sie haben keinen Zugriff mehr.',
    ),
    'urn:stube:problem:validation' => (
      title: 'Etwas stimmt hier noch nicht',
      detail: 'Prüfen Sie Ihre Angaben und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:step-up-required' => (
      title: 'Bestätigen Sie zuerst, dass Sie es sind',
      detail: 'Melden Sie sich neu an und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:household-required' => (
      title: 'Kein Haushalt gewählt',
      detail: 'Wählen Sie einen Haushalt und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:conflict' => (
      title: 'Das passt nicht zum aktuellen Stand',
      detail: 'Laden Sie neu und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:precondition-failed' => (
      title: 'Das wurde inzwischen geändert',
      detail: 'Laden Sie neu und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:cannot-calculate-changes' => (
      title: 'Dieser Stand ist zu alt',
      detail: 'Laden Sie neu.',
    ),
    'urn:stube:problem:idempotency-key-reused' => (
      title: 'Das wurde schon einmal gesendet',
      detail: 'Laden Sie neu und sehen Sie nach, bevor Sie es noch einmal versuchen.',
    ),
    'urn:stube:problem:unavailable' => (
      title: 'Der Server antwortet nicht',
      detail: 'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
    ),
    'urn:stube:problem:search:invalid-cursor' => (
      title: 'Diese Suche ist nicht mehr aktuell',
      detail: 'Suchen Sie noch einmal.',
    ),
    _ => super.problem(type, title: title, detail: detail),
  };
}

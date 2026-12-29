import 'hub_texts.dart';

/// Hub in German with "du".
class GermanHubTexts extends HubTexts {
  /// Creates the texts.
  const GermanHubTexts();

  @override
  String get welcome =>
      'Die Dateien und Apps deiner Familie, auf eurem eigenen Server zu Hause.';
  @override
  String get loading => 'Wird geladen';
  @override
  String get tryAgain => 'Erneut versuchen';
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
      'Du hast $household verlassen. $signInAgain';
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
}

/// Hub in German with "Sie": only the texts that differ.
class FormalGermanHubTexts extends GermanHubTexts {
  /// Creates the texts.
  const FormalGermanHubTexts();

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
      'Sie haben $household verlassen. $signInAgain';
  @override
  String get signedOutDataLeft =>
      'Sie sind abgemeldet, aber einige gespeicherte Daten konnten nicht von diesem Gerät entfernt werden.';
  @override
  String get signOutMeaning =>
      'Stube Hub vergisst Ihre Anmeldung auf diesem Gerät. Ihre Daten bleiben auf dem Server.';
}

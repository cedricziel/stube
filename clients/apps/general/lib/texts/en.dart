import 'hub_texts.dart';

/// Hub in English.
class EnglishHubTexts extends HubTexts {
  /// Creates the texts.
  const EnglishHubTexts();

  @override
  String get welcome =>
      "Your family's files and apps, kept on your own server at home.";
  @override
  String get loading => 'Loading';
  @override
  String get tryAgain => 'Try again';
  @override
  String get notPrivate =>
      "Stube Hub can't keep your sign-in out of this device's backups, so it can't save it here. Nothing was stored.";
  @override
  String get notStarted =>
      "Stube Hub couldn't start. Nothing was changed. Try again.";
  @override
  String get accountsUnreadable =>
      "Stube Hub couldn't read the accounts saved on this phone right now. Nothing was changed. Try again.";
  @override
  String get accountUnavailable =>
      "An account on this phone can't be used right now. Nothing was removed. Try again.";
  @override
  String get signInAgain => 'Sign in again to continue.';
  @override
  String get signInAgainForApps =>
      'Sign in again to let Stube Hub read your apps.';
  @override
  String leftHousehold(String household) =>
      'You left $household. Sign in again to continue.';
  @override
  String get signedOutDataLeft =>
      "You're signed out, but some saved data couldn't be removed from this phone.";
  @override
  String get webDataLeft =>
      "Web sign-in data couldn't be removed from this phone yet. Stube Hub will try again.";
  @override
  String signOutOf(String address) => 'Sign out of $address?';
  @override
  String get signOutMeaning =>
      'Stube Hub forgets your sign-in on this phone. Your data stays on the server.';
}

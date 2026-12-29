import 'package:flutter/widgets.dart';
import 'package:stube_ui/stube_ui.dart';

import 'de.dart';
import 'en.dart';

/// What Hub says itself; the shared screens have their own in `StubeTexts` (interface-language
/// design D5). Only the pages before signing in are translated so far.
abstract class HubTexts {
  /// For the languages.
  const HubTexts();

  /// The texts in the language around [context].
  static HubTexts of(BuildContext context) =>
      switch (StubeLanguageScope.of(context)) {
        StubeLanguage.english => const EnglishHubTexts(),
        StubeLanguage.german => const GermanHubTexts(),
        StubeLanguage.germanFormal => const FormalGermanHubTexts(),
      };

  /// What the app is for, on the first page.
  String get welcome;

  /// Said by a spinner.
  String get loading;

  /// The button that does something again.
  String get tryAgain;

  /// The app's folder would end up in a backup of the device.
  String get notPrivate;

  /// Something unexpected stopped the start.
  String get notStarted;

  /// The saved accounts could not be read.
  String get accountsUnreadable;

  /// A saved account is there but cannot be opened.
  String get accountUnavailable;

  /// The sign-in ended.
  String get signInAgain;

  /// The sign-in does not cover the household's apps.
  String get signInAgainForApps;

  /// The person left [household], which ended the sign-in.
  String leftHousehold(String household);

  /// Signed out, but files of the account are still there.
  String get signedOutDataLeft;

  /// Signed out, but the web pages' cookies are still there.
  String get webDataLeft;
}

// The name of a text says what it is; en.dart has the words.
// ignore_for_file: public_member_api_docs

import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';

import '../media/stube_media_grid.dart' show StubeMediaItem;
import '../states/stube_toast.dart' show StubeToastKind;
import 'de.dart';
import 'de_formal.dart';
import 'en.dart';
import 'stube_language.dart';

/// What the shared screens say (interface-language design D3). A text that one language lacks does
/// not compile. Read them when they are shown.
abstract class StubeTexts {
  /// For the languages.
  const StubeTexts();

  /// The texts in the language around [context].
  static StubeTexts of(BuildContext context) =>
      inLanguage(StubeLanguageScope.of(context));

  /// The texts for a part that translated and other screens share: in the language of the screen
  /// around [context].
  static StubeTexts ofScreen(BuildContext context) =>
      inLanguage(StubeTranslated.languageOf(context));

  /// The texts in [language].
  static StubeTexts inLanguage(StubeLanguage language) => switch (language) {
    StubeLanguage.english => const EnglishTexts(),
    StubeLanguage.german => const GermanTexts(),
    StubeLanguage.germanFormal => const FormalGermanTexts(),
  };

  // What a screen reader says for the parts that close a sheet.
  String get close;

  // The welcome.
  String get connectToYours;
  String get haveInvitation;
  String get sendAsGuest;

  // The address of the server.
  String get findYourStube;
  String get addressIntro;
  String get serverAddress;
  String get connect;
  String get connecting;
  String get savedServers;
  String get filterServers;
  String get clearServerFilter;
  String get noMatchingServers;
  String copy(String what);

  // An invitation.
  String get useInvitation;
  String get invitationIntro;
  String get invitationLink;
  String get openInvitation;
  String get opening;
  String get notAnInvitation;
  String get browserNotOpened;
  String get joinedComeBack;

  // Why a server was not added.
  String get untrustedCertificate;
  String get notConnected;

  /// What the person reads when the registry refused an address. [server] is the canonical origin,
  /// never what was typed: that can carry an invitation path, a query or a token.
  String addServerProblem(AddServerProblem problem, String? server);

  // Another public address.
  String get usePublicAddress;
  String get youEntered;
  String get serverSaysPublic;
  String get cancel;
  String use(String address);

  // Signing in.
  String signInTo(String address);
  String get signIn;
  String get signInWithBrowser;
  String get signInOpensBrowser;
  String get useDifferentAddress;
  String get found;
  String get signInUnfinished;
  String get signInIncomplete;
  String get signInMismatch;

  /// The browser did not open or gave no answer. [message] is in English and ends with a code.
  String signInNotStarted(String message);

  /// Why the server's sign-in ended without an account. Never the server's own words, which can
  /// name hosts and paths.
  String signInProblem(SignInProblem problem);

  /// Why a sign-in could not be kept on this phone. Nothing was kept.
  String adoptFailure(AdoptFailure failure);
  String get signOut;

  // The language.
  String get language;

  /// Each language by its own name, the same in every catalogue; null is the one of the device.
  String languageName(StubeLanguage? language) => switch (language) {
    null => deviceLanguage,
    StubeLanguage.english => 'English',
    StubeLanguage.german => 'Deutsch (du)',
    StubeLanguage.germanFormal => 'Deutsch (Sie)',
  };
  String get deviceLanguage;
  String get deviceLanguageAdvice;
  String get currentLanguage;
  String get languageNotSaved;

  // The licences.
  String get licenses;
  String get licensesMeaning;

  // The navigation. A screen reader hears the counts with the name of a destination.
  String get more;
  String get allApps;
  String countNew(int count);
  String moreThanNew(int count);

  // A request that failed.
  String get retry;
  String retryIn(int seconds);
  String traceId(String id);

  /// No server answers, and what was saved here is shown.
  String get offlineSaved;

  /// A list that stays although reading it again failed.
  String get notRefreshed;

  /// How many pictures a grid shows beside each other.
  String get photosPerRow;

  /// Closes a selection, or goes back to it.
  String get back;

  /// The menu for what does not fit into a bar.
  String get moreActions;

  /// What a screen reader says for [item].
  String mediaLabel(StubeMediaItem item);

  /// Loads the thumbnail of the item with this [label] again.
  String retryThumbnail(String label);

  /// Marks a picture that the person has not seen.
  String get newMark;

  /// What a screen reader says before a notice.
  String toastKind(StubeToastKind kind);

  /// What a server's problem says: by its [type] where this language knows it, else in the
  /// server's own words, [title] and [detail], which are English (design D7).
  ({String title, String? detail}) problem(
    String type, {
    required String title,
    String? detail,
  });
}

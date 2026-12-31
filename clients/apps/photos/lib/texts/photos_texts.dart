import 'package:flutter/widgets.dart';
import 'package:stube_ui/stube_ui.dart';

import '../account_selection.dart' show SignOutRecoveryStatus;
import 'backup_words.dart';
import 'de.dart';
import 'en.dart';

/// What Photos says itself; the shared screens have their own in `StubeTexts` (interface-language
/// design D5). So far the pages before signing in, the renewed sign-in and the account menu are
/// translated.
abstract class PhotosTexts {
  /// For the languages.
  const PhotosTexts();

  /// The texts in the language around [context].
  static PhotosTexts of(BuildContext context) =>
      _in(StubeLanguageScope.of(context));

  /// The texts for a page that is shown while nobody is signed in: in the phone's language,
  /// also when a signed-in screen around [context] words them.
  static PhotosTexts signedOutOf(BuildContext context) =>
      _in(StubeLanguageScope.deviceOf(context));

  /// The texts for a part that translated and other screens share: in the language of the screen
  /// around [context].
  static PhotosTexts ofScreen(BuildContext context) =>
      _in(StubeTranslated.languageOf(context));

  /// The words of [language], for what is written for others to show.
  static PhotosTexts inLanguage(StubeLanguage language) => _in(language);

  static PhotosTexts _in(StubeLanguage language) => switch (language) {
    StubeLanguage.english => const EnglishPhotosTexts(),
    StubeLanguage.german => const GermanPhotosTexts(),
    StubeLanguage.germanFormal => const FormalGermanPhotosTexts(),
  };

  /// The words of the Backup screen.
  BackupWords get backupWords;

  /// What the app is for, on the first page.
  String get welcome;

  /// Said by the spinner of the start.
  String get opening;

  /// The button that does something again.
  String get tryAgain;

  /// The button that leaves for the address screen.
  String get useDifferentAddress;

  /// The app's folder would end up in a backup of the device.
  String get notPrivate;

  /// The app has no folder to work in.
  String get noStorage;

  /// The saved sign-in could not be read.
  String get signInUnreadable;

  /// Which account to open could not be read.
  String get choiceUnreadable;

  /// Another task holds the saved accounts.
  String get accountsBusy;

  /// The saved accounts could not be read.
  String get accountsUnreadable;

  /// Part of the saved accounts could not be read.
  String get someAccountsUnreadable;

  /// A saved account is damaged.
  String get accountUnusable;

  /// Another task holds the account.
  String get accountInUse;

  /// The chosen account cannot be opened without a sign-in.
  String get accountNeedsSignIn;

  /// The sign-in ended.
  String get signedOut;

  /// The last sign-in stopped halfway.
  String get signInUnfinished;

  /// The last sign-in stopped halfway, and its server is not saved.
  String get signInUnfinishedServerUnknown;

  /// The server of a saved account is not saved.
  String get serverUnknown;

  /// The server signs in elsewhere than before.
  String get setupChanged;

  /// [server] did not answer.
  String unreachable(Uri server);

  /// [server] answered with something else.
  String notStube(Uri server);

  /// The sign-in setup of [server] is broken.
  String setupWrong(Uri server);

  /// [server] has no encrypted connection.
  String insecure(Uri server);

  /// [server] answered but could not be saved.
  String notSaved(Uri server);

  /// [server] was not asked.
  String unchecked(Uri server);

  /// [server] names a new address without an encrypted connection.
  String insecureClaim(Uri server);

  /// Above the saved address of a server that moved.
  String get savedHere;

  /// Above the address a server says it moved to.
  String get claimsNow;

  /// The button that stays with the [old] address.
  String keep(Uri old);

  /// What the server at [old] says.
  String moved(Uri old, Uri moved);

  /// What a change of the address does to the account.
  String accountStays(Uri old, Uri moved);

  /// The person stayed with the [old] address.
  String kept(Uri old);

  /// The change of the address did not work.
  String switchFailed(Uri old, Uri moved);

  /// The new address answered with something else.
  String movedNotStube(Uri moved);

  /// The sign-in setup of the new address is broken.
  String movedSetupWrong(Uri moved);

  /// The person chose the new address and signs in there.
  String followed(Uri old, Uri moved);

  /// The person chose this server earlier and has not signed in.
  String get followsServer;

  /// The button that stays away from [server].
  String dontFollow(Uri server);

  /// The choice of a server could not be saved.
  String get choiceNotSaved;

  /// Another server was added, but the earlier choice is still saved.
  String addedStillMoving(Uri added, String pending);

  /// An account without a name.
  String get unnamedAccount;

  /// Two saved accounts have the same label.
  String get accountLooksAlike;

  /// A saved account in the menu, with [email] only where the name is not enough.
  String accountOn(String who, String server, String? email);

  /// A saved account that cannot be opened for now.
  String get accountUnavailable;

  /// The way to the backup of this device.
  String get backup;

  /// The way to remove copies the app can no longer add.
  String get removeUnfinishedImports;

  /// Above a sign-in the library asks for.
  String get signInAgainForLibrary;

  /// Above a sign-in the backup asks for.
  String get signInAgainForBackup;

  /// Somebody else than [name] signed in.
  String otherAccountForBackup(String name);

  /// Closes a sign-in.
  String get cancelSignIn;

  /// The sign-in ended, but what is saved of it could not be checked.
  String get signOutUnchecked;

  /// How the last sign-out ended, and what to do next.
  String signOut(SignOutRecoveryStatus status);

  /// The button that opens the account of [who] on [server].
  String open(String who, String server, String? email);

  /// Like [open], where another sign-in to [server] is on screen.
  String openSignedIn(String who, String server, String? email);

  /// Asks before signing out.
  String get signOutQuestion;

  // Settings and the backup's one line.

  /// Settings.
  String get settings;

  /// Signed in.
  String get signedIn;

  /// Photo backup.
  String get photoBackup;

  /// What is backed up.
  String get whatIsBackedUp;

  /// Shared photos.
  String get sharedPhotos;

  /// Shared photos value.
  String get sharedPhotosValue;

  /// Unusable copies.
  String get unusableCopies;

  /// Account.
  String get account;

  /// Switch to.
  String switchTo(String who);

  /// About.
  String get about;

  /// Server.
  String get server;

  /// Version.
  String get version;

  /// Set up backup.
  String get setUpBackup;

  /// Backup problem.
  String get backupProblem;

  /// Backing up.
  String backingUp(int count);

  /// Backup needs you.
  String get backupNeedsYou;

  /// Backup failed.
  String backupFailed(int count);

  /// Check backup.
  String get checkBackup;

  /// Backup overdue.
  String get backupOverdue;

  /// To back up.
  String toBackUp(int count);

  /// Backed up.
  String backedUp(String when);

  /// The Library: its place in the bar and its title.
  String get library;

  /// The albums: their place in the bar and their title.
  String get albums;

  /// The search.
  String get search;

  /// Starts an album.
  String get newAlbum;

  /// The account button, once the account has a name.
  String accountOf(String name);

  /// Signed in, but another account may open next time.
  String get nextChoiceNotSaved;

  /// The stored choice could not be read, so nothing was switched.
  String get choiceNotRead;

  /// The account to switch to needs a new sign-in.
  String get switchNeedsSignIn;

  /// The account to switch to could not be checked, so nothing was switched.
  String get switchNotChecked;

  /// The account cannot be switched to now.
  String get switchNotPossible;

  /// The account changed while the person chose.
  String get switchChanged;

  /// Another account signed in than the one shown, so nothing was switched.
  String get otherAccountSignedIn;

  /// The next account could not be stored, so nobody was signed out.
  String get notSignedOut;

  /// Signing out has to wait for the account.
  String get signOutBusy;

  /// Whether the account could be signed out is not known.
  String get signOutNotVerified;

  /// The stored sign-in could not be removed, so the account stays signed in.
  String get signInNotRemoved;

  /// [backupNeedsYou] where there is little room.
  String get needsYouShort;

  /// [backupProblem] where there is little room.
  String get problemShort;

  /// [backedUp] on the last day, where there is little room.
  String get backedUpShort;

  /// [backedUp] some [days] ago, where there is little room.
  String backedUpDaysAgo(int days);

  /// Just now.
  String get justNow;

  /// Minutes ago.
  String minutesAgo(int minutes);

  /// Today at.
  String todayAt(String time);

  /// Yesterday at.
  String yesterdayAt(String time);

  /// Date at.
  String dateAt(String date, String time);

  /// Sign-out: backup stops.
  String get signOutStopsBackup;

  /// Sign-out: whether everything is backed up cannot be told.
  String get signOutUncounted;

  /// Sign-out: what is in Stube stays.
  String get signOutKeeps;

  /// Sign-out: shares still being added stop.
  String get signOutStopsShares;

  /// Sign-out: how many items are not backed up.
  String signOutWaiting(int count);

  /// Sign-out: how many items are not backed up at least, where the phone cannot be counted.
  String signOutAtLeast(int count);

  // Backup settings.

  /// Share new photos question.
  String get shareNewPhotosQuestion;

  /// Sharing unknown.
  String get sharingUnknown;

  /// New phone album photos shared.
  String get newPhoneAlbumPhotosShared;

  /// Turn off.
  String get turnOff;

  /// Turn off backup question.
  String get turnOffBackupQuestion;

  /// Turn off backup meaning.
  String get turnOffBackupMeaning;

  /// Reading settings.
  String get readingSettings;

  /// Saved.
  String get saved;

  /// Backup off.
  String get backupOff;

  /// Turn backup on.
  String get turnBackupOn;

  /// Albums in stube.
  String get albumsInStube;

  /// Create phone albums.
  String get createPhoneAlbums;

  /// Only added.
  String get onlyAdded;

  /// Turn off backup.
  String get turnOffBackup;

  /// Backed up stays.
  String get backedUpStays;
}

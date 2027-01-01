import 'package:stube_ui/stube_ui.dart' show shownAddress;

import '../account_selection.dart' show SignOutRecoveryStatus;
import '../counts.dart';
import '../device_word.dart';
import 'backup_words.dart';
import 'photos_texts.dart';

/// Photos in English.
class EnglishPhotosTexts extends PhotosTexts {
  /// Creates the texts.
  const EnglishPhotosTexts();

  static String get _device => deviceWord();

  @override
  BackupWords get backupWords => const EnglishBackupWords();

  @override
  String get welcome =>
      "Your family's photos, kept on your own server at home.";
  @override
  String get opening => 'Opening Stube Photos';
  @override
  String get tryAgain => 'Try again';
  @override
  String get useDifferentAddress => 'Use a different address';
  @override
  String get notPrivate =>
      "Can't keep your account private on this $_device right now. Try again.";
  @override
  String get noStorage =>
      "Stube Photos can't use this $_device's storage. Try again.";
  @override
  String get signInUnreadable =>
      "Couldn't read your saved sign-in from this $_device. Try again.";
  @override
  String get choiceUnreadable =>
      "Couldn't read the saved account choice. Try again before opening an account.";
  @override
  String get accountsBusy =>
      'Another task is using your saved accounts. Try again in a moment.';
  @override
  String get accountsUnreadable =>
      "Couldn't read your saved accounts from this $_device. Try again.";
  @override
  String get someAccountsUnreadable =>
      "Some saved account data on this $_device couldn't be read.";
  @override
  String get accountUnusable =>
      "A saved account on this $_device can't be used. Enter your server address to sign in again.";
  @override
  String get accountInUse =>
      'Another task is using your account. Try again in a moment.';
  @override
  String get accountNeedsSignIn =>
      'This account needs a new sign-in before it can be opened. Enter its server address or open another account.';
  @override
  String get signedOut => 'You were signed out. Sign in again.';
  @override
  String get signInUnfinished =>
      "Your last sign-in didn't finish. Sign in again.";
  @override
  String get signInUnfinishedServerUnknown =>
      "Your last sign-in didn't finish, and its server isn't saved on this $_device. Enter its address to sign in again.";
  @override
  String get serverUnknown =>
      "This account's server isn't saved on this $_device. Enter its address to sign in again.";
  @override
  String get setupChanged =>
      "This server's sign-in setup is not the one you signed in to, so the app won't use it. Check the address.";
  @override
  String unreachable(Uri server) =>
      "Couldn't reach ${shownAddress(server)}. Check your connection and try again.";
  @override
  String notStube(Uri server) =>
      "${shownAddress(server)} didn't answer like a Stube server. If you're on a public Wi-Fi or behind a proxy, sign in to the network and try again, or use a different address.";
  @override
  String setupWrong(Uri server) =>
      "${shownAddress(server)}'s sign-in setup didn't look right just now. Try again, or use a different address.";
  @override
  String insecure(Uri server) =>
      "${shownAddress(server)} isn't secure, so the app won't use it.";
  @override
  String notSaved(Uri server) =>
      "Couldn't save ${shownAddress(server)} on this $_device. Try again.";
  @override
  String unchecked(Uri server) =>
      "Couldn't check ${shownAddress(server)} right now. Try again.";
  @override
  String insecureClaim(Uri server) =>
      "${shownAddress(server)} pointed to an address that isn't secure. Use a different address.";
  @override
  String get savedHere => 'Saved on this $_device:';
  @override
  String get claimsNow => 'The server claims it is now at:';
  @override
  String keep(Uri old) => 'Keep ${shownAddress(old)}';
  @override
  String moved(Uri old, Uri moved) =>
      "${shownAddress(old)} says it's now at ${shownAddress(moved)}. Only continue if you expect this.";
  @override
  String accountStays(Uri old, Uri moved) =>
      'Your account on ${shownAddress(old)} stays as it is. You would sign in again on ${shownAddress(moved)}.';
  @override
  String kept(Uri old) =>
      'Kept ${shownAddress(old)}. Try again to check it, or use a different address.';
  @override
  String switchFailed(Uri old, Uri moved) =>
      "Couldn't switch ${shownAddress(old)} to ${shownAddress(moved)} right now. Try again.";
  @override
  String movedNotStube(Uri moved) =>
      "${shownAddress(moved)} didn't answer like a Stube server, so nothing changed. If you're on a public Wi-Fi or behind a proxy, sign in to the network and try again, or use a different address.";
  @override
  String movedSetupWrong(Uri moved) =>
      "${shownAddress(moved)}'s sign-in setup can't be used, so nothing changed. Use a different address.";
  @override
  String followed(Uri old, Uri moved) =>
      'You chose to follow ${shownAddress(old)} to ${shownAddress(moved)}. Sign in to ${shownAddress(moved)}.';
  @override
  String get followsServer => 'You chose to follow this server.';
  @override
  String dontFollow(Uri server) => "Don't follow ${shownAddress(server)}";
  @override
  String get choiceNotSaved =>
      "Couldn't save your choice on this $_device. Try again.";
  @override
  String addedStillMoving(Uri added, String pending) =>
      "Added ${shownAddress(added)}. This phone couldn't forget that you were moving to ${shownAddress(Uri.parse(pending))}.";
  @override
  String get unnamedAccount => 'Account';
  @override
  String get accountLooksAlike =>
      'This account looks like another saved account and cannot be distinguished.';
  @override
  String accountOn(String who, String server, String? email) =>
      '$who${email == null ? '' : ' ($email)'} on $server';
  @override
  String get accountUnavailable => "This account isn't available right now.";
  @override
  String get backup => 'Backup';
  @override
  String get removeUnfinishedImports => 'Remove unfinished imports';
  @override
  String get signInAgainForLibrary => 'Sign in again to view your library';
  @override
  String get signInAgainForBackup => 'Sign in again to carry on backing up';
  @override
  String otherAccountForBackup(String name) =>
      'That was a different account. Sign in as $name to carry on this $_device’s backup.';
  @override
  String get cancelSignIn => 'Cancel sign-in';
  @override
  String get signOutUnchecked =>
      'Stube ended this session, but Stube Photos couldn’t check or remove part of the saved sign-in on this $_device. Choose an account or sign in again.';
  @override
  String signOut(SignOutRecoveryStatus status) => switch (status) {
    SignOutRecoveryStatus.completed =>
      'Signed out on this $_device. Choose an account to open or sign in again.',
    SignOutRecoveryStatus.revocationUnconfirmed =>
      'Signed out on this $_device, but Stube couldn’t confirm that the session has ended. Choose an account or sign in again.',
    SignOutRecoveryStatus.revokedSecret =>
      'Stube ended this session, but part of the saved sign-in couldn’t be removed from this $_device. Choose an account or sign in again.',
    SignOutRecoveryStatus.record =>
      'The session ended, but Stube Photos couldn’t finish removing the account from this $_device. Choose an account or sign in again.',
    SignOutRecoveryStatus.cache => 'The session ended, but Stube Photos couldn’t finish removing the copies kept for viewing. Choose an account or sign in again.',
    SignOutRecoveryStatus.pending || SignOutRecoveryStatus.interrupted => 'Sign-out may not have finished. Choose an account to open or sign in again.',
    SignOutRecoveryStatus.secret => 'The account may still be signed in. Choose it to retry sign-out or choose another account.',
  };
  @override
  String open(String who, String server, String? email) =>
      'Open $who${email == null ? '' : ' ($email)'} on $server';
  @override
  String openSignedIn(String who, String server, String? email) =>
      'Open $who${email == null ? '' : ' ($email)'} (already signed in on $server)';
  @override
  String get signOutQuestion => 'Sign out of Stube Photos?';

  @override
  String get settings => 'Settings';

  @override
  String get signedIn => 'Signed in';

  @override
  String get photoBackup => 'Photo backup';

  @override
  String get whatIsBackedUp => 'What is backed up, and when';

  @override
  String get sharedPhotos => 'Shared photos';

  @override
  String get sharedPhotosValue => 'Progress and what was left out';

  @override
  String get unusableCopies => 'Stube Photos is holding copies it cannot use';

  @override
  String get account => 'Account';

  @override
  String switchTo(String who) => 'Switch to $who';

  @override
  String get about => 'About';

  @override
  String get server => 'Server';

  @override
  String get version => 'Version';

  @override
  String get setUpBackup => 'Set up backup';

  @override
  String get backupProblem => 'Backup problem';

  @override
  String backingUp(int count) =>
      count > 0 ? 'Backing up ${count.english}' : 'Backing up';

  @override
  String get backupNeedsYou => 'Backup needs you';

  @override
  String backupFailed(int count) => '${count.english} failed';

  @override
  String get checkBackup => 'Check backup';

  @override
  String get backupOverdue => 'Backup overdue';

  @override
  String toBackUp(int count) => '${count.english} to back up';

  @override
  String backedUp(String when) => 'Backed up $when';

  @override
  String get library => 'Library';

  @override
  String get albums => 'Albums';

  @override
  String get search => 'Search';

  @override
  String get newAlbum => 'New album';

  @override
  String accountOf(String name) => 'Account, $name';

  @override
  String get nextChoiceNotSaved =>
      "Signed in. This phone couldn't save which account to open next time.";

  @override
  String get choiceNotRead =>
      "Couldn't read the saved account choice. This account wasn't switched.";

  @override
  String get switchNeedsSignIn =>
      'This account needs a new sign-in before it can be opened.';

  @override
  String get switchNotChecked =>
      "Couldn't recheck this account. It wasn't switched.";

  @override
  String get switchNotPossible =>
      "This account isn't available to switch to right now.";

  @override
  String get switchChanged =>
      'This account changed while the picker was open. Choose again.';

  @override
  String get otherAccountSignedIn =>
      'That sign-in did not restore this account. No account was switched.';

  @override
  String get notSignedOut =>
      "Couldn't save the next account choice. This account wasn't signed out.";

  @override
  String get signOutBusy =>
      'This account is busy. It is still signed in; try signing out again.';

  @override
  String get signOutNotVerified =>
      "Stube Photos couldn't verify this account's sign-out state. It is still signed in; try again.";

  @override
  String get signInNotRemoved =>
      'This account is still signed in. Stube Photos couldn’t safely remove the saved sign-in; try again.';

  @override
  String get needsYouShort => 'Needs you';

  @override
  String get problemShort => 'Problem';

  @override
  String get backedUpShort => 'Backed up';

  @override
  String backedUpDaysAgo(int days) =>
      days == 1 ? '1 day ago' : '$days days ago';

  @override
  String get justNow => 'just now';

  @override
  String minutesAgo(int minutes) => '$minutes min ago';

  @override
  String todayAt(String time) => 'today at $time';

  @override
  String yesterdayAt(String time) => 'yesterday at $time';

  @override
  String dateAt(String date, String time) => '$date at $time';

  @override
  String get signOutStopsBackup =>
      'Nothing is backed up while you’re signed out.';

  @override
  String get signOutUncounted =>
      'Stube Photos can’t tell whether everything is backed up. Signing out doesn’t delete anything here, and nothing is backed up while you’re signed out.';

  @override
  String get signOutKeeps =>
      'Photos already in Stube stay there. If you sign in again, they aren’t sent twice.';

  @override
  String get signOutStopsShares =>
      'Shared items still being added stop, and you’d need to share them again. The originals stay where they are.';

  @override
  String signOutWaiting(int count) => count == 1
      ? '1 item isn’t backed up yet. Signing out doesn’t delete it, and nothing is backed up while you’re signed out.'
      : '${count.english} items aren’t backed up yet. Signing out doesn’t delete them, and nothing is backed up while you’re signed out.';

  @override
  String signOutAtLeast(int count) => 'At least ${signOutWaiting(count)}';

  @override
  String get shareNewPhotosQuestion => 'Share new photos too?';

  @override
  String get sharingUnknown =>
      'Stube couldn’t check whether this fills a shared album. New photos in a shared album are shared automatically, with the location they carry.';

  @override
  String get newPhoneAlbumPhotosShared =>
      'New photos from your phone albums will be shared automatically, with the location they carry.';

  @override
  String get turnOff => 'Turn off';

  @override
  String get turnOffBackupQuestion => 'Turn off backup?';

  @override
  String get turnOffBackupMeaning =>
      'Nothing new is backed up from this ${deviceWord()}. What is on Stube and on this ${deviceWord()} stays.';

  @override
  String get readingSettings => 'Reading your backup settings';

  @override
  String get saved => 'Saved.';

  @override
  String get backupOff =>
      'Backup is off. What is on Stube and on this ${deviceWord()} stays.';

  @override
  String get turnBackupOn => 'Turn backup on';

  @override
  String get albumsInStube => 'Albums in Stube';

  @override
  String get createPhoneAlbums => 'Create my phone albums in Stube';

  @override
  String get onlyAdded =>
      'Photos and videos are only added. Nothing in Stube is deleted.';

  @override
  String get turnOffBackup => 'Turn off backup';

  @override
  String get backedUpStays => 'What is already backed up stays';
}

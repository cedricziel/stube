import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../byte_size.dart';
import '../import/foreground_import.dart'
    show LibraryCheck, LibraryCheckOutcome;
import '../import/import_gate.dart' show ImportRecoveryOutcome;
import '../import/import_reasons.dart';
import 'import_words_de.dart';

/// The words of "Shared photos": the page, the row and the files of each share, the questions
/// they ask, and the tray over the library. Never a file name, a path, an id or an error text.
abstract class ImportWords {
  /// For the languages.
  const ImportWords();

  /// The words in [language].
  static ImportWords inLanguage(StubeLanguage language) => switch (language) {
    StubeLanguage.english => const EnglishImportWords(),
    StubeLanguage.german => const GermanImportWords(),
    StubeLanguage.germanFormal => const GermanImportWords(formal: true),
  };

  /// The words for a part that English screens share: German only under a translated one.
  static ImportWords of(BuildContext context) =>
      inLanguage(StubeTranslated.languageOf(context));

  // The page.

  /// The page's title.
  String get title;

  /// Nobody is signed in.
  String get noAccount;

  /// Under [noAccount].
  String get noAccountNote;

  /// While the shares are read.
  String get reading;

  /// The shares could not be read, and none is known.
  String get unread;

  /// Under [unread].
  String get unreadNote;

  /// Reads again.
  String get tryAgain;

  /// [tryAgain] while it does.
  String get tryingAgain;

  /// There is no share.
  String get empty;

  /// Under [empty].
  String get emptyNote;

  /// The shares shown are from an earlier read.
  String get outOfDate;

  // The row of one share.

  /// How many files were added and, when there are any, left out.
  String counts(int added, int total, int leftOut);

  /// A cancelled share that had added files, with its [counts].
  String stoppedAfter(String counts);

  /// A cancelled share that had added none.
  String get stoppedBefore;

  /// The cancel is on its way.
  String get cancelling;

  /// Another share runs first.
  String get queued;

  /// The files are read.
  String get preparing;

  /// The server is asked what it has.
  String get planning;

  /// Files are on their way.
  String get uploading;

  /// The share is paused, with the sentence that says [why].
  String paused(String why);

  /// Every file was added or left out.
  String get done;

  /// The share or a file was cancelled.
  String get cancelled;

  /// When it was shared: [when] is a time such as "today at 14:00".
  String shared(String when);

  /// It goes on without the app being open.
  String get goesOn;

  /// It goes on the next time the app is open.
  String get goesOnLater;

  /// The cancel did not work.
  String get cancelFailed;

  /// Copies of an ended share are still there.
  String get copiesLeft;

  /// The server is asked.
  String get working;

  /// A decision could not be carried out.
  String get tryThatAgain;

  /// Looks the files up in the library.
  String get checkLibrary;

  /// Opens the list of files.
  String get showFiles;

  /// Closes it.
  String get hideFiles;

  /// Tries [copiesLeft] again.
  String get removeCopies;

  /// Adds to an album although others see it.
  String get addAnyway;

  /// Asks for another album.
  String get anotherAlbum;

  /// Leaves the album out.
  String get skipAlbum;

  /// Imports into a folder although others see it.
  String get importAnyway;

  /// Imports into a new folder that nobody else sees.
  String get newFolder;

  /// Goes on over mobile data, with the bytes [left] when they are known.
  String mobileData(int? left);

  /// Does it again.
  String get retry;

  /// Gives up on it.
  String get discard;

  /// Goes on with a paused share.
  String get resume;

  /// Stops the share, or closes a question.
  String get cancel;

  /// [cancel] after it did not work.
  String get cancelAgain;

  /// Closes a message.
  String get close;

  /// The album is not what it was when it was shown.
  String get albumChanged;

  /// The folder is not what it was when it was shown.
  String get folderChanged;

  /// The folder could not be checked.
  String get folderUnreadable;

  /// A new folder would be shared too.
  String get noPrivateFolder;

  /// Nothing is left to decide.
  String get notWaiting;

  /// Asks before the unfinished files are discarded.
  String get discardAllTitle;

  /// Under [discardAllTitle]; [maybeAdded] when some may be in the library.
  String discardAllNote({required bool maybeAdded});

  /// What the look into the library found.
  String library(LibraryCheck result);

  // The album and the folder.

  /// The album is gone.
  String get albumGone;

  /// Asks before adding to the album [name].
  String addAnywayTitle(String? name);

  /// There is no album to choose.
  String get noOtherAlbum;

  /// Takes the chosen album.
  String get useAlbum;

  /// Asks before the album is left out.
  String get skipAlbumTitle;

  /// Under [skipAlbumTitle].
  String get skipAlbumNote;

  /// Asks before importing into a shared folder.
  String get importAnywayTitle;

  /// Under [importAnywayTitle]; [folder] is its name, when it is known.
  String importAnywayNote(String? folder);

  /// Asks before a new folder is made.
  String get newFolderTitle;

  /// Under [newFolderTitle]; [folder] is the name of the one before.
  String newFolderNote(String? folder);

  /// Makes the folder.
  String get useNewFolder;

  // The files of one share.

  /// While the files are read.
  String get readingFiles;

  /// The files could not be read.
  String get filesUnread;

  /// Files are on their way.
  String get filesGoOn;

  /// The share moved on before the action.
  String get nothingChanged;

  /// Does all of them again.
  String get retryAll;

  /// Asks before one file is discarded.
  String get discardTitle;

  /// Under [discardTitle]; [maybeAdded] when it may be in the library.
  String discardNote({required bool maybeAdded});

  /// [retry] as a screen reader says it.
  String retryNamed(String file);

  /// [discard] as a screen reader says it.
  String discardNamed(String file);

  /// A file without a name, by its place in the share.
  String unnamed(int position, int total, {required bool video});

  /// The file was not taken.
  String get leftOut;

  /// It was in the share twice.
  String get twice;

  /// The file is too large.
  String get tooLarge;

  /// Under [tooLarge].
  String get tooLargeNote;

  /// Under [cancelled], for a file.
  String get stopped;

  /// The file waits for the person.
  String get needsYou;

  /// Under [needsYou] when the reason is not known.
  String get notAdded;

  /// The file waits.
  String get waiting;

  /// It waits for the network.
  String get waitingForConnection;

  /// The server lost it and gets it again.
  String get sendingAgain;

  /// It was there before.
  String get alreadyThere;

  /// It is there and the server still works on it.
  String get addedPreparing;

  /// Under [alreadyThere] while the album waits.
  String get albumWhenReady;

  /// Under [addedPreparing].
  String get uploadedAlbumWhenReady;

  /// It is compared with the library.
  String get checking;

  /// Under [checking].
  String get checkingNote;

  /// How much of it is up.
  String percent(int done);

  /// It is put into the library.
  String get adding;

  /// Under [adding].
  String get addingNote;

  /// Its turn comes.
  String get ready;

  /// The look into the library did not find it.
  String get notFound;

  /// Under [notFound].
  String get notFoundNote;

  /// Under [alreadyThere]; [inAlbum] says whether the album took it, null without an album.
  String nothingUploaded({bool? inAlbum});

  /// It is in the library but not in the album.
  String get addedToLibrary;

  /// Under [addedToLibrary].
  String get notInAlbum;

  /// It is where it should be.
  String get added;

  /// Under [added].
  String inLibrary({required bool album});

  // Why a share or a file waits.

  /// The reason [key] of [ImportReasons.table].
  String reason(String key);

  /// A reason the app does not know, that the person has to end.
  String get resumeToTryAgain;

  /// A reason the app does not know, that ends by itself.
  String get waitingToTryAgain;

  // The tray over the library.

  /// What a screen reader calls the tray.
  String get trayLabel;

  /// What a tap does, for a screen reader.
  String get trayHint;

  /// [shares] wait for the person.
  String trayNeedsYou(int shares);

  /// [shares] are on their way.
  String trayUploading(int shares);

  /// [shares] wait for something else.
  String trayPaused(int shares);

  /// [why] a share waits for the person, and that a tap opens the page.
  String trayTap(String why);

  // Copies the app holds and can no longer add.

  /// Asks before they are removed.
  String get removeUnfinishedTitle;

  /// Under [removeUnfinishedTitle], on this [device] ("iPhone", "phone").
  String removeUnfinishedNote(String device);

  /// Removes them.
  String get remove;

  /// What came of it.
  String removal(ImportRecoveryOutcome outcome);
}

/// English.
class EnglishImportWords extends ImportWords {
  /// Creates the words.
  const EnglishImportWords();

  @override
  String get title => 'Shared photos';
  @override
  String get noAccount => 'No account is open';
  @override
  String get noAccountNote => 'Sign in to see what is importing.';
  @override
  String get reading => 'Reading your shared photos';
  @override
  String get unread => "Couldn't read your shared photos";
  @override
  String get unreadNote => 'What is importing is not known right now.';
  @override
  String get tryAgain => 'Try again';
  @override
  String get tryingAgain => 'Trying again';
  @override
  String get empty => 'No imports';
  @override
  String get emptyNote =>
      'Photos and videos you share to Stube are listed here while they import.';
  @override
  String get outOfDate =>
      "Couldn't update your shared photos. What you see may be out of date.";

  @override
  String counts(int added, int total, int leftOut) =>
      '$added of $total added${leftOut > 0 ? ' · $leftOut left out' : ''}';
  @override
  String stoppedAfter(String counts) => '$counts before you stopped';
  @override
  String get stoppedBefore => 'Nothing had been added';
  @override
  String get cancelling => 'Cancelling';
  @override
  String get queued => 'Waiting for the earlier share';
  @override
  String get preparing => 'Preparing';
  @override
  String get planning => 'Checking what is already in your library';
  @override
  String get uploading => 'Uploading';
  @override
  String paused(String why) => 'Paused. $why';
  @override
  String get done => 'Done';
  @override
  String get cancelled => 'Cancelled';
  @override
  String shared(String when) => 'Shared $when';
  @override
  String get goesOn => 'This goes on when you leave Stube Photos.';
  @override
  String get goesOnLater =>
      'If you leave Stube Photos, this continues when you open it again.';
  @override
  String get cancelFailed => "Couldn't cancel. Try again.";
  @override
  String get copiesLeft => "Couldn't remove temporary copies.";
  @override
  String get working => 'Working…';
  @override
  String get tryThatAgain => "Couldn't do that. Try again.";
  @override
  String get checkLibrary => 'Check in the library';
  @override
  String get showFiles => 'Show files';
  @override
  String get hideFiles => 'Hide files';
  @override
  String get removeCopies => 'Remove temporary copies';
  @override
  String get addAnyway => 'Add anyway';
  @override
  String get anotherAlbum => 'Choose another album';
  @override
  String get skipAlbum => 'Skip the album';
  @override
  String get importAnyway => 'Import anyway';
  @override
  String get newFolder => 'Choose a new private folder';
  @override
  String mobileData(int? left) =>
      'Use mobile data for this share${left == null ? '' : ' (${byteSize(left)})'}';
  @override
  String get retry => 'Retry';
  @override
  String get discard => 'Discard';
  @override
  String get resume => 'Resume';
  @override
  String get cancel => 'Cancel';
  @override
  String get cancelAgain => 'Cancel again';
  @override
  String get close => 'Close';
  @override
  String get albumChanged =>
      'The album changed. Choose another album or skip the album.';
  @override
  String get folderChanged =>
      'Who can see the folder changed. Look at it again before you import.';
  @override
  String get folderUnreadable =>
      "Couldn't check the folder just now. Nothing was imported.";
  @override
  String get noPrivateFolder =>
      'A folder above it is shared, so a new folder here would be shared too. '
      'Nothing was made.';
  @override
  String get notWaiting => 'This share is not waiting for a decision any more.';
  @override
  String get discardAllTitle => 'Discard what did not finish?';
  @override
  String discardAllNote({required bool maybeAdded}) =>
      'The copies Stube Photos kept are deleted. The originals stay where they are.'
      '${maybeAdded ? ' Some may already be in your library.' : ''}';
  @override
  String library(LibraryCheck result) => switch (result.outcome) {
    LibraryCheckOutcome.checked when result.notFound == 0 =>
      result.found == 1
          ? 'The file is in your library.'
          : 'All ${result.found} files are in your library.',
    LibraryCheckOutcome.checked =>
      '${result.notFound == 1 ? '1 file' : '${result.notFound} files'} not '
          'found in your library, ${result.found} found. A file not found may '
          'still be processing, or be hidden or in the trash.',
    LibraryCheckOutcome.nothing => 'There is nothing to look up in this share.',
    LibraryCheckOutcome.notNow => "This share isn't finished.",
    LibraryCheckOutcome.denied => "This account can't look in the library.",
    LibraryCheckOutcome.rateLimited => 'Stube is busy. Try again in a moment.',
    LibraryCheckOutcome.couldNotCheck =>
      "Couldn't check the library. This does not mean the files are missing.",
  };

  @override
  String get albumGone =>
      "This album isn't available any more. Choose another album or skip the album.";
  @override
  String addAnywayTitle(String? name) =>
      'Add to ${name ?? 'this album'} anyway?';
  @override
  String get noOtherAlbum => 'There is no other album to add to.';
  @override
  String get useAlbum => 'Use this album';
  @override
  String get skipAlbumTitle => 'Skip the album?';
  @override
  String get skipAlbumNote =>
      'The photos stay in your library. Photos of this share that are already '
      'in the album stay there; the others are not added to an album.';
  @override
  String get importAnywayTitle => 'Import into the shared folder anyway?';
  static String _folder(String? name) => name == null || name.isEmpty
      ? 'The folder for shares'
      : 'The folder "$name"';
  @override
  String importAnywayNote(String? folder) =>
      '${_folder(folder)} is visible to other people. Photos imported into it, '
      'with their location, are too.';
  @override
  String get newFolderTitle => 'Use a new private folder?';
  @override
  String newFolderNote(String? folder) =>
      'Stube Photos makes a new folder that is not shared and imports there. '
      '${_folder(folder)} and what is in it stay as they are.';
  @override
  String get useNewFolder => 'Use a new folder';

  @override
  String get readingFiles => 'Reading the files';
  @override
  String get filesUnread => "Couldn't read the files.";
  @override
  String get filesGoOn => 'Continues by itself while Stube Photos is open.';
  @override
  String get nothingChanged => 'Nothing changed. The share has moved on.';
  @override
  String get retryAll => 'Retry all';
  @override
  String get discardTitle => 'Discard this file?';
  @override
  String discardNote({required bool maybeAdded}) =>
      'The copy Stube Photos kept is deleted. The original stays where it is.'
      '${maybeAdded ? ' It may already be in your library.' : ''}';
  @override
  String retryNamed(String file) => 'Retry $file';
  @override
  String discardNamed(String file) => 'Discard $file';
  @override
  String unnamed(int position, int total, {required bool video}) =>
      '${video ? 'Video' : 'Photo'} $position of $total';
  @override
  String get leftOut => 'Left out';
  @override
  String get twice => 'The same file was in this share twice.';
  @override
  String get tooLarge => 'Too large';
  @override
  String get tooLargeNote => 'Stube does not take files this big.';
  @override
  String get stopped => 'Adding it was stopped.';
  @override
  String get needsYou => 'Needs you';
  @override
  String get notAdded => 'This file could not be added.';
  @override
  String get waiting => 'Waiting';
  @override
  String get waitingForConnection => 'Waiting for a connection.';
  @override
  String get sendingAgain => 'Stube lost an upload. Sending it again.';
  @override
  String get alreadyThere => 'Already in your library';
  @override
  String get addedPreparing => 'Added, preparing';
  @override
  String get albumWhenReady => 'It goes into the album when it is ready.';
  @override
  String get uploadedAlbumWhenReady =>
      'Uploaded. It goes into the album when it is ready.';
  @override
  String get checking => 'Checking';
  @override
  String get checkingNote => 'Checking if it is in your library already.';
  @override
  String percent(int done) => '$done%';
  @override
  String get adding => 'Adding';
  @override
  String get addingNote => 'Adding it to your library.';
  @override
  String get ready => 'Ready to be added.';
  @override
  String get notFound => 'Not found';
  @override
  String get notFoundNote =>
      'Not found in your library. It may still be processing, or be hidden or in the trash.';
  @override
  String nothingUploaded({bool? inAlbum}) =>
      'Left out; nothing was uploaded.${switch (inAlbum) {
        true => ' It is in the album.',
        false => ' Not added to the album.',
        null => '',
      }}';
  @override
  String get addedToLibrary => 'Added to your library';
  @override
  String get notInAlbum => 'Not added to the album.';
  @override
  String get added => 'Added';
  @override
  String inLibrary({required bool album}) =>
      album ? 'In your library and in the album.' : 'In your library.';

  @override
  String reason(String key) => ImportReasons.table[key]!.words;
  @override
  String get resumeToTryAgain => 'Resume to try again.';
  @override
  String get waitingToTryAgain => 'Waiting to try again.';

  @override
  String get trayLabel => 'Shares in progress';
  @override
  String get trayHint => 'Opens Shared photos';
  @override
  String trayNeedsYou(int shares) =>
      shares > 1 ? '$shares shares need you' : 'A share needs you';
  @override
  String trayUploading(int shares) =>
      shares > 1 ? 'Uploading $shares shares' : 'Uploading';
  @override
  String trayPaused(int shares) =>
      shares > 1 ? '$shares shares paused' : 'Paused';
  @override
  String trayTap(String why) => '$why Tap to open Shared photos.';

  @override
  String get removeUnfinishedTitle => 'Remove unfinished imports?';
  @override
  String removeUnfinishedNote(String device) =>
      'Stube Photos cannot tell whether what was shared to this account was '
      'cleaned up when it was signed out, so it keeps those copies and adds '
      'nothing new. Removing them deletes the unfinished import copies '
      'Stube Photos holds on this $device for this account. Shared '
      'items that were not added yet are lost and would need sharing again. '
      'Your originals on the $device are not touched, and photos '
      'already in your Stube library stay.';
  @override
  String get remove => 'Remove';
  @override
  String removal(ImportRecoveryOutcome outcome) => switch (outcome) {
    ImportRecoveryOutcome.cleared => 'Unfinished imports removed.',
    ImportRecoveryOutcome.notNeeded => 'There was nothing to remove.',
    ImportRecoveryOutcome.inUse => 'Stube Photos is busy with this account, so nothing was removed. Try again in a moment.',
    ImportRecoveryOutcome.cannotCheck => 'Stube Photos could not check this account, so nothing was removed. Try again later.',
    ImportRecoveryOutcome.changed =>
      'Something changed for this account, so nothing was removed.',
    ImportRecoveryOutcome.failed =>
      'Some unfinished imports could not be removed yet. Try again later.',
  };
}

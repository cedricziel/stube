import '../sharing/share_upload.dart' show ShareProblem;

/// What Hub says while files go in or out by hand: a file sent as a guest, files that another app
/// shares, and the checked copy of a folder.
abstract class TransfersTexts {
  /// For the languages.
  const TransfersTexts();

  /// Leaves without doing it.
  String get cancel;

  /// Leaves when nothing more can happen.
  String get close;

  /// Leaves after it worked.
  String get done;

  /// The title of the guest's page.
  String get guestTitle;

  /// Its title once the server has the file.
  String get guestReceived;

  /// Where the guest gets the link.
  String get guestHow;

  /// Asks the guest to check the server's address.
  String get guestCheckServer;

  /// The folder that takes the file.
  String guestFolder(String id);

  /// What the guest may send.
  String get guestLimit;

  /// The button that reads the link.
  String get guestPaste;

  /// The button that accepts the server.
  String get guestConfirm;

  /// The button that opens the picker.
  String get guestChoose;

  /// The button that sends, [again] after no answer came.
  String guestSend({required bool again});

  /// On the button while it works.
  String get working;

  /// Said by the progress of the guest's file.
  String get guestSending;

  /// The clipboard has no link to a request.
  String get guestNoLink;

  /// The request is closed or was never there.
  String get guestClosed;

  /// The server may or may not have the file.
  String get guestUncertain;

  /// The server does not take the file.
  String get guestRefused;

  /// The request can take nothing more.
  String get guestFull;

  /// The clipboard, the server's answer or the file could not be read.
  String get guestUnreadable;

  /// The title of the page for shared files.
  String get shareTitle;

  /// Asks whether to send [count] files to [household], if its name is known, on [host].
  String shareQuestion(int count, String? household, String host);

  /// Heads the apps that can take the files.
  String get shareTo;

  /// Said by the mark on the chosen app.
  String get chosen;

  /// The only app that can take the files.
  String shareGoesTo(String app);

  /// Said by the progress of the shared files.
  String get uploading;

  /// The button that sends the shared files.
  String get send;

  /// On that button while it works.
  String get sending;

  /// The other app no longer offers the files.
  String get shareGone;

  /// The apps that take files are not known, because the server did not answer.
  String get shareAppsUnknown;

  /// They are not known, because the server answered for another household.
  String get shareAppsOther;

  /// No app takes the files.
  String get shareNoApp;

  /// The server dropped the files before [app] took them.
  String shareExpired(String app);

  /// The server has the files, but [app] did not take them.
  String shareNotTaken(String app);

  /// Why the upload stopped. A quota names its level in [scope]; nothing here comes from the
  /// server's text.
  String shareProblem(ShareProblem problem, {String? scope});

  /// Said while the folders are read.
  String get copyLoading;

  /// The folders could not be read.
  String get copyNotLoaded;

  /// There is no folder to copy.
  String get copyNoFolders;

  /// While the copy is made.
  String get copying;

  /// What a checked copy is, above the folders.
  String get copyHow;

  /// Below the name of each folder.
  String get copyChoose;

  /// The copy did not finish.
  String get copyInterrupted;

  /// The button of the Mac's own window that chooses the destination.
  String get copyHere;

  /// Nobody chose a destination.
  String get copyNone;

  /// The first line of the report: the new folder and how many files are the same as on the server.
  String copyVerified(String folder, int files);

  /// Heads what is missing in the copy.
  String get copyIncomplete;

  /// The file at [path] is not the same as on the server.
  String copyMismatch(String path);

  /// Something below [path] has a name that this Mac must not get.
  String copyUnsafeName(String path);

  /// [path] was left out.
  String copySkipped(String path);

  /// [path] could not be copied or checked.
  String copyFailed(String path);

  /// The content of [path] changed meanwhile.
  String copyChanged(String path);

  /// The folder [name] could not be checked.
  String copyUnchecked(String name);
}

/// English.
class EnglishTransfersTexts extends TransfersTexts {
  /// Creates the texts.
  const EnglishTransfersTexts();

  @override
  String get cancel => 'Cancel';
  @override
  String get close => 'Close';
  @override
  String get done => 'Done';
  @override
  String get guestTitle => 'Send a file as a guest';
  @override
  String get guestReceived => 'File received';
  @override
  String get guestHow =>
      'Copy the private link from the person requesting a file.';
  @override
  String get guestCheckServer =>
      'Check this server with the sender before sharing your link with it.';
  @override
  String guestFolder(String id) => 'Folder ID\n$id';
  @override
  String get guestLimit => 'Choose one file up to 100 MB.';
  @override
  String get guestPaste => 'Paste request link';
  @override
  String get guestConfirm => 'Confirm server';
  @override
  String get guestChoose => 'Choose file';
  @override
  String guestSend({required bool again}) => again ? 'Retry send' : 'Send file';
  @override
  String get working => 'Working…';
  @override
  String get guestSending => 'Sending file';
  @override
  String get guestNoLink => 'Copy an HTTPS file request link first.';
  @override
  String get guestClosed =>
      'Request unavailable. Check the link with the sender.';
  @override
  String get guestUncertain =>
      'No receipt yet. Retry here to avoid sending a duplicate.';
  @override
  String get guestRefused => 'File not accepted. Choose a file up to 100 MB.';
  @override
  String get guestFull =>
      "This request can't take any more files right now. Tell the person who "
      'sent you the link.';
  @override
  String get guestUnreadable => 'Could not read the link or file. Try again.';
  @override
  String get shareTitle => 'Share to Stube';
  @override
  String shareQuestion(int count, String? household, String host) =>
      'Send ${count == 1 ? 'this file' : '$count files'} '
      'to ${household ?? 'this household'} on $host?';
  @override
  String get shareTo => 'Send to';
  @override
  String get chosen => 'Chosen';
  @override
  String shareGoesTo(String app) => 'It goes to $app.';
  @override
  String get uploading => 'Uploading';
  @override
  String get send => 'Send';
  @override
  String get sending => 'Sending…';
  @override
  String get shareGone => 'That share is no longer available. Share it again.';
  @override
  String get shareAppsUnknown =>
      "Couldn't check which apps take files. Check your connection and share again.";
  @override
  String get shareAppsOther =>
      "Couldn't check which apps take files. Share again.";
  @override
  String get shareNoApp => 'No module accepts this type.';
  @override
  String shareExpired(String app) =>
      'The upload expired before $app could take it. Share the file again.';
  @override
  String shareNotTaken(String app) =>
      "The files uploaded, but $app couldn't take them. Try again.";
  @override
  String shareProblem(
    ShareProblem problem, {
    String? scope,
  }) => switch (problem) {
    ShareProblem.quota => switch (scope) {
      'account' =>
        'Your storage is full. Delete files for good or ask a household '
            'admin for more space.',
      // Deleting frees a household's space only once the server cleans up.
      'household' =>
        "This household's storage is full. Ask a household admin for more "
            'space.',
      'instance' =>
        'The server is out of space. Ask whoever runs it to make room.',
      _ => 'There is no space left for this upload. Ask a household admin.',
    },
    ShareProblem.forbidden => "You can't upload files to this household.",
    ShareProblem.tooLarge => 'That file is larger than this server accepts.',
    ShareProblem.signIn => 'Your sign-in ended. Sign in again.',
    ShareProblem.offline =>
      "Couldn't reach the server. Check your connection and try again.",
    ShareProblem.unreadable => "Couldn't read a shared file. Share it again.",
    ShareProblem.notSupported => 'Only PDF files can be shared to Hub.',
    ShareProblem.failed => "Couldn't upload the file. Try again.",
  };
  @override
  String get copyLoading => 'Reading Home…';
  @override
  String get copyNotLoaded => 'Could not read Home. Reopen to retry.';
  @override
  String get copyNoFolders => 'No managed folders in Home.';
  @override
  String get copying =>
      'Copying and checking files… Go back to stop. Partial files may remain.';
  @override
  String get copyHow =>
      'Choose a folder in Home, then a private destination outside synced folders. Each copy includes hidden files and stays on this Mac even if access ends. Edits won’t sync.';
  @override
  String get copyChoose => 'Choose destination…';
  @override
  String get copyInterrupted =>
      'Copy interrupted. Check the destination for partial files.';
  @override
  String get copyHere => 'Save new copy here';
  @override
  String get copyNone => 'No copy made.';
  @override
  String copyVerified(String folder, int files) => '$folder · $files verified';
  @override
  String get copyIncomplete => 'Incomplete';
  @override
  String copyMismatch(String path) => '$path — checksum mismatch';
  @override
  String copyUnsafeName(String path) => '$path — unsafe name skipped';
  @override
  String copySkipped(String path) => '$path — skipped';
  @override
  String copyFailed(String path) => '$path — could not copy or check';
  @override
  String copyChanged(String path) => '$path — listing changed';
  @override
  String copyUnchecked(String name) => '$name — could not check the folder';
}

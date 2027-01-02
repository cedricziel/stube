import 'package:stube_core/reviewed_edit.dart';

import '../mac_enrollment.dart';
import '../mac_stop.dart';

/// What Hub on the Mac says about the folder it keeps offline: the folder, sending an edit from it
/// and stopping it from another device.
abstract class MacTexts {
  /// For the languages.
  const MacTexts();

  /// The title of the page.
  String get folderTitle;

  /// The person's own files, where the folder is.
  String get home;

  /// The [folder] in the person's own files.
  String inHome(String folder);

  /// The folder [name] on this Mac.
  String inDocuments(String name);

  /// What the folder does.
  String get about;

  /// Before the first copy: who could read it.
  String get askCreate;

  /// The button that makes the first copy.
  String get create;

  /// The button that compares the folder with the server.
  String get checkNow;

  /// The button that reads the list of folders again.
  String get reload;

  /// Leaves without doing it.
  String get cancel;

  /// Leaves when nothing more can happen.
  String get close;

  /// The button that shows the folder.
  String get openFinder;

  /// The button that ends syncing.
  String get stopFolder;

  /// Under a document that changed here and on the server.
  String get reviewBoth;

  /// Under a document that changed here.
  String get reviewEdit;

  /// The row that opens the recovery copies.
  String get recovery;

  /// What they are.
  String get recoveryMeaning;

  /// An unsent edit was damaged when the folder was stopped.
  String get unreadable;

  /// Its data is in the folder [name].
  String unreadableValue(String name);

  /// How many edits wait, and when the last check ended.
  String counts(int pending, int review, String? checked);

  /// The server named another household.
  String get replaced;

  /// A document is being read.
  String get readingEdit;

  /// The documents here are being compared.
  String get checkingEdits;

  /// The page opens.
  String get looking;

  /// The server is told of a stop.
  String get reportingStop;

  /// The server is asked for the other Macs.
  String get checkingServer;

  /// Stopping from elsewhere is being set up.
  String get settingUpStop;

  /// A check begins.
  String get checkingAccess;

  /// A stop runs.
  String get stopping;

  /// The recovery copies are being opened.
  String get openingRecovery;

  /// They are open.
  String get recoveryShown;

  /// The folders are being read.
  String get checkingHome;

  /// The folder is being opened.
  String get openingFinder;

  /// It is open.
  String get openedFinder;

  /// A check was interrupted.
  String get copyPaused;

  /// There is nothing to choose.
  String get noFolders;

  /// A stop finished.
  String get stopped;

  /// A stop finished, but the server does not know.
  String get stoppedUnshared;

  /// The document changed again before the review.
  String get editChanged;

  /// The kept copy of the server's version changed.
  String get siblingChanged;

  /// The folder is there.
  String get ready;

  /// The folders are listed.
  String get chooseFolder;

  /// Why a stop left the folder paired.
  String held(HeldStop why);

  /// The folder must be stopped, and [why] that has not worked so far.
  String paused(HeldStop? why);

  /// The answer to a stop that [why] prevented.
  String stopHeld(HeldStop why);

  /// The wish to stop could not be written down.
  String get stopNotSaved;

  /// The stop did not finish.
  String get stopNotDone;

  /// The server did not confirm this Mac.
  String get notConfirmed;

  /// The server refused the folder.
  String get refused;

  /// Something else went wrong.
  String get notFinished;

  /// How far a check is.
  String progress(int done, int total);

  /// What a check found, and whether the server was told.
  String result({
    required int verified,
    required int skipped,
    required int different,
    required bool reported,
  });

  /// Stopping this folder from elsewhere.
  String get remoteStop;

  /// It is not set up; [signIn] when that needs more rights.
  String remoteStopOff({required bool signIn});

  /// Other devices can stop the folder.
  String get remoteStopOn;

  /// Another device asked for it.
  String get remoteStopAsked;

  /// The server does not know this Mac yet.
  String get remoteStopWaiting;

  /// The server cannot do it.
  String get remoteStopMissing;

  /// Setting it up failed.
  String get remoteStopFailed;

  /// What allowing it means.
  String get remoteStopAbout;

  /// Heads the Macs that are set up.
  String get otherMacs;

  /// After a Mac that shall stop.
  String get stopRequested;

  /// Asks for a description.
  String get whichMac;

  /// What the server learns.
  String get whichMacAbout;

  /// The words for a description.
  String label(MacLabel label);

  /// The button that allows it.
  String get allowRemoteStop;

  /// Above a document that changed on both sides.
  String get bothChanged;

  /// The server's version of it.
  String filesVersion(int version);

  /// The row that shows that version.
  String get showCopy;

  /// It could not be shown.
  String get copyNotShown;

  /// The button that interrupts sending.
  String get stopSending;

  /// The button that sends nothing.
  String get keepBoth;

  /// The button that replaces the document.
  String get send;

  /// The same when both sides changed.
  String get sendMac;

  /// Before sending.
  String get replaces;

  /// Sending begins.
  String get preparing;

  /// How much arrived.
  String sending(int bytes);

  /// How sending ended.
  String outcome(EditOutcome outcome);

  /// The file beside an unsent edit that could not be read while the folder [name] was stopped.
  String unreadableNote(String name);
}

/// English.
class EnglishMacTexts extends MacTexts {
  /// Creates the texts.
  const EnglishMacTexts();

  @override
  String get folderTitle => 'Offline folder';
  @override
  String get home => 'Home';
  @override
  String inHome(String folder) => 'Home / $folder';
  @override
  String inDocuments(String name) => 'Hub Documents / $name';
  @override
  String get about =>
      'Hub receives documents up to 16 MiB and updates unchanged copies. Subfolders are skipped. New files stay local. Only Send replaces a document in Files.';
  @override
  String get askCreate =>
      'Copies stay on this Mac even if you lose access to the folder. '
      'If you share or lose this Mac, someone else could read them.\n\n'
      'Create a new private folder in Hub’s Documents on this Mac?';
  @override
  String get create => 'Create private copy';
  @override
  String get checkNow => 'Check now';
  @override
  String get reload => 'Reload';
  @override
  String get cancel => 'Cancel';
  @override
  String get close => 'Close';
  @override
  String get openFinder => 'Open in Finder';
  @override
  String get stopFolder => 'Stop and keep files';
  @override
  String get reviewBoth => 'Review both copies';
  @override
  String get reviewEdit => 'Review edit';
  @override
  String get recovery => 'Open recovery copies';
  @override
  String get recoveryMeaning =>
      'Previous copies and edits saved during updates are in Hub’s Documents.';
  @override
  String get unreadable => 'An unsent copy could not be read';
  @override
  String unreadableValue(String name) =>
      'Hub kept its data unchanged in Hub Documents / $name. Remove that folder when you no longer need it.';
  @override
  String counts(int pending, int review, String? checked) =>
      '$pending pending · $review need review\n'
      '${checked == null ? 'No completed check yet.' : 'Last check completed $checked'}';
  @override
  String get replaced =>
      'Another household is active now. Your files are safe. Go back and switch households in Settings to use this folder.';
  @override
  String get readingEdit => 'Reading edit…';
  @override
  String get checkingEdits => 'Checking local edits…';
  @override
  String get looking => 'Looking for your offline folder…';
  @override
  String get reportingStop => 'Reporting the last stop…';
  @override
  String get checkingServer => 'Checking your server…';
  @override
  String get settingUpStop => 'Setting up remote stop…';
  @override
  String get checkingAccess => 'Checking access…';
  @override
  String get stopping => 'Stopping…';
  @override
  String get openingRecovery => 'Opening recovery copies…';
  @override
  String get recoveryShown => 'Recovery copies shown in Finder.';
  @override
  String get checkingHome => 'Checking Home…';
  @override
  String get openingFinder => 'Opening Finder…';
  @override
  String get openedFinder => 'Opened in Finder.';
  @override
  String get copyPaused => 'Check paused. Your files are safe.';
  @override
  String get noFolders => 'No available folders in Home.';
  @override
  String get stopped => 'Stopped. Files kept on this Mac.';
  @override
  String get stoppedUnshared =>
      'Stopped. Files kept on this Mac. Status could not be shared.';
  @override
  String get editChanged => 'The copy changed. Check again.';
  @override
  String get siblingChanged =>
      'The saved Files copy changed. Check both copies again.';
  @override
  String get ready => 'Check now for new and updated documents.';
  @override
  String get chooseFolder => 'Choose a folder in Home.';
  @override
  String held(HeldStop why) => switch (why) {
    HeldStop.unopenable => 'Hub cannot open the stored data of an unsent copy, so it cannot keep it. Restart this Mac first.',
    HeldStop.unsaved => 'Hub could not save an unsent copy in its Documents. Make sure this Mac has free space first.',
  };
  @override
  String paused(HeldStop? why) => [
    'Syncing is paused until this folder is stopped. Your files are safe.',
    if (why != null) held(why),
    'Choose Stop and keep files.',
  ].join(' ');
  @override
  String stopHeld(HeldStop why) =>
      '${held(why)} Then try Stop again. The folder is still paired and its files are safe.';
  @override
  String get stopNotSaved =>
      'Could not save the stop. The folder is still paired. Make sure this Mac has free space, restart it and try again.';
  @override
  String get stopNotDone =>
      'Could not finish the stop. The folder is still paired and its files are safe. Try Stop again.';
  @override
  String get notConfirmed =>
      'Your server did not confirm this Mac, so syncing is paused. Your files are safe. '
      'Check now to try again. If this continues, choose Stop and keep files, then create a new private copy.';
  @override
  String get refused =>
      'Access denied or folder unavailable. Your local files remain here.';
  @override
  String get notFinished =>
      'Could not finish. Check your connection and private folder. Local edits are safe.';
  @override
  String progress(int done, int total) => 'Checked $done of $total items.';
  @override
  String result({
    required int verified,
    required int skipped,
    required int different,
    required bool reported,
  }) =>
      '$verified verified · $skipped skipped · $different different. '
      '${different > 0 ? 'Local and server copies kept. ' : ''}'
      '${reported ? '' : 'Status could not be shared.'}';
  @override
  String get remoteStop => 'Stop from another device';
  @override
  String remoteStopOff({required bool signIn}) =>
      'Not set up. This folder can only be stopped on this Mac.'
      '${signIn ? ' Sign in with upload access to change this.' : ''}';
  @override
  String get remoteStopOn =>
      'Your other devices can ask this Mac to stop this folder.';
  @override
  String get remoteStopAsked => 'Stop requested. Syncing is paused.';
  @override
  String get remoteStopWaiting =>
      'Your server has not confirmed this Mac yet. Syncing waits for it.';
  @override
  String get remoteStopMissing =>
      'Stopping from another device is not available right now. '
      'Your server may need an update. This folder keeps syncing as before.';
  @override
  String get remoteStopFailed =>
      'Could not set up remote stop. This folder keeps syncing as before.';
  @override
  String get remoteStopAbout =>
      'Allow your other devices to ask this Mac to stop syncing this folder. '
      'Your files and unsent edits stay on this Mac.\n\n'
      'Hub then asks your server before every transfer, and syncing waits when the server does not answer. '
      'To turn this off, stop the folder and create a new private copy.';
  @override
  String get otherMacs => 'Already set up for this folder';
  @override
  String get stopRequested => 'Stop requested';
  @override
  String get whichMac => 'Which Mac is this?';
  @override
  String get whichMacAbout =>
      'Your server stores this choice, a random code and when this Mac last checked, never the name of your computer.';
  @override
  String label(MacLabel label) => switch (label) {
    MacLabel.home => 'Home Mac',
    MacLabel.work => 'Work Mac',
    MacLabel.travel => 'Travel Mac',
    MacLabel.shared => 'Shared Mac',
    MacLabel.other => 'Other Mac',
  };
  @override
  String get allowRemoteStop => 'Allow remote stop';
  @override
  String get bothChanged =>
      'Both copies changed. Keep both leaves the Mac file in place and the Files copy in recovery.';
  @override
  String filesVersion(int version) => 'Files version $version';
  @override
  String get showCopy => 'Show saved copy in Finder';
  @override
  String get copyNotShown =>
      'Cannot show the saved copy in Finder. Close this review and check again.';
  @override
  String get stopSending => 'Stop';
  @override
  String get keepBoth => 'Keep both';
  @override
  String get send => 'Send';
  @override
  String get sendMac => 'Send Mac copy';
  @override
  String get replaces => 'Replaces the file for everyone with access.';
  @override
  String get preparing => 'Checking access and preparing your edit…';
  @override
  String sending(int bytes) => bytes == 1
      ? 'Sending… 1 byte received by Files.'
      : 'Sending… $bytes bytes received by Files.';
  @override
  String outcome(EditOutcome outcome) => switch (outcome) {
    EditOutcome.verified => 'The copy in Files matches your Mac.',
    EditOutcome.laterEdit =>
      'Files received the reviewed copy. A newer edit remains on this Mac.',
    EditOutcome.review => 'Review both copies before sending again. Your local edit is still on this Mac.',
    EditOutcome.retained => 'Your edit stays on this Mac. Hub could not confirm whether Files received it. Check both copies before sending again.',
    EditOutcome.noSpace => 'Your edit stays on this Mac.',
  };
  @override
  String unreadableNote(String name) =>
      'While stopping the folder “$name”, Hub could not read one of its unsent edits.\n\n'
      'What Hub had stored is in “Unreadable edit.data”, unchanged. An empty file means that nothing was left of it. '
      'Stopping does not change the documents in “$name”, so look there for your edit first.\n\n'
      'Delete this folder when you no longer need it.\n';
}

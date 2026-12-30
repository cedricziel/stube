/// Why the Backup screen cannot say what this device's backup is.
enum BackupUnresolved {
  /// The device could not be told apart from another.
  severalDevices,

  /// The record belongs to another account.
  otherAccount,

  /// The record cannot be read.
  unreadable,

  /// This version cannot open the record.
  unavailable,
}

/// Why "Back up now" backed up nothing.
enum BackupNotStarted {
  /// The app may not read the photos.
  accessOff,

  /// The setup on this device is not complete.
  setupIncomplete,

  /// The household changed or could not be checked.
  household,

  /// Backup is off.
  off,

  /// The sign-in changed.
  signInChanged,

  /// The person left the app.
  leftApp,

  /// Something else about this device.
  device,

  /// Something else.
  other,

  /// Nothing more is known.
  unknown,
}

/// The words of the Backup screen around its lists, in one language: the buttons, the notices
/// and what happens when the app is left.
abstract class BackupPageWords {
  /// For the languages.
  const BackupPageWords();

  /// A run is already going.
  String anotherRunning(String device);

  /// A run stopped with an error.
  String get stoppedByError;

  /// Where a run goes to.
  String to(String server);

  /// The network is Wi-Fi.
  String get onWifi;

  /// The network is mobile data.
  String get onMobileData;

  /// The device is on the charger.
  String get charging;

  /// The system settings did not open.
  String get settingsNotOpened;

  /// The title over the setup.
  String get setUpTitle;

  /// The title over the settings, and the button that opens them.
  String get settingsTitle;

  /// The list of the account's other devices.
  String get phoneBackups;

  /// The spinner while the setup is looked for.
  String lookingFor(String device);

  /// The headline of a device without backup.
  String notSetUp(String device);

  /// Under [notSetUp] where it can be set up.
  String nothingYet(String device);

  /// Under [notSetUp] elsewhere.
  String nothingFrom(String device);

  /// The button that finishes a saved setup.
  String get finishSetup;

  /// The button that starts the setup.
  String get setUp;

  /// The button that looks again.
  String get checkAgain;

  /// Why the screen shows nothing.
  String unresolved(BackupUnresolved reason, String device);

  /// What leaving the app does to a backup, on a [device] that is [android] or not.
  /// [endsWhenLeft] says the phone has not agreed to keep one going; with [automaticOn] it
  /// also backs up by itself.
  String leaving(
    String device, {
    required bool android,
    required bool endsWhenLeft,
    required bool automaticOn,
  });

  /// The last run stopped because the app was left.
  String stoppedByLeaving({required bool automatic});

  /// The last run stopped because the choice of what to back up changed.
  String stoppedByChoice({required bool automatic});

  /// Why nothing was backed up.
  String notStarted(BackupNotStarted why, String device);

  /// The main button while a run goes.
  String get backingUp;

  /// The main button.
  String get backUpNow;

  /// The button that signs in again.
  String get signIn;

  /// The button that opens the system settings.
  String get settingsButton;

  /// The screen is kept on.
  String get screenStaysOn;

  /// Backup is off.
  String off(String device);
}

/// English.
class EnglishBackupPageWords extends BackupPageWords {
  /// Creates the words.
  const EnglishBackupPageWords();

  @override
  String anotherRunning(String device) =>
      'Another backup is already running on this $device. Press “Back up '
      'now” once it has finished.';

  @override
  String get stoppedByError =>
      'Backup stopped because of an error. Press “Back up now” to try again.';

  @override
  String to(String server) => 'to $server';

  // The joiner keeps "Wi-Fi" on one line.
  @override
  String get onWifi => 'on Wi-\u2060Fi';

  @override
  String get onMobileData => 'on mobile data';

  @override
  String get charging => 'charging';

  @override
  String get settingsNotOpened =>
      'Settings could not be opened. Open Settings and allow Stube Photos to '
      'access your photos, then tap “Back up now”.';

  @override
  String get setUpTitle => 'Set up backup';

  @override
  String get settingsTitle => 'Backup settings';

  @override
  String get phoneBackups => 'Phone backups';

  @override
  String lookingFor(String device) => 'Looking for this $device’s backup';

  @override
  String notSetUp(String device) => 'Backup is not set up on this $device';

  @override
  String nothingYet(String device) =>
      'Nothing is backed up from this $device to this account yet.';

  @override
  String nothingFrom(String device) =>
      'Nothing is being backed up from this $device to this account.';

  @override
  String get finishSetup => 'Finish setup';

  @override
  String get setUp => 'Set up backup';

  @override
  String get checkAgain => 'Check again';

  @override
  String unresolved(BackupUnresolved reason, String device) => switch (reason) {
    BackupUnresolved.severalDevices =>
      'Stube Photos couldn’t identify this $device, so it shows nothing.',
    BackupUnresolved.otherAccount =>
      'The backup history on this $device belongs to another account.',
    BackupUnresolved.unreadable =>
      'The backup history on this $device could not be read.',
    BackupUnresolved.unavailable =>
      'This version of Stube Photos can’t open the backup history on this '
          '$device.',
  };

  static const _stopsWhenLeft =
      'A backup you start stops when you leave Stube Photos or the screen '
      'locks. Open Backup and press “Back up now” to carry on. Nothing '
      'already sent is sent again.';

  @override
  String leaving(
    String device, {
    required bool android,
    required bool endsWhenLeft,
    required bool automaticOn,
  }) => switch ((android, automaticOn, endsWhenLeft)) {
    (true, true, true) =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away, but your $device stops it when you leave Stube Photos.',
    (true, true, false) =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away and goes on when you leave Stube Photos. Closing it '
          'from Recents ends it.',
    (true, false, true) =>
      'Your $device does not let a backup go on without Stube Photos. Keep '
          'the app open until it is done. If it stops, “Back up now” carries '
          'on, and nothing already sent is sent again.',
    (true, false, false) =>
      'A backup you start goes on when you leave Stube Photos, and shows a '
          'notification if you allow it. Closing the app from Recents ends it; '
          '“Back up now” carries on, and nothing already sent is sent again.',
    (false, true, true) =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away, until you leave Stube Photos or the screen locks.',
    (false, true, false) =>
      'New photos are backed up by themselves. “Back up now” sends them '
          'right away and goes on when you leave Stube Photos, and your '
          '$device shows how far it is. Closing the app from the app switcher '
          'ends it.',
    (false, false, true) => _stopsWhenLeft,
    (false, false, false) =>
      'A backup you start goes on when you leave Stube Photos, and your '
          '$device shows how far it is. Closing the app from the app switcher '
          'ends it; “Back up now” carries on, and nothing already sent is sent '
          'again.',
  };

  @override
  String stoppedByLeaving({required bool automatic}) => automatic
      ? 'The backup stopped when you left Stube Photos. The rest is backed up '
            'by itself; “Back up now” carries on right away.'
      : 'The backup stopped when you left Stube Photos. Press “Back up now” '
            'to carry on.';

  @override
  String stoppedByChoice({required bool automatic}) => automatic
      ? 'The backup stopped because what to back up changed. The rest is '
            'backed up by itself; “Back up now” carries on right away.'
      : 'The backup stopped because what to back up changed. Press “Back up '
            'now” to carry on.';

  @override
  String notStarted(BackupNotStarted why, String device) => switch (why) {
    BackupNotStarted.accessOff =>
      'Stube Photos can’t read your photos right now, so nothing was backed '
          'up. Allow access in Settings, then press “Back up now” again.',
    BackupNotStarted.setupIncomplete =>
      'Backup was not set up completely on this $device, so nothing was '
          'backed up. Set it up again from here.',
    BackupNotStarted.household =>
      'Your household changed or couldn’t be checked, so nothing was backed '
          'up. Try again later.',
    BackupNotStarted.off =>
      'Backup is off, so nothing was backed up. Turn it on in Backup settings.',
    BackupNotStarted.signInChanged =>
      'Your sign-in changed, so nothing was backed up. Close this screen and '
          'open Backup again to carry on.',
    BackupNotStarted.leftApp =>
      'Backup stopped when you left Stube Photos, so nothing was backed up. '
          'Press “Back up now” to carry on.',
    BackupNotStarted.device =>
      'Backup could not start for this $device, so nothing was backed up. '
          'Try again later.',
    BackupNotStarted.other =>
      'Backup could not start, so nothing was backed up. Try again.',
    BackupNotStarted.unknown => 'Backup could not start. Try again.',
  };

  @override
  String get backingUp => 'Backing up…';

  @override
  String get backUpNow => 'Back up now';

  @override
  String get signIn => 'Sign in';

  @override
  String get settingsButton => 'Open Settings';

  @override
  String get screenStaysOn =>
      'The screen stays on while this page is open and the backup runs.';

  @override
  String off(String device) =>
      'Backup is off. Nothing new is backed up from this $device.';
}

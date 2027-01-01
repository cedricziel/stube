import '../backup/backup_access.dart';
import '../backup/device_folder_name.dart' show DeviceFolderNameFault;
import '../backup/existing_device_folders.dart' show DeviceFoldersProblem;
import '../backup/library_source.dart' show LibraryAccess;
import '../counts.dart';

/// Why a saved, unfinished setup cannot be continued now.
enum SavedSetupProblem {
  /// It could not be read.
  unreadable,

  /// Another account, or the same one signed in again.
  accountChanged,

  /// The person's household could not be told.
  householdUnknown,

  /// It was made in another household.
  otherHousehold,

  /// It changed while it was being checked.
  changed,
}

/// The words of the first setup of the backup in one language. `device` is what the person calls
/// their device.
abstract class BackupSetupWords {
  /// For the languages.
  const BackupSetupWords();

  /// The button that leaves setup for later.
  String get notNow;

  /// What the app may read, in one sentence or two. It speaks only of permission: whether a
  /// backup is running, or has finished, is not known here.
  String access(BackupAccess access, String device);

  /// Said by the spinner while the access is read.
  String get checkingAccess;

  /// The access could not be read.
  String get accessUnchecked;

  /// The heading over [explanation].
  String get explanationTitle;

  /// Why the app asks for access.
  String explanation(String device);

  /// The row for full access.
  String get allPhotos;

  /// What full access means for the backup.
  String get allPhotosMeans;

  /// The row for access to chosen photos.
  String get selectedPhotos;

  /// What that means for the backup.
  String get selectedPhotosMeans;

  /// The row for refusing.
  String get dontAllow;

  /// What refusing means.
  String get dontAllowMeans;

  /// The title of the row for [locationExplanation].
  String get locationTitle;

  /// Why Android asks for the location of photos too.
  String get locationExplanation;

  /// The button that asks the system for access.
  String get allow;

  /// The same while the system asks.
  String get asking;

  /// The button to the device's settings.
  String get settingsButton;

  /// The device's settings could not be opened.
  String settingsNotOpened(String device);

  /// More or less can be read than before; asked before the setup, or before the start.
  String accessChanged({required bool beforeStart});

  /// The saved setup's folder [name] cannot be used now.
  String folderUnavailable(String name);

  /// The chosen folder is gone; another is to be chosen.
  String get folderGone;

  /// The saved setup changed while the person was deciding.
  String get savedChanged;

  /// The saved setup is gone.
  String get savedGone;

  /// The button that looks for the saved setup again.
  String get lookAgain;

  /// The button that leaves then.
  String get leave;

  /// [name] is set up, and the first backup did not start: [access] is what may be read now when
  /// that is why.
  String notStarted(String name, {String? access});

  /// The earlier backup [name] is continued, and did not start.
  String continuedNotStarted(String name);

  /// A backup is starting, the first or a continued one.
  String startingBackup({required bool first});

  /// The button while it starts.
  String get starting;

  /// The button that starts with what may be read now.
  String get startWithAccess;

  /// The button that leaves a setup that did not start.
  String get leaveWithoutStarting;

  /// The heading of a continued backup's setup, and the button that continues it.
  String get continueTitle;

  /// The label of the folder's name.
  String nameLabel(String device);

  /// Before the folder that new items are saved in.
  String savedIn({required bool continued});

  /// A folder [name] is on Stube already.
  String nameTaken(String name);

  /// Why a name cannot be a folder's.
  String nameFault(DeviceFolderNameFault fault);

  /// The heading of what is backed up.
  String get whatToBackUp;

  /// Nothing is picked.
  String get pickAnAlbum;

  /// The heading of where the backup starts.
  String get from;

  /// Everything there is.
  String get allTime;

  /// From [day] on, which is the current day or an earlier one.
  String fromDay(String day, {required bool today});

  /// There is no number before the library may be read.
  String get noCountYet;

  /// The items are being counted.
  String get counting;

  /// They could not be counted.
  String get notCounted;

  /// The button that counts again.
  String get countAgain;

  /// The setup takes in [n] items, from [day] on or, with null, of all time.
  String covers(int n, String? day);

  /// The heading of the battery and video switches.
  String get batteryAndVideos;

  /// The switch that pauses to save power, named after the system's own setting.
  String pauseToSavePower({required bool android});

  /// The heading of the automatic switch.
  String get automatic;

  /// Under that switch; [wifiOnly] says which networks where they were just chosen.
  String deviceDecides(String device, {bool? wifiOnly});

  /// The setup failed and can be corrected.
  String get notSetUp;

  /// The button back to the choice of an earlier backup.
  String get chooseAnother;

  /// Said by the spinner while earlier backups are looked for.
  String get lookingForEarlier;

  /// The button that sets the device up as a new one.
  String asNew(String device);

  /// Why earlier backups are not known.
  String earlierUnknown(DeviceFoldersProblem problem, String device);

  /// No folder of an earlier backup was found.
  String get noEarlier;

  /// [n] folders cannot be continued; [alone] when there are no others.
  String withheld(int n, {required bool alone});

  /// The heading of the choice of an earlier backup.
  String get continueEarlier;

  /// What there is to choose.
  String earlierFolders(String device);

  /// The button that continues [name].
  String continueBackupOf(String name);

  /// Said by the spinner while the saved setup is read.
  String get lookingForSaved;

  /// Why the saved setup cannot be continued.
  String savedProblem(SavedSetupProblem problem);

  /// The heading of a saved, unfinished setup.
  String get finishTitle;

  /// What it is.
  String get finishMeaning;

  /// The label of its folder.
  String get folder;

  /// The button while it is checked.
  String get checking;

  /// A saved switch [name] and how it is set.
  String savedSwitch(String name, {required bool on});

  /// Whether the saved setup takes in videos.
  String savedVideos({required bool included});

  /// Where the saved setup starts; null for all time.
  String savedFrom(String? day);

  /// The heading of the last question before the backup into [name] starts.
  String backUpTo(String name);

  /// What pressing the button does.
  String get consent;

  /// The continued backup could not be set up.
  String get consentFailed;
}

/// English.
class EnglishBackupSetupWords extends BackupSetupWords {
  /// Creates the words.
  const EnglishBackupSetupWords();

  @override
  String get notNow => 'Not now';

  @override
  String access(BackupAccess access, String device) {
    switch (access.media) {
      case LibraryAccess.notDetermined:
        return 'Backup is not allowed to read your photos and videos yet.';
      case LibraryAccess.denied:
        return 'Access to photos and videos is off, so they cannot be backed '
            'up.';
      case LibraryAccess.restricted:
        return 'Restrictions on your $device block access to photos and '
            'videos, so they can’t be backed up.';
      case LibraryAccess.full:
      case LibraryAccess.limited:
        final count = access.selectedCount;
        final scope = access.selectedOnly
            ? 'Allowed to read ${count ?? 'only the'} selected '
                  '${count == 1 ? 'photo or video' : 'photos and videos'}; '
                  'allow access to all of them to include everything.'
            : 'Allowed to read all photos and videos.';
        return access.location
            ? '$scope Photos keep their location.'
            : '$scope Photos wait until you allow access to their location; '
                  'videos don’t.';
    }
  }

  @override
  String get checkingAccess => 'Checking access to your photos and videos';

  @override
  String get accessUnchecked =>
      'Access to your photos and videos could not be checked.';

  @override
  String get explanationTitle => 'Back up your photos and videos';

  @override
  String explanation(String device) =>
      'Stube Photos reads your photos and videos to back them up to Stube, '
      'and never changes or deletes them. Next, your $device asks which ones '
      'Stube Photos may read.';

  @override
  String get allPhotos => 'All photos';

  @override
  String get allPhotosMeans =>
      'All your photos and videos can be backed up, new ones too.';

  @override
  String get selectedPhotos => 'Selected photos';

  @override
  String get selectedPhotosMeans => 'Only the ones you choose are backed up.';

  @override
  String get dontAllow => 'Don’t allow';

  @override
  String get dontAllowMeans =>
      'Nothing is backed up. You can allow access later in Settings.';

  @override
  String get locationTitle => 'Photo location';

  @override
  String get locationExplanation =>
      'Android may also ask whether Stube Photos may see where photos were '
      'taken. Please allow it: without it, only your videos are backed up and '
      'your photos wait.';

  @override
  String get allow => 'Allow access';

  @override
  String get asking => 'Asking…';

  @override
  String get settingsButton => 'Open settings';

  @override
  String settingsNotOpened(String device) =>
      'The settings could not be opened. Try again, or open them from your '
      '$device, then check again.';

  @override
  String accessChanged({required bool beforeStart}) =>
      'What Stube Photos may read changed '
      '${beforeStart ? 'before your backup started' : 'while you were setting up'}, '
      'so please check the settings again.';

  @override
  String folderUnavailable(String name) =>
      '“$name” cannot be continued right now: it changed, is shared or could '
      'not be checked. Your setup is saved for it, so try again when it is '
      'back.';

  @override
  String get folderGone =>
      'That folder changed or can no longer be continued, so nothing was set '
      'up. Choose again.';

  @override
  String get savedChanged =>
      'Your saved backup changed or could not be checked while you were '
      'deciding, so nothing was started. Please look at it again.';

  @override
  String get savedGone =>
      'Your saved backup is not there any more or was already finished, so '
      'nothing was started.';

  @override
  String get lookAgain => 'Look again';

  @override
  String get leave => 'Leave';

  @override
  String notStarted(String name, {String? access}) => access == null
      ? '“$name” is set up with the settings you confirmed, but its first '
            'backup did not start. Nothing is being backed up yet.'
      : '“$name” is set up, but access to your library changed before its '
            'first backup started. $access Nothing is being backed up yet.';

  @override
  String continuedNotStarted(String name) =>
      '“$name” is continued with the settings you confirmed, but its backup '
      'did not start. Nothing is being backed up yet.';

  @override
  String startingBackup({required bool first}) =>
      first ? 'Starting your first backup…' : 'Starting your backup…';

  @override
  String get starting => 'Starting…';

  @override
  String get startWithAccess => 'Back up with this access';

  @override
  String get leaveWithoutStarting => 'Leave without starting';

  @override
  String get continueTitle => 'Continue this backup';

  @override
  String nameLabel(String device) =>
      '${device.startsWith('i') ? device : '${device[0].toUpperCase()}${device.substring(1)}'} name';

  @override
  String savedIn({required bool continued}) => continued
      ? 'New photos and videos are saved in this folder on Stube, next to '
            'what is already there:'
      : 'Your photos and videos are saved in this folder on Stube:';

  @override
  String nameTaken(String name) =>
      'A folder “$name” is already on Stube. Choose another name.';

  @override
  String nameFault(DeviceFolderNameFault fault) => switch (fault) {
    DeviceFolderNameFault.empty => 'A name is needed.',
    DeviceFolderNameFault.edgeWhitespace =>
      'A name cannot start or end with a space.',
    DeviceFolderNameFault.tooLong => 'A name can be at most 255 bytes long.',
    DeviceFolderNameFault.dot => 'A name cannot be “.” or “..”.',
    DeviceFolderNameFault.separator => 'A name cannot contain “/” or “\\”.',
    DeviceFolderNameFault.control =>
      'A name cannot contain control characters.',
  };

  @override
  String get whatToBackUp => 'What to back up';

  @override
  String get pickAnAlbum => 'Pick at least one album.';

  @override
  String get from => 'Back up from';

  @override
  String get allTime => 'All time';

  @override
  String fromDay(String day, {required bool today}) =>
      today ? 'From today ($day)' : 'From $day';

  @override
  String get noCountYet =>
      'Counts appear once Stube Photos may read your library.';

  @override
  String get counting => 'Counting…';

  @override
  String get notCounted => 'The photos and videos couldn’t be counted.';

  @override
  String get countAgain => 'Count again';

  @override
  String covers(int n, String? day) => switch ((n, day)) {
    (0, null) => 'Nothing to back up yet.',
    (0, final day) => 'Nothing to back up from $day yet.',
    (1, null) => '1 photo or video, all time',
    (1, final day) => '1 photo or video from $day',
    (_, null) => '${n.english} photos and videos, all time',
    (_, final day) => '${n.english} photos and videos from $day',
  };

  @override
  String get batteryAndVideos => 'Battery and videos';

  @override
  String pauseToSavePower({required bool android}) =>
      android ? 'Pause when Battery Saver is on' : 'Pause in Low Power Mode';

  @override
  String get automatic => 'Automatic backup';

  @override
  String deviceDecides(String device, {bool? wifiOnly}) {
    final networks = switch (wifiOnly) {
      null => '',
      true => ' Wi-Fi only.',
      false => ' On the networks chosen above.',
    };
    return 'Your $device decides when; it can take hours.$networks';
  }

  @override
  String get notSetUp =>
      'Backup could not be set up. Check the details and try again.';

  @override
  String get chooseAnother => 'Choose another backup';

  @override
  String get lookingForEarlier => 'Looking for earlier backups';

  @override
  String asNew(String device) => 'Set up this $device as new';

  @override
  String earlierUnknown(DeviceFoldersProblem problem, String device) =>
      switch (problem) {
        DeviceFoldersProblem.unavailable =>
          'Earlier backups could not be looked for: Stube couldn’t be '
              'reached. Try again, or set this $device up as new.',
        DeviceFoldersProblem.shared =>
          'Your Photos folder is shared, so earlier backups in it cannot be '
              'continued. Try again after changing its sharing, or set this '
              '$device up as new.',
        DeviceFoldersProblem.sessionChanged =>
          'Your account changed while looking for earlier backups. Try again.',
        DeviceFoldersProblem.changed =>
          'A folder changed while it was being checked. Try again, or set '
              'this $device up as new.',
        DeviceFoldersProblem.unverified =>
          'Earlier backups could not be checked. Try again, or set this '
              '$device up as new.',
      };

  @override
  String get noEarlier =>
      'No earlier backup folder was found in your Photos folder.';

  @override
  String withheld(int n, {required bool alone}) =>
      '${n == 1 ? '1 other folder' : '${n.english} other folders'}'
      '${alone ? ' in your Photos folder' : ''} cannot be continued: '
      '${n == 1 ? 'it is' : 'they are'} shared, or could not be checked.';

  @override
  String get continueEarlier => 'Continue an earlier backup?';

  @override
  String earlierFolders(String device) =>
      'These folders in your Photos folder could be earlier backups, of this '
      '$device or another one. If one is a backup of this $device, you can '
      'continue it. Nothing is chosen for you.';

  @override
  String continueBackupOf(String name) => 'Continue backup of $name';

  @override
  String get lookingForSaved => 'Looking for your saved backup';

  @override
  String savedProblem(SavedSetupProblem problem) => switch (problem) {
    SavedSetupProblem.unreadable =>
      'Your saved backup setup could not be read. Nothing was changed. Try '
          'again.',
    SavedSetupProblem.accountChanged =>
      'Your account changed while your saved backup was being checked. Try '
          'again.',
    SavedSetupProblem.householdUnknown =>
      'Your saved backup could not be checked: your household could not be '
          'told. Try again.',
    SavedSetupProblem.otherHousehold =>
      'Your saved backup belongs to another household than the one you are in '
          'now, so it cannot be continued here.',
    SavedSetupProblem.changed =>
      'Your saved backup changed while it was being checked. Nothing was '
          'confirmed. Try again.',
  };

  @override
  String get finishTitle => 'Finish continuing this backup?';

  @override
  String get finishMeaning =>
      'You started continuing an earlier backup and it was not finished. '
      'Nothing runs until you confirm it again. Your choices were saved as '
      'shown here.';

  @override
  String get folder => 'Folder';

  @override
  String get checking => 'Checking…';

  @override
  String savedSwitch(String name, {required bool on}) =>
      '$name: ${on ? 'yes' : 'no'}';

  @override
  String savedVideos({required bool included}) =>
      'Videos: ${included ? 'included' : 'left out'}';

  @override
  String savedFrom(String? day) => 'Back up from: ${day ?? 'all time'}';

  @override
  String backUpTo(String name) => 'Back up to “$name”?';

  @override
  String get consent =>
      'Your earlier backup is continued with the settings you saved. Nothing '
      'starts until you press the button.';

  @override
  String get consentFailed =>
      'Your backup could not be set up. Nothing is being backed up yet. Try '
      'again.';
}

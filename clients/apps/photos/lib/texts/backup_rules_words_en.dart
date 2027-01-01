import '../backup/automatic_backup.dart' show ScheduleFailure;
import '../backup/backup_policy.dart' show CellularUse;
import '../counts.dart';
import 'backup_rules_words.dart';

/// English.
class EnglishBackupRulesWords extends BackupRulesWords {
  /// Creates the words.
  const EnglishBackupRulesWords();

  String _what(bool folders) => folders ? 'folders' : 'albums';

  String _one(bool folders) => folders ? 'folder' : 'album';

  String _who(bool household, int people) => household
      ? 'your household'
      : people == 1
      ? '1 person'
      : '$people people';

  @override
  String get cancel => 'Cancel';

  @override
  String get tryAgain => 'Try again';

  @override
  String get savesTo => 'Saves to';

  @override
  String get unreadable => 'Your backup settings could not be read.';

  @override
  String get network => 'Network';

  @override
  String cellular(CellularUse use) => switch (use) {
    CellularUse.never => 'Wi-Fi only',
    CellularUse.photos => 'Wi-Fi and mobile data for photos',
    CellularUse.photosAndVideos =>
      'Wi-Fi and mobile data for photos and videos',
  };

  @override
  String get whenToBackUp => 'When to back up';

  @override
  String get onlyWhileCharging => 'Only while charging';

  @override
  String get includeVideos => 'Include videos';

  @override
  String get videosStay => 'Videos already backed up stay on Stube.';

  @override
  String onThisDevice(String device, {required bool folders}) =>
      '${folders ? 'Folders' : 'Albums'} on this $device';

  @override
  String switchOneOn({required bool folders}) =>
      'Switch on at least one ${_one(folders)}. Until then, backup stays as it '
      'was.';

  @override
  String stillUses(String? name, {required bool folders}) =>
      'Backup still uses ${name == null ? 'your last selection' : '“$name”'} '
      'until you switch on another ${_one(folders)}, or turn backup off in '
      'Backup settings.';

  @override
  String get mayStillFinish => 'Something already being sent may still finish.';

  @override
  String get switchNotSaved => "Couldn't save this. Try again.";

  @override
  String get notSaved => 'That could not be saved. Try again.';

  @override
  String get couldNotCheckFill =>
      'Stube couldn’t check whether this fills a shared album. Your photos and '
      'videos may be shared with others.\n'
      'New ones in a shared album are shared automatically, with the location '
      'they carry.';

  @override
  String willBeShared(
    String title, {
    required bool household,
    int people = 0,
  }) => 'Photos in “$title” will be shared with ${_who(household, people)}.';

  @override
  String get newAreShared =>
      'New photos are shared automatically, with the location they carry.';

  @override
  String get turnOn => 'Turn on';

  @override
  String get couldNotCheckShared =>
      'Stube couldn’t check whether these albums are shared.';

  @override
  String isShared(String title, {required bool household, int people = 0}) =>
      '“$title” is shared with ${_who(household, people)}.';

  @override
  String get newFromTheseAreShared =>
      'New photos from these albums are shared automatically, with the '
      'location they carry.';

  @override
  String get allPhotos => 'All photos';

  @override
  String get allPhotosNote =>
      'Your library and every shared album. iCloud may keep smaller copies of '
      'shared albums, and they can contain other people’s photos.';

  @override
  String selected({required bool folders}) => 'Selected ${_what(folders)}';

  @override
  String reading({required bool folders}) => 'Reading your ${_what(folders)}…';

  @override
  String notListed({required bool folders}) =>
      'Your ${_what(folders)} could not be listed.';

  @override
  String get sharedNotListed => 'Your shared albums could not be listed.';

  @override
  String get sharedHidden =>
      'Shared albums aren’t listed while Stube can only see selected photos.';

  @override
  String get sharedCopies =>
      'iCloud may keep smaller copies here, and albums can contain other '
      'people’s photos.';

  @override
  String nothingToChoose(String device, {required bool folders}) =>
      'There are no ${_what(folders)} with photos on this $device.';

  @override
  String get mine => 'My albums';

  @override
  String get sharedSegment => 'Shared';

  @override
  String get automaticSegment => 'Automatic';

  @override
  String albumsSelected(int n) => switch (n) {
    0 => 'No albums selected',
    1 => '1 album selected',
    _ => '${n.english} albums selected',
  };

  @override
  String get sharedAlbums => 'Shared albums';

  @override
  String get automaticGroups => 'Automatic groups';

  @override
  String get other => 'Other';

  @override
  String items(int count, String figure) =>
      count == 1 ? '1 item' : '$figure items';

  @override
  String unreadFromCloud(int n) => '${n.english} couldn’t be read from iCloud';

  @override
  String get sharedUnseen => 'A shared album Stube can’t see now';

  @override
  String sharedGone(String device) =>
      'A shared album no longer on this $device';

  @override
  String albumGone(String device) => 'An album no longer on this $device';

  @override
  String get folderEmpty => 'A folder with no photos now';

  @override
  String get keepAutomatically => 'Keep backing up automatically';

  @override
  String deviceDecides(String device) =>
      'Your $device decides when; it can take hours. Stube Photos doesn’t need '
      'to be open.';

  @override
  String get savedForNextStart =>
      'Saved. It takes effect the next time Stube Photos starts.';

  @override
  String stillStopping(int n) => n == 1
      ? 'Still stopping: one item is still being sent.'
      : 'Still stopping: ${n.english} items are still being sent.';

  @override
  String scheduleFailed(
    ScheduleFailure failure,
    String device,
  ) => switch (failure) {
    // A switch that the iPhone's general one holds off is greyed out on the app's page.
    ScheduleFailure.refreshDenied =>
      '${scheduleFailed(ScheduleFailure.refreshRestricted, device)} If the '
          'switch is greyed out, first turn on Background App Refresh under '
          'Settings > General.',
    ScheduleFailure.refreshRestricted =>
      'Background App Refresh is off for Stube Photos, so your $device backs '
          'up only while the app is open.',
    ScheduleFailure.schedule =>
      'Your $device couldn’t schedule automatic backup. Use “Back up now”. '
          'Stube Photos will try again next time it starts.',
    ScheduleFailure.cancel =>
      'Your $device couldn’t cancel scheduled work. Stube Photos will try '
          'again next time it starts.',
  };

  @override
  String overdueSince(String day) =>
      'Automatic backup has not finished since $day.';

  @override
  String get openBackup => 'Open Backup';

  @override
  String lastTry(String reason) => 'Last try: $reason';

  @override
  String goneSinceRestore(int n) => n == 1
      ? '1 item is gone from Stube since it was restored.'
      : '${n.english} items are gone from Stube since it was restored.';

  @override
  String albumHoldsUp({required bool saidRestore}) =>
      'A shared album is holding up the check of your photos'
      '${saidRestore ? '' : ' after Stube was restored'}.';

  @override
  String get stuckSwitch => 'Tell me when backup is stuck';

  @override
  String get stuckSwitchNote =>
      'A notification if photos have waited for a day and nothing was saved. '
      'Photos added since Stube Photos last ran are not counted yet.';

  @override
  String get stuckNotAllowed => 'Notifications are off for Stube Photos.';

  @override
  String get openNotificationSettings => 'Open settings';

  @override
  String get stuckChannel => 'Backup is stuck';

  @override
  String get stuckTitle => 'Backup is stuck';

  @override
  String get stuckBody =>
      'Nothing has been saved for a day. Open Stube Photos to check.';
}

import '../backup/automatic_backup.dart' show ScheduleFailure;
import '../backup/backup_policy.dart' show CellularUse;

/// The words under the Backup screen's lists, in one language: where backup saves to, when it
/// runs, which albums it takes, the automatic switch and the overdue notice.
abstract class BackupRulesWords {
  /// For the languages.
  const BackupRulesWords();

  /// The button that leaves a question unanswered.
  String get cancel;

  /// The button that reads again.
  String get tryAgain;

  /// The heading of the folder backup saves to.
  String get savesTo;

  /// The settings cannot be read.
  String get unreadable;

  /// The heading of the network choice.
  String get network;

  /// One network choice.
  String cellular(CellularUse use);

  /// The heading of the conditions.
  String get whenToBackUp;

  /// The charging switch.
  String get onlyWhileCharging;

  /// The videos switch.
  String get includeVideos;

  /// Under the videos switch.
  String get videosStay;

  /// The heading of the chooser, naming folders or albums.
  String onThisDevice(String device, {required bool folders});

  /// Nothing is switched on while all photos are saved.
  String switchOneOn({required bool folders});

  /// Nothing is switched on; backup still takes [name], or the last selection.
  String stillUses(String? name, {required bool folders});

  /// Something may still finish after a change.
  String get mayStillFinish;

  /// The automatic switch could not be saved.
  String get switchNotSaved;

  /// A change was not saved.
  String get notSaved;

  /// Whether albums are shared could not be found out, asked before filling them.
  String get couldNotCheckFill;

  /// [title] will be shared with a household, or [people].
  String willBeShared(String title, {required bool household, int people = 0});

  /// What sharing means for new photos, asked before.
  String get newAreShared;

  /// The button that turns a shared album on.
  String get turnOn;

  /// The sharing of the albums could not be found out.
  String get couldNotCheckShared;

  /// [title] is shared with a household, or [people].
  String isShared(String title, {required bool household, int people = 0});

  /// What sharing means for new photos of these albums.
  String get newFromTheseAreShared;

  /// Every photo.
  String get allPhotos;

  /// What "All photos" takes in.
  String get allPhotosNote;

  /// Only picked albums or folders.
  String selected({required bool folders});

  /// The albums or folders are being read.
  String reading({required bool folders});

  /// The albums or folders could not be listed.
  String notListed({required bool folders});

  /// The shared albums could not be listed.
  String get sharedNotListed;

  /// Shared albums are hidden while only selected photos may be read.
  String get sharedHidden;

  /// About copies in shared albums.
  String get sharedCopies;

  /// There is nothing to choose.
  String nothingToChoose(String device, {required bool folders});

  /// The segment of the person's own albums.
  String get mine;

  /// The segment of shared albums.
  String get sharedSegment;

  /// The segment of what the phone groups by itself.
  String get automaticSegment;

  /// [n] albums are picked.
  String albumsSelected(int n);

  /// The heading of shared albums alone.
  String get sharedAlbums;

  /// The heading of automatic groups alone.
  String get automaticGroups;

  /// A folder without a name.
  String get other;

  /// An album's [count] items, written as [figure].
  String items(int count, String figure);

  /// [n] items of a shared album could not be read.
  String unreadFromCloud(int n);

  /// A picked shared album that cannot be listed now.
  String get sharedUnseen;

  /// A picked shared album that is gone.
  String sharedGone(String device);

  /// A picked album that is gone.
  String albumGone(String device);

  /// A picked folder with nothing in it.
  String get folderEmpty;

  /// The automatic switch.
  String get keepAutomatically;

  /// Under the automatic switch.
  String deviceDecides(String device);

  /// A saved choice applies at the next start.
  String get savedForNextStart;

  /// [n] items are still being sent.
  String stillStopping(int n);

  /// The system could not be told of the choice.
  String scheduleFailed(ScheduleFailure failure, String device);

  /// Automatic backup has not finished since [day].
  String overdueSince(String day);

  /// The button to the Backup screen, from the library.
  String get openBackup;

  /// Why it did not finish last time.
  String lastTry(String reason);

  /// [n] items are gone since the restore.
  String goneSinceRestore(int n);

  /// A shared album holds up the check, naming the restore when nothing else did.
  String albumHoldsUp({required bool saidRestore});

  /// The switch of the notice for a stuck backup.
  String get stuckSwitch;

  /// Under that switch: what the notice can and cannot tell.
  String get stuckSwitchNote;

  /// The phone shows no notifications of this app.
  String get stuckNotAllowed;

  /// The button to the phone's notification settings.
  String get openNotificationSettings;

  /// The name of the notification's channel in Android's settings.
  String get stuckChannel;

  /// The notice's first line, shown on a locked phone.
  String get stuckTitle;

  /// Its second line.
  String get stuckBody;
}

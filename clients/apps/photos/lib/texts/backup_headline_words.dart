import '../counts.dart';

/// The words of the Backup screen's top card in one language.
abstract class BackupHeadlineWords {
  /// For the languages.
  const BackupHeadlineWords();

  /// The screen's title.
  String get title;

  /// Said by the spinner while the backup record is read.
  String get reading;

  /// The library has not been read through yet.
  String stillLooking(String device);

  /// The backup record cannot be read.
  String get unreadable;

  /// [n] items failed.
  String couldNotBeBackedUp(int n);

  /// Everything on the phone is backed up.
  String get allBackedUp;

  /// Nothing is left to send.
  String get backedUp;

  /// Nothing is queued, which does not say that everything is backed up.
  String get nothingWaiting;

  /// The phone is still counting what is not backed up.
  String get checking;

  /// The next automatic backup goes on by itself.
  String get carriesOn;

  /// [n] items are on the phone that the record does not hold.
  String notRecorded(int n, {required bool automatic});

  /// What is backed up, for a backup of all time narrowed by album or video choice.
  String rangeBackedUp({
    required bool selectedAlbums,
    required bool videosLeftOut,
  });

  /// Backed up from [day] on.
  String upToDateFrom(DateTime day);

  /// The limited selection of [count] items (null when unknown) is backed up.
  String selectionBackedUp(int? count, DateTime? from, {required bool videos});

  /// Backed up, but [n] shared items could not be read.
  String backedUpExcept(int n);

  /// Everything is backed up but the [n] items the person left out.
  String backedUpLeftOut(int n);

  /// Everything left is sent and unconfirmed.
  String get sentWaiting;

  /// [failed] failed and [waiting] are not backed up.
  String failedAndWaiting(int failed, int waiting);

  /// [n] items failed to back up.
  String failedToBackUp(int n);

  /// [n] items are not backed up.
  String notBackedUp(int n);

  /// A run of [total] items; null while the library is read, with [done] so far.
  String backingUp(int? total, int done);

  /// [n] shared items could not be read from iCloud.
  String unreadShared(int n);

  /// The rest of a limited selection is not backed up.
  String get otherPhotosNotBackedUp;

  /// Albums outside the choice are not backed up.
  String get otherPhotosNotIncluded;

  /// Videos are off; an iPhone's Live Photos have a video part.
  String videosLeftOut(String device, {required bool livePhotos});

  /// What is older than the start date stays on the phone.
  String olderNotIncluded(String device);

  /// The last run ended with a problem.
  String get lastRunFailed;

  /// The next try is [when].
  String nextTry(String when);

  /// [n] items are only on this device.
  String keepThem(int n, String device);

  /// [n] sent items are not confirmed yet.
  String keepUnconfirmed(int n, String device);

  /// [n] sent items await confirmation.
  String sentConfirming(int n);

  /// [n] items of the run are sent.
  String sent(int n);

  /// [n] items of the run wait.
  String waiting(int n);

  /// The title over the progress of a run whose total is known.
  String get backingUpNow;

  /// [done] of the run's [total] items are saved.
  String inThisBackup(int done, int total);

  /// The run started at [time].
  String startedAt(String time);

  /// The title over the pictures of what goes next.
  String get upNext;

  /// [n] items of the run are still to go.
  String toGo(int n);

  /// The title over the pictures of what was saved last.
  String get justSaved;

  /// What a screen reader hears for the picture of the item being sent.
  String get pictureSending;

  /// The same for one that waits.
  String get pictureWaiting;

  /// The same for one that is saved.
  String get pictureSaved;

  /// A held run does not send again what is there.
  String get skippedWhenContinued;

  /// The last backup was [when].
  String lastBackup(String when);

  /// "Retry" did not work.
  String get retryFailed;

  /// The button while it retries.
  String get retrying;

  /// The button that retries [n] failed items.
  String retry(int n);

  /// A held backup goes on without the person.
  String get goesOnByItself;

  /// A backup waiting for Wi-Fi carries on without a press.
  String get goesOnByItselfOnWifi;

  /// The app saw the backup stop at [time].
  String pausedAt(String time);

  /// [saved] of [total] items are on the server and [waiting] are only on the [device].
  String savedOnStube(int saved, int total, int waiting, String device);

  /// [n] items are on the server, under the bar.
  String saved(int n);

  /// Opens the question about mobile data.
  String get useMobileData;

  /// The button that allows mobile data for photos.
  String get allowMobileData;

  /// Asked before photos may go over mobile data: [photos] wait, or [items] when it is not
  /// known how many of them are photos. [setting] is where it is turned off again.
  String mobileDataQuestion({
    required int items,
    required int? photos,
    required String setting,
  });

  /// A held backup needs a press.
  String get pressToCarryOn;

  /// The headline of a backup the person has to end.
  String get paused;

  /// The headline of a backup that waits.
  String get waitingHeadline;

  /// The server's storage is full: whose, and who can end it.
  (String, String) accountFull();

  /// The household's storage is full.
  (String, String) householdFull();

  /// The server is full.
  (String, String) serverFull();

  /// Stube's storage is full, without saying whose.
  (String, String) storageFull();

  /// A time that has come.
  String get now;

  /// A time later today.
  String todayAt(String time);

  /// A time on another day.
  String dateAt(String date, String time);

  /// A day as the Backup screen writes it.
  String day(DateTime day);
}

/// English.
class EnglishBackupHeadlineWords extends BackupHeadlineWords {
  /// Creates the words.
  const EnglishBackupHeadlineWords();

  String _items(int n) => n == 1 ? '1 item' : '${n.english} items';

  @override
  String get title => 'Backup';

  @override
  String get reading => 'Reading the backup state';

  @override
  String stillLooking(String device) =>
      'Still looking through the photos on this $device';

  @override
  String get unreadable => 'Couldn’t read how your backup is doing.';

  @override
  String couldNotBeBackedUp(int n) => '${_items(n)} couldn’t be backed up';

  @override
  String get allBackedUp => 'All photos and videos backed up';

  @override
  String get backedUp => 'Backed up';

  @override
  String get nothingWaiting => 'Nothing waiting to back up';

  @override
  String get checking => 'Checking for photos that aren’t backed up yet…';

  @override
  String get carriesOn => 'The next automatic backup carries on.';

  @override
  String notRecorded(int n, {required bool automatic}) =>
      '${_items(n)} ${n == 1 ? 'is' : 'are'} not backed up yet. '
      '${automatic ? carriesOn : 'Press “Back up now”.'}';

  @override
  String rangeBackedUp({
    required bool selectedAlbums,
    required bool videosLeftOut,
  }) => switch ((selectedAlbums, videosLeftOut)) {
    (true, true) => 'Photos in your selected albums are backed up',
    (true, false) => 'Your selected albums are backed up',
    (false, true) => 'All photos backed up',
    _ => 'Nothing waiting to back up',
  };

  @override
  String upToDateFrom(DateTime day) => 'Up to date from ${this.day(day)}';

  @override
  String selectionBackedUp(int? count, DateTime? from, {required bool videos}) {
    final since = from == null ? '' : ' from ${day(from)} on';
    return switch (count) {
      1 => 'The item you selected$since is backed up',
      null =>
        'The photos ${videos ? 'and videos ' : ''}you selected$since are '
            'backed up',
      final n => 'The ${n.english} items you selected$since are backed up',
    };
  }

  @override
  String backedUpExcept(int n) => '$backedUp, except ${_items(n)}';

  @override
  String backedUpLeftOut(int n) => '$backedUp, ${_items(n)} left out';

  @override
  String get sentWaiting => 'Sent, waiting for confirmation';

  @override
  String failedAndWaiting(int failed, int waiting) =>
      '${_items(failed)} failed, ${_items(waiting)} not backed up';

  @override
  String failedToBackUp(int n) => '${_items(n)} failed to back up';

  @override
  String notBackedUp(int n) => '${_items(n)} not backed up';

  @override
  String backingUp(int? total, int done) {
    if (total != null) return 'Backing up ${_items(total)}';
    return done == 0
        ? 'Looking through your photos'
        : 'Backing up, ${done.english} done so far';
  }

  @override
  String unreadShared(int n) =>
      '${_items(n)} couldn’t be read from iCloud. Stube tries again later.';

  @override
  String get otherPhotosNotBackedUp => 'Your other photos are not backed up.';

  @override
  String get otherPhotosNotIncluded => 'Other photos aren’t included.';

  @override
  String videosLeftOut(String device, {required bool livePhotos}) {
    final part = livePhotos
        ? ', and neither is the video part of Live Photos'
        : '';
    return 'Videos aren’t included$part. Keep them on this $device.';
  }

  @override
  String olderNotIncluded(String device) =>
      'Older photos and videos on this $device aren’t included.';

  @override
  String get lastRunFailed => 'The last backup stopped because of a problem.';

  @override
  String nextTry(String when) => 'Next try: $when';

  @override
  String keepThem(int n, String device) => n == 1
      ? '1 item isn’t backed up yet, so keep it on this $device until it is.'
      : '${n.english} items aren’t backed up yet, so keep them on this $device until '
            'they are.';

  @override
  String keepUnconfirmed(int n, String device) => n == 1
      ? 'Keep this item on this $device until Stube has confirmed it.'
      : 'Keep these ${n.english} items on this $device until Stube has confirmed them.';

  @override
  String sentConfirming(int n) => 'Sent, confirming: ${_items(n)}';

  @override
  String sent(int n) => '${n.english} sent';

  @override
  String waiting(int n) => '${n.english} waiting';

  @override
  String get backingUpNow => 'Backing up';

  @override
  String inThisBackup(int done, int total) =>
      '${done.english} of ${total.english} in this backup';

  @override
  String startedAt(String time) => 'started $time';

  @override
  String get upNext => 'Up next';

  @override
  String toGo(int n) => '${n.english} to go';

  @override
  String get justSaved => 'Just saved';

  @override
  String get pictureSending => 'Being backed up';

  @override
  String get pictureWaiting => 'Waiting for backup';

  @override
  String get pictureSaved => 'Backed up';

  @override
  String get skippedWhenContinued =>
      'Photos already on Stube are skipped when backup continues.';

  @override
  String lastBackup(String when) => 'Last backup: $when';

  @override
  String get retryFailed => 'Couldn’t retry those items. Try again.';

  @override
  String get retrying => 'Retrying…';

  @override
  String retry(int n) => 'Retry ${_items(n)}';

  @override
  String get goesOnByItself => 'Goes on by itself';

  @override
  String get goesOnByItselfOnWifi => 'Goes on by itself on Wi-Fi';

  @override
  String pausedAt(String time) => 'Paused at $time';

  @override
  String savedOnStube(int saved, int total, int waiting, String device) =>
      '${saved.english} of ${_items(total)} ${saved == 1 ? 'is' : 'are'} saved on Stube. '
      '${waiting == 1 ? '1 is only on this $device for now, so keep it' : '${waiting.english} are only on this $device for now, so keep them'} '
      'until backup finishes.';

  @override
  String saved(int n) => '${n.english} saved';

  @override
  String get useMobileData => 'Use mobile data…';

  @override
  String get allowMobileData => 'Use mobile data';

  @override
  String mobileDataQuestion({
    required int items,
    required int? photos,
    required String setting,
  }) =>
      '${switch (photos) {
        null => '${_items(items)} ${items == 1 ? 'is' : 'are'} waiting.',
        1 => '1 photo is waiting.',
        _ => '${photos.english} photos are waiting.',
      }} '
      'Send photos over mobile data? This uses your data plan. Videos keep '
      'waiting for Wi-Fi. You can turn it off again on this page under '
      '“$setting”.';

  @override
  String get pressToCarryOn => 'Press “Back up now” to carry on';

  @override
  String get paused => 'Backup paused';

  @override
  String get waitingHeadline => 'Backup is waiting';

  @override
  (String, String) accountFull() =>
      ('Your Stube storage is full', 'Free up space, then try again.');

  @override
  (String, String) householdFull() => (
    'Your household’s Stube storage is full',
    'Ask the people in your household to free up space.',
  );

  @override
  (String, String) serverFull() => (
    'The Stube server is full',
    'Ask the person who runs your Stube to make space.',
  );

  @override
  (String, String) storageFull() =>
      ('Stube’s storage is full', 'Backup goes on once there is space again.');

  @override
  String get now => 'now';

  @override
  String todayAt(String time) => 'today at $time';

  @override
  String dateAt(String date, String time) => '$date at $time';

  @override
  String day(DateTime day) {
    const months = [
      'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
      'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', //
    ];
    final local = day.toLocal();
    return '${local.day} ${months[local.month - 1]} ${local.year}';
  }
}

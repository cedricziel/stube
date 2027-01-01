import '../byte_size.dart';
import '../counts.dart';

/// The words of the Backup screen below its top card, in one language: the lists of items,
/// the check after a restore, the progress and the large view.
abstract class BackupListWords {
  /// For the languages.
  const BackupListWords();

  /// How many more items a list holds than it shows.
  String more(int n);

  /// The heading of the [n] items that failed.
  String couldNot(int n);

  /// The heading of the [n] items backed up without their edit.
  String withoutEditTitle(int n);

  /// What is missing of [n] items backed up without their edit.
  String withoutEditNote(int n, String device);

  /// The heading of the [n] items the server refuses as too large.
  String tooLargeTitle(int n);

  /// What to do about [n] items that are too large.
  String tooLargeNote(int n, String device);

  /// The heading of [n] items of which only the confirmation is missing.
  String notConfirmed(int n);

  /// The heading of [n] items that wait.
  String waitingTitle(int n);

  /// [n] items the restored server lacks go out again, once backup is on when [off].
  String resent(int n, {required bool off});

  /// The restored server is being checked.
  String get checkingAfterRestore;

  /// A shared album named [album] (null when unnamed here) cannot be read, so the check
  /// stays open.
  String heldUp(String? album, String device, {required bool android});

  /// Some items got no answer.
  String get unanswered;

  /// The check has not finished.
  String get unfinished;

  /// The first words of an open check.
  String get restoredOlder;

  /// The first words of a finished check.
  String get restored;

  /// Nothing was lost.
  String allStillThere(String device);

  /// [n] items are gone and cannot be sent again from a limited library.
  String goneUnseen(int n);

  /// [n] items are gone from the server and from the device.
  String goneMissing(int n, String device);

  /// [n] items are gone and no longer part of the backup.
  String goneNotCovered(int n);

  /// The heading of the items for which the phone hands out another item's picture.
  String mixedUpTitle(String device);

  /// What that means for [n] items.
  String mixedUpNote(int n, String device);

  /// The button that puts a finished check away.
  String get dismiss;

  /// The button that fetches a waiting item once more.
  String get tryAgain;

  /// How far the download of a row's item is.
  String loadingFromCloud(int percent);

  /// The button that leaves an item out of the backup.
  String get leaveOut;

  /// The button that sends the original instead of the edit.
  String get backUpOriginal;

  /// The button that takes a left-out item in again.
  String get takeBack;

  /// The heading of the [n] items the person left out.
  String leftOutTitle(int n);

  /// What being left out means for [n] items.
  String leftOutNote(int n, String device);

  /// How many failed, under the bar.
  String failedCount(int n);

  /// How many are left, under the bar.
  String left(int n);

  /// The progress bar's name, with [rest] when the total is known.
  String progress(String? rest);

  /// [sent] of [total].
  String of(String sent, String total);

  /// [sent] when the total is unknown.
  String soFar(String sent);

  /// [bytes] as a size, with this language's decimal mark.
  String size(int bytes);

  /// The large view's title for a video or a photo.
  String itemTitle({required bool video});

  /// The large view has no picture.
  String get noPicture;
}

/// English.
class EnglishBackupListWords extends BackupListWords {
  /// Creates the words.
  const EnglishBackupListWords();

  String _items(int n) => n == 1 ? '1 item' : '${n.english} items';

  String _gone(int n) =>
      '${_items(n)} ${n == 1 ? 'is' : 'are'} gone from Stube';

  @override
  String more(int n) => 'and ${_items(n)} more';

  @override
  String couldNot(int n) => 'Couldn’t back up · ${n.english}';

  @override
  String withoutEditTitle(int n) => n == 1
      ? '1 item is backed up without your edit'
      : '${n.english} items are backed up without your edits';

  @override
  String withoutEditNote(int n, String device) =>
      '${n == 1 ? 'The original is' : 'The originals are'} backed up. Edits '
      'or slow motion made on this $device are not included yet.';

  @override
  String tooLargeTitle(int n) => 'Too large for Stube · ${n.english}';

  @override
  String tooLargeNote(int n, String device) =>
      'Stube can’t take files this large, so don’t delete '
      '${n == 1 ? 'it' : 'them'} from this $device.';

  @override
  String notConfirmed(int n) => 'Not confirmed yet · ${n.english}';

  @override
  String waitingTitle(int n) => 'Waiting · ${n.english}';

  @override
  String resent(int n, {required bool off}) =>
      '${_items(n)} ${n == 1 ? 'was' : 'were'} missing and will be sent '
      'again${off ? ' once backup is on' : ''}.';

  @override
  String get checkingAfterRestore =>
      'Checking that your photos are still there…';

  @override
  String heldUp(String? album, String device, {required bool android}) =>
      'Stube can’t read '
      '${album == null ? 'a shared album' : 'the shared album “$album”'}'
      ', so the check stays open. To finish without it, choose only selected '
      'ones and switch it off under '
      '“${android ? 'Folders' : 'Albums'} on this $device”.';

  @override
  String get unanswered =>
      'Stube didn’t answer for some items. It checks again later.';

  @override
  String get unfinished =>
      'The check hasn’t finished. Stube checks again later.';

  @override
  String get restoredOlder => 'Stube was restored from an older backup.';

  @override
  String get restored => 'Stube was restored.';

  @override
  String allStillThere(String device) =>
      'Everything this $device sent since then is still there.';

  @override
  String goneUnseen(int n) =>
      '${_gone(n)}. Stube can’t see all your photos, so it can’t send '
      '${n == 1 ? 'it' : 'them'} again.';

  @override
  String goneMissing(int n, String device) =>
      '${_gone(n)} and couldn’t be found on this $device.';

  @override
  String goneNotCovered(int n) =>
      '${_gone(n)} and ${n == 1 ? 'is' : 'are'} not part of what is backed up '
      'now.';

  @override
  String mixedUpTitle(String device) => 'Wrong picture on this $device';

  @override
  String mixedUpNote(int n, String device) => n == 1
      ? 'This $device hands out a different photo or video for 1 item in a '
            'shared album, so it is not backed up. Keep it wherever you still '
            'see the right one. Stube checks again with later backups.'
      : 'This $device hands out different photos or videos for ${n.english} items in '
            'shared albums, so they are not backed up. Keep them wherever you '
            'still see the right ones. Stube checks again with later backups.';

  @override
  String get dismiss => 'Dismiss';

  @override
  String get tryAgain => 'Try again';

  @override
  String loadingFromCloud(int percent) => 'Loading from iCloud: $percent%';

  @override
  String get leaveOut => 'Leave out';

  @override
  String get backUpOriginal => 'Back up the original';

  @override
  String get takeBack => 'Include again';

  @override
  String leftOutTitle(int n) => 'Left out · ${n.english}';

  @override
  String leftOutNote(int n, String device) =>
      'You left ${n == 1 ? 'it' : 'them'} out of the backup. '
      '${n == 1 ? 'It is' : 'They are'} not backed up, so keep '
      '${n == 1 ? 'it' : 'them'} on this $device.';

  @override
  String failedCount(int n) => '${n.english} failed';

  @override
  String left(int n) => '${n.english} left';

  @override
  String progress(String? rest) =>
      rest == null ? 'Backup progress' : 'Backup progress, $rest';

  @override
  String of(String sent, String total) => '$sent of $total';

  @override
  String soFar(String sent) => '$sent so far';

  @override
  String size(int bytes) => byteSize(bytes);

  @override
  String itemTitle({required bool video}) => video ? 'Video' : 'Photo';

  @override
  String get noPicture => 'No picture of this item here.';
}

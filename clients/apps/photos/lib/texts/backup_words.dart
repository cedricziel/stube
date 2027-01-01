import '../counts.dart';
import '../photos_backup_status.dart';
import 'backup_headline_words.dart';
import 'backup_list_words.dart';
import 'backup_page_words.dart';
import 'backup_reports_words.dart';
import 'backup_rules_words.dart';
import 'backup_rules_words_en.dart';
import 'backup_setup_words.dart';

/// What kind of item a row of the Backup screen is about.
enum BackupItemKind {
  /// A still picture.
  photo,

  /// A video.
  video,

  /// A picture with its moving part.
  livePhoto,

  /// Some other version of a picture.
  other,
}

/// What of an item could not be backed up: all of it, or one half of a pair.
enum BackupItemPart {
  /// A whole photo.
  photo,

  /// A whole video.
  video,

  /// A whole Live Photo.
  livePhoto,

  /// The still picture of a pair.
  stillHalf,

  /// The moving part of a Live Photo.
  videoHalf,

  /// The other version of a picture kept with it.
  otherHalf,
}

/// The Backup screen's words in one language.
abstract class BackupWords {
  /// For the languages.
  const BackupWords();

  /// The words of the top card.
  BackupHeadlineWords get headline;

  /// The words below the top card.
  BackupListWords get lists;

  /// The words around the lists.
  BackupPageWords get page;

  /// The words under the lists.
  BackupRulesWords get rules;

  /// The words of "Phone backups".
  BackupReportsWords get reports;

  /// The words of the first setup.
  BackupSetupWords get setup;

  /// What [hold] says, or null for [hold]'s own English words. [device] is what the person
  /// calls their device, [android] whether it is one without iCloud, [automatic] whether the
  /// phone also backs up by itself, [press] whether there is a button to name, and [short]
  /// asks for a row's short label.
  String? hold(
    PhotosBackupHold hold, {
    required String device,
    required bool android,
    required bool automatic,
    required bool press,
    required bool short,
  });

  /// On the phone's card of a run: nothing is counted yet.
  String get cardLooking;

  /// On the phone's card of a run: every item had its turn.
  String get cardFinishing;

  /// On the phone's card of a run: [count] items are left.
  String cardLeft(int count);

  /// What a row calls an item of [kind] taken on [day].
  String itemName(BackupItemKind kind, DateTime day);

  /// The code under a reason that does not say enough by itself.
  String errorCode(String code);

  /// Why [part] failed with problem [code], on a [device] that is [android] or not.
  String failure(
    String? code, {
    required BackupItemPart part,
    required String device,
    required bool android,
  });

  /// That [rest], the other half of a failed pair, is on Stube.
  String restOnStube(BackupItemPart rest);

  /// That [rest], the other half of a failed pair, is too large.
  String restTooLarge(BackupItemPart rest);
}

/// English.
class EnglishBackupWords extends BackupWords {
  /// Creates the words.
  const EnglishBackupWords();

  @override
  BackupHeadlineWords get headline => const EnglishBackupHeadlineWords();

  @override
  BackupListWords get lists => const EnglishBackupListWords();

  @override
  BackupPageWords get page => const EnglishBackupPageWords();

  @override
  BackupRulesWords get rules => const EnglishBackupRulesWords();

  @override
  BackupReportsWords get reports => const EnglishBackupReportsWords();

  @override
  BackupSetupWords get setup => const EnglishBackupSetupWords();

  @override
  String? hold(
    PhotosBackupHold hold, {
    required String device,
    required bool android,
    required bool automatic,
    required bool press,
    required bool short,
  }) => null;

  @override
  String get cardLooking => 'Looking through your photos';

  @override
  String get cardFinishing => 'Finishing';

  @override
  String cardLeft(int count) => '${count.english} left';

  @override
  String itemName(BackupItemKind kind, DateTime day) {
    final name = switch (kind) {
      BackupItemKind.photo => 'Photo',
      BackupItemKind.video => 'Video',
      BackupItemKind.livePhoto => 'Live Photo',
      BackupItemKind.other => 'Other version',
    };
    String two(int n) => n.toString().padLeft(2, '0');
    return '$name, ${day.year}-${two(day.month)}-${two(day.day)}';
  }

  @override
  String errorCode(String code) => 'Error code: $code';

  String _it(BackupItemPart part) => switch (part) {
    BackupItemPart.photo => 'this photo',
    BackupItemPart.video => 'this video',
    BackupItemPart.livePhoto => 'this Live Photo',
    BackupItemPart.stillHalf => 'the photo',
    BackupItemPart.videoHalf => 'the video part',
    BackupItemPart.otherHalf => 'the other version',
  };

  String _start(BackupItemPart part) {
    final it = _it(part);
    return '${it[0].toUpperCase()}${it.substring(1)}';
  }

  @override
  String failure(
    String? code, {
    required BackupItemPart part,
    required String device,
    required bool android,
  }) => switch (code) {
    // "Photos" is Apple's app: on Android it could be read as ours.
    'read-failed' =>
      android
          ? 'Your $device couldn’t read ${_it(part)}. Check that it opens on '
                'your $device, then retry.'
          : 'Your $device couldn’t read ${_it(part)}. Open it once in Photos, '
                'then retry.',
    'source-changed' => '${_start(part)} changed while it was being sent.',
    'digest-mismatch' =>
      '${_start(part)} arrived damaged, so Stube did not keep it.',
    'claim-lost' => 'Stube couldn’t finish saving ${_it(part)}.',
    _ => '${_start(part)} couldn’t be backed up.',
  };

  @override
  String restOnStube(BackupItemPart rest) => '${_start(rest)} is on Stube.';

  @override
  String restTooLarge(BackupItemPart rest) => '${_start(rest)} is too large.';
}

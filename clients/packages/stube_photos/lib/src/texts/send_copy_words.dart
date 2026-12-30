import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../photos_send_copy.dart' show PhotosSendCopyStatus;
import '../photos_send_copy_panel.dart' show PhotosCopyAction;
import 'send_copy_words_de.dart';

/// What a save adds beside the photo itself.
enum SavedMotion {
  /// Nothing.
  none,

  /// Its motion, as one Live Photo.
  livePhoto,

  /// Its motion, as a video of its own.
  video,
}

/// The words of the panel that sends or saves a copy of one photo or video.
abstract class SendCopyWords {
  /// For the languages.
  const SendCopyWords();

  /// The words in the language of the screen around [context].
  static SendCopyWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishSendCopyWords(),
        StubeLanguage.german => const GermanSendCopyWords(),
        StubeLanguage.germanFormal => const GermanSendCopyWords(formal: true),
      };

  /// What a save adds, on this [device], and what the file can tell.
  String save(
    String device, {
    required bool video,
    required bool again,
    required SavedMotion motion,
  });

  /// What a sent original contains.
  String sendOriginal({required bool video});

  /// What a sent preview contains.
  String get sendPreview;

  /// What a copy without metadata contains and what it does not hide.
  String get sendCleaned;

  /// The choice of the file as it is.
  String get original;

  /// The choice of a smaller copy.
  String get preview;

  /// The metadata switch.
  String get removeMetadata;

  /// Closes the question, or stops the fetch.
  String get cancel;

  /// Saves to this [device].
  String saveTo(String device);

  /// Saves another copy.
  String get saveAgain;

  /// Goes on to the system's share sheet.
  String get chooseWhere;

  /// While the copy is fetched.
  String preparing({required bool preview});

  /// While the device stores the copy.
  String get saving;

  /// Closes what the panel says.
  String get dismiss;

  /// The original landed on the device, with its motion as [motion].
  String saved(SavedMotion motion);

  /// The photo landed without its motion.
  String get savedWithoutMotion;

  /// Why a copy did not leave or land on this [device], or null when nothing is to be said.
  String? failure(
    PhotosSendCopyStatus status,
    String device, {
    required bool preview,
    required PhotosCopyAction action,
    required bool video,
  });
}

/// English.
class EnglishSendCopyWords extends SendCopyWords {
  /// Creates the words.
  const EnglishSendCopyWords();

  @override
  String save(
    String device, {
    required bool video,
    required bool again,
    required SavedMotion motion,
  }) {
    final what = again ? 'another copy of the original' : 'the original';
    final motionToo = switch (motion) {
      SavedMotion.none => '',
      SavedMotion.livePhoto => ' with its motion as a Live Photo,',
      SavedMotion.video => ' and its motion as a video,',
    };
    return 'Adds $what, unchanged,$motionToo to your Photos library on this '
        '$device. It can include where and when the '
        '${video ? 'video' : 'photo'} was taken.';
  }

  @override
  String sendOriginal({required bool video}) =>
      'This sends the original file, unchanged. It can include where and when '
      'the ${video ? 'video' : 'photo'} was taken. Nothing is sent until you '
      'pick an app or a person in the next step.';
  @override
  String get sendPreview =>
      'This sends a screen-sized copy. It may include metadata. Nothing is sent until you pick an app or a person in the next step.';
  @override
  String get sendCleaned =>
      'This sends a copy of the photo with its metadata removed, instead of '
      'the original. Removed: where and when it was taken, who took it, the '
      'camera and its settings, and any caption or rating. Kept: the picture '
      'itself, unchanged, and its orientation. Anything you can see in the '
      'picture, such as places, signs or people, stays visible. This works for '
      'supported JPEG photos only. Other formats, such as HEIC, are not '
      'supported, and many phone photos carry a motion clip, a depth map or an '
      'HDR gain map, or an unusual colour profile, which the app cannot rewrite '
      'safely. For any of these nothing is sent. Nothing is sent until you pick '
      'an app or a person in the next step.';
  @override
  String get original => 'Original';
  @override
  String get preview => 'Preview';
  @override
  String get removeMetadata => 'Remove metadata (JPEG only)';
  @override
  String get cancel => 'Cancel';
  @override
  String saveTo(String device) => 'Save to $device';
  @override
  String get saveAgain => 'Save again';
  @override
  String get chooseWhere => 'Choose where to send';
  @override
  String preparing({required bool preview}) =>
      preview ? 'Preparing a preview' : 'Preparing a copy of the original';
  @override
  String get saving => 'Saving to your Photos library';
  @override
  String get dismiss => 'Dismiss';
  @override
  String saved(SavedMotion motion) => switch (motion) {
    SavedMotion.none => 'Saved to your Photos library, unchanged.',
    SavedMotion.livePhoto =>
      'Saved to your Photos library as a Live Photo, unchanged.',
    SavedMotion.video =>
      'Saved to your Photos library, unchanged: the photo and, beside it, its '
          'motion as a video.',
  };
  @override
  String get savedWithoutMotion =>
      'The photo was saved to your Photos library, but without its motion.';

  @override
  String? failure(
    PhotosSendCopyStatus status,
    String device, {
    required bool preview,
    required PhotosCopyAction action,
    required bool video,
  }) {
    final send = action == PhotosCopyAction.send;
    final nothing = send ? 'Nothing was shared.' : 'Nothing was saved.';
    final kind = video ? 'video' : 'photo';
    return switch (status) {
      PhotosSendCopyStatus.metadataNotRemoved =>
        'Metadata could not be removed from this photo, so nothing was shared. '
            'This works for supported JPEG photos only: other formats, and photos '
            'with a motion clip, a depth map, an HDR gain map or an unusual '
            'colour profile, cannot be rewritten safely. Turn off "Remove '
            'metadata" to send the original instead.',
      PhotosSendCopyStatus.unsupported when video =>
        "Your $device can't store this kind of video. Send a copy instead.",
      PhotosSendCopyStatus.tooLarge when video =>
        'This video is too large to ${send ? 'send' : 'save'} '
            'here. Open Stube in a browser to '
            'download it.',
      PhotosSendCopyStatus.tooLarge =>
        'This photo is too large to ${send ? 'send as a copy' : 'save'}. $nothing',
      PhotosSendCopyStatus.unavailable =>
        'The ${preview ? 'preview' : 'original'} is not available right now. $nothing',
      PhotosSendCopyStatus.failed =>
        'The copy could not be prepared. $nothing Try again.',
      PhotosSendCopyStatus.permissionDenied =>
        'Photos is not allowed to add to your library. $nothing Allow it in '
            'Settings, then try again.',
      PhotosSendCopyStatus.noSpace =>
        'There is not enough space on this $device. $nothing',
      PhotosSendCopyStatus.unconfirmed when !send =>
        'Your $device did not say whether the $kind was saved. Check your Photos '
            'library before you try again.',
      PhotosSendCopyStatus.unsupported =>
        'This $device cannot store this kind of $kind. $nothing',
      _ => null,
    };
  }
}

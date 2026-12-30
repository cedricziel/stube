import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../album_add.dart' show albumItemWords;
import 'share_several_words_de.dart';

/// The words of the sheet that shares several photos.
abstract class ShareSeveralWords {
  /// For the languages.
  const ShareSeveralWords();

  /// The words in the language of the screen around [context].
  static ShareSeveralWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishShareSeveralWords(),
        StubeLanguage.german => const GermanShareSeveralWords(),
        StubeLanguage.germanFormal => const GermanShareSeveralWords(
          formal: true,
        ),
      };

  /// The sheet's title for [count] photos, or items once a [video] is among them.
  String title(int count, {required bool video});

  /// The choice of the files as they are.
  String get original;

  /// The choice of smaller copies.
  String get preview;

  /// What [preview] sends.
  String get previewNote;

  /// What [original] sends.
  String get originalNote;

  /// What [original] sends with [removeMetadata].
  String get cleanedNote;

  /// Videos keep what they carry.
  String get videosNote;

  /// The metadata switch.
  String get removeMetadata;

  /// What [removeMetadata] cannot do.
  String get removeMetadataNote;

  /// Goes on to the system's share sheet.
  String get chooseWhere;

  /// Closes the sheet.
  String get cancel;

  /// Closes an answer.
  String get back;

  /// The [number]th of [total] is fetched.
  String preparing(int number, int total);

  /// All are fetched.
  String get opening;

  /// Only [ready] of [total] could be fetched.
  String someReady(int ready, int total);

  /// Shares the [ready] ones.
  String shareReady(int ready);

  /// Shares smaller copies after the originals could not go.
  String get sharePreviews;

  /// [shared] of [total] went; the others stay chosen.
  String sharedSome(int shared, int total);

  /// Too much at once; [previews] when smaller copies were already chosen.
  String tooLarge({required bool previews});

  /// [failed] of [total] kept their metadata.
  String notCleaned(int failed, int total);

  /// The device gave no answer.
  String get unconfirmed;

  /// The account has to sign in again.
  String get signInAgain;

  /// The server does not give them.
  String get unavailable;

  /// Anything else.
  String get failed;
}

/// English.
class EnglishShareSeveralWords extends ShareSeveralWords {
  /// Creates the words.
  const EnglishShareSeveralWords();

  @override
  String title(int count, {required bool video}) =>
      'Share ${albumItemWords(count, video: video)}';
  @override
  String get original => 'Original';
  @override
  String get preview => 'Preview';
  @override
  String get previewNote =>
      'Smaller copies of the photos go to the app you choose, without location '
      'or camera data.';
  @override
  String get originalNote =>
      'The original files go to the app you choose, unchanged. They can include '
      'location data.';
  @override
  String get cleanedNote =>
      'Copies without location or camera data go to the app you choose.';
  @override
  String get videosNote =>
      'Videos are sent as originals and can include location data.';
  @override
  String get removeMetadata => 'Remove metadata (JPEG only)';
  @override
  String get removeMetadataNote =>
      'This works for JPEG photos only. If any chosen one cannot be cleaned, '
      'nothing is shared.';
  @override
  String get chooseWhere => 'Choose where to send';
  @override
  String get cancel => 'Cancel';
  @override
  String get back => 'Back';
  @override
  String preparing(int number, int total) => 'Preparing $number of $total';
  @override
  String get opening => 'Opening the share sheet';
  @override
  String someReady(int ready, int total) =>
      '$ready of $total are ready. Share those?';
  @override
  String shareReady(int ready) => 'Share $ready';
  @override
  String get sharePreviews => 'Share previews instead';
  @override
  String sharedSome(int shared, int total) =>
      'Shared $shared of $total. The other ${total - shared} could not be '
      'fetched and stay selected.';
  @override
  String tooLarge({required bool previews}) => previews
      ? 'Too large to share at once. Choose fewer videos.'
      : 'Too large to share at once. Choose fewer items or share previews.';
  @override
  String notCleaned(int failed, int total) =>
      '$failed of $total could not be cleaned of metadata. Nothing was shared.';
  @override
  String get unconfirmed => 'Your device did not say whether they were sent.';
  @override
  String get signInAgain => 'Sign in again to share. Nothing was shared.';
  @override
  String get unavailable =>
      'These are not available right now. Nothing was shared.';
  @override
  String get failed =>
      'They could not be prepared. Nothing was shared. Try again.';
}

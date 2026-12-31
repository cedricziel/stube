import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../album_page.dart';
import 'archive_words_de.dart';

/// The words of the page that saves photos as a ZIP.
abstract class ArchiveWords {
  /// For the languages.
  const ArchiveWords();

  /// The words in the language of the screen around [context].
  static ArchiveWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishArchiveWords(),
        StubeLanguage.german => const GermanArchiveWords(),
        StubeLanguage.germanFormal => const GermanArchiveWords(formal: true),
      };

  /// What is about to be saved: [chosen] items, or the whole album without a count.
  String question(int? chosen);

  /// Starts.
  String get prepare;

  /// While the server is asked.
  String get preparing;

  /// While [items] of [megabytes] arrive.
  String downloading(int items, int megabytes);

  /// The file [name] is ready for the person to place.
  String chooseWhere(String name);

  /// Asks for the name of the ZIP in the save window of the Mac.
  String get newName;

  /// It was saved.
  String get saved;

  /// The person or the page stopped it.
  String get cancelled;

  /// The album has no items.
  String get nothing;

  /// It could not be saved.
  String get failed;

  /// Leaves without saving.
  String get cancel;

  /// Leaves once it ended.
  String get done;

  /// Goes back to the album.
  String get backToAlbum;

  /// Goes back to the chosen photos.
  String get backToSelection;
}

/// English.
class EnglishArchiveWords extends ArchiveWords {
  /// Creates the words.
  const EnglishArchiveWords();

  @override
  String question(int? chosen) {
    final what = switch (chosen) {
      null => 'the entire album',
      1 => 'the selected item',
      _ => 'the $chosen selected items',
    };
    return 'Save $what as a ZIP. Originals may include location data. The ZIP includes a note if any items are skipped.';
  }

  @override
  String get prepare => 'Prepare ZIP';
  @override
  String get preparing => 'Preparing ZIP…';
  @override
  String downloading(int items, int megabytes) =>
      'Downloading ${AlbumPage.count(items)} (about $megabytes MB)…';
  @override
  String chooseWhere(String name) => 'Choose where to save $name.';
  @override
  String get newName => 'Choose a new ZIP filename. Hub keeps existing files.';
  @override
  String get saved =>
      'ZIP saved. Look for _stube-skipped.txt inside to see if Photos skipped any items.';
  @override
  String get cancelled => 'Save cancelled';
  @override
  String get nothing => 'Nothing to save in this album.';
  @override
  String get failed =>
      'Could not save the ZIP. Refresh Photos, check your connection and free space, then try again.';
  @override
  String get cancel => 'Cancel';
  @override
  String get done => 'Done';
  @override
  String get backToAlbum => 'Back to album';
  @override
  String get backToSelection => 'Back to selection';
}

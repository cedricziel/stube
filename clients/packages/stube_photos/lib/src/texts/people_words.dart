import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import 'people_words_de.dart';

/// The words of the people in the photos, as on the web.
abstract class PeopleWords {
  /// For the languages.
  const PeopleWords();

  /// The words in the language of the screen around [context].
  static PeopleWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishPeopleWords(),
        StubeLanguage.german => const GermanPeopleWords(),
        StubeLanguage.germanFormal => const GermanPeopleWords(formal: true),
      };

  /// The page of all of them, and the row that opens it.
  String get title;

  /// While they are read.
  String get loading;

  /// They could not be read.
  String get failed;

  /// Some are shown and the next ones could not be read.
  String get moreFailed;

  /// In place of a name that nobody has given yet.
  String get unnamed;

  /// Nobody was found yet.
  String get none;

  /// Why there is nobody.
  String get noneMeaning;

  /// Returns to all of them.
  String get back;

  /// Names somebody without a name.
  String get addName;

  /// Changes a name.
  String get rename;

  /// The field for the name.
  String get name;

  /// Who sees the name.
  String get nameAudience;

  /// No name was entered.
  String get nameMissing;

  /// A name of more than [most] characters was entered.
  String nameLong(int most);

  /// The server refuses the name.
  String get nameUnusable;

  /// Somebody else changed the person first, who is called [now].
  String nameChanged(String? now);

  /// The person is in no photo any more.
  String get nameGone;

  /// The name could not be saved.
  String get nameFailed;

  /// Saves the name.
  String get save;

  /// Closes a question.
  String get cancel;

  /// Does it once more.
  String get tryAgain;
}

/// English.
class EnglishPeopleWords extends PeopleWords {
  /// Creates the words.
  const EnglishPeopleWords();

  @override
  String get title => 'People';
  @override
  String get loading => 'Loading people';
  @override
  String get failed => 'The people could not be loaded';
  @override
  String get moreFailed => 'More people could not be loaded.';
  @override
  String get unnamed => 'Who is this?';
  @override
  String get none => 'No people yet';
  @override
  String get noneMeaning =>
      'Stube looks for faces in the photos of your household. The people it '
      'finds appear here.';
  @override
  String get back => 'Back to People';
  @override
  String get addName => 'Add name';
  @override
  String get rename => 'Rename';
  @override
  String get name => 'Name';
  @override
  String get nameAudience =>
      'Everyone in the household who sees a photo of this person sees the '
      'name too.';
  @override
  String get nameMissing => 'Enter a name';
  @override
  String nameLong(int most) => 'Use at most $most characters';
  @override
  String get nameUnusable => 'This name cannot be used. Try another one.';
  @override
  String nameChanged(String? now) => now == null
      ? 'Somebody changed this person in the meantime. Save again to use this '
            'name.'
      : 'Somebody changed this person in the meantime, who is now called '
            '$now. Save again to replace that name.';
  @override
  String get nameGone => "This person isn't here any more.";
  @override
  String get nameFailed => 'The name could not be saved. Try again.';
  @override
  String get save => 'Save';
  @override
  String get cancel => 'Cancel';
  @override
  String get tryAgain => 'Try again';
}

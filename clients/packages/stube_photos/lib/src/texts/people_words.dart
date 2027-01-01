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

  /// Asks whether chosen photos show somebody else.
  String notThemTitle(int photos);

  /// What happens to those photos.
  String notThemAbout(int photos);

  /// Takes the photos off the page.
  String get notThemConfirm;

  /// The photos are off the page.
  String notThemDone(int photos);

  /// Says that somebody else here is the same person.
  String get same;

  /// Above the people to choose from.
  String get sameTitle;

  /// What choosing somebody does.
  String get sameAbout;

  /// There is nobody to choose.
  String get sameNobody;

  /// Returns to the photos of the person.
  String get backToPhotos;

  /// Asks before two entries become one person.
  String get sameQuestion;

  /// What becomes of both, when the one who stays is called [name].
  String sameDetail(String? name, String? other);

  /// Makes one person of both.
  String get sameConfirm;

  /// One of the two is gone.
  String get sameGone;

  /// A correction did not work.
  String get failedAgain;

  /// Whether Stube looks for people, while it does not.
  String get facesTitle;

  /// What looking for people does.
  String get facesAbout;

  /// Starts looking for people.
  String get facesOn;

  /// Asks before that.
  String get facesOnQuestion;

  /// What happens then, and to whom.
  String get facesOnDetail;

  /// Something is stored from before.
  String get facesKept;

  /// All that is stored is being deleted.
  String get facesDeleting;

  /// The server has nothing that finds people.
  String get facesNoWorker;

  /// What finds people has not answered for a while.
  String get facesWorkerGone;

  /// Only somebody who manages the household may do that.
  String get facesRefused;

  /// Stops looking for people.
  String get facesOff;

  /// Asks before that.
  String get facesOffQuestion;

  /// What stays and what goes.
  String get facesOffDetail;

  /// Does it.
  String get facesOffConfirm;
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
  @override
  String notThemTitle(int photos) => photos == 1
      ? 'Is this somebody else?'
      : 'Do these $photos photos show somebody else?';
  @override
  String notThemAbout(int photos) => photos == 1
      ? 'Stube takes this photo off the page for everyone in the household '
            'and does not put it back. It stays in the library.'
      : 'Stube takes these photos off the page for everyone in the household '
            'and does not put them back. They stay in the library.';
  @override
  String get notThemConfirm => 'Take off this page';
  @override
  String notThemDone(int photos) => photos == 1
      ? '1 photo taken off this person'
      : '$photos photos taken off this person';
  @override
  String get same => 'Same person as…';
  @override
  String get sameTitle => 'Who is the same person?';
  @override
  String get sameAbout =>
      'Choose somebody who is the same person. Stube then shows all their '
      'photos on one page.';
  @override
  String get sameNobody => 'There is nobody else yet.';
  @override
  String get backToPhotos => 'Back to the photos';
  @override
  String get sameQuestion => 'Are they the same person?';
  @override
  String sameDetail(String? name, String? other) {
    final who = name ?? other;
    final lost = name != null && other != null && name != other
        ? ' The name $other goes away.'
        : '';
    return 'All photos are then shown ${who == null ? 'on one page' : 'as $who'}, '
        'for everyone in the household.$lost This cannot be undone.';
  }

  @override
  String get sameConfirm => 'Make one person';
  @override
  String get sameGone => "One of them isn't here any more.";
  @override
  String get failedAgain => 'That did not work. Try again.';

  @override
  String get facesTitle => 'Recognise people in photos';
  @override
  String get facesAbout =>
      "Stube finds the faces in your household's photos. Members can then name "
      'people here and open their photos.';
  @override
  String get facesOn => 'Switch on';
  @override
  String get facesOnQuestion => 'Recognise people in photos?';
  @override
  String get facesOnDetail =>
      'Stube looks for faces in all photos of this household, also in those of '
      'other members, and stores how each face looks. Ask the people in your '
      'photos first. Everything stays on your Stube server. Members see only '
      'people in photos they can see, and guests see nobody. You can switch it '
      'off here at any time, and delete all of it on the web.';
  @override
  String get facesKept =>
      'The faces and names found so far are still stored. You can delete them '
      'on the web under System → Search.';
  @override
  String get facesDeleting => 'All face data is being deleted…';
  @override
  String get facesNoWorker =>
      'People cannot be found in photos yet, because the photo worker is not '
      'set up on this server.';
  @override
  String get facesWorkerGone =>
      'The photo worker has not answered for a while. Until it does, no new '
      'people are found in photos.';
  @override
  String get facesRefused =>
      'Only somebody who manages the household can change this.';
  @override
  String get facesOff => 'Stop finding people';
  @override
  String get facesOffQuestion => 'Stop finding people?';
  @override
  String get facesOffDetail =>
      'Stube stops looking for faces and no longer shows the people to anyone '
      'in the household. It keeps the faces and names until you delete them on '
      'the web. Your photos stay as they are.';
  @override
  String get facesOffConfirm => 'Switch off';
}

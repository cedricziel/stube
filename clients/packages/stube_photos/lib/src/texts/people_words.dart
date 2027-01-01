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

  /// Above who is in a photo.
  String get inPhoto;

  /// A face without a name for a screen reader, the [place]th from the left.
  String facePlace(int place);

  /// How many faces in the photo have no name.
  String facesWithout(int faces);

  /// Shows the frames around the faces in a photo.
  String get showFaces;

  /// Hides them.
  String get hideFaces;

  /// Closes what only shows something.
  String get close;

  /// Opens the photos of the person.
  String get showPhotos;

  /// The person is hidden from the list of people.
  String get hidden;

  /// Says that a face is not the person it is shown as.
  String get somebodyElse;

  /// Above the people who have a name.
  String get known;

  /// A name given here goes to all photos of the person.
  String get nameEverywhere;

  /// What is said here is about this one face.
  String get onlyThisFace;

  /// All photos of somebody without a name go to [name].
  String joinsInto(String name);

  /// Somebody else is called [name] already.
  String nameExists(String name);

  /// The face is that of [name] already.
  String alreadyIs(String name);

  /// The face is not [name], and the person does not know who it is.
  String notKnown(String name);

  /// The face is that of [name] now.
  String savedAs(String name);

  /// The face is not that of [name] any more.
  String takenFrom(String name);

  /// Somebody else changed it first.
  String get faceChanged;

  /// The account may not change people.
  String get faceRefused;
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
  @override
  String get inPhoto => 'In this photo';
  @override
  String facePlace(int place) => 'Who is this? Face $place from the left';
  @override
  String facesWithout(int faces) =>
      faces == 1 ? '1 face has no name' : '$faces faces have no name';
  @override
  String get showFaces => 'Show faces';
  @override
  String get hideFaces => 'Hide faces';
  @override
  String get close => 'Close';
  @override
  String get showPhotos => 'Show photos';
  @override
  String get hidden => 'Hidden';
  @override
  String get somebodyElse => 'Somebody else';
  @override
  String get known => 'People with a name';
  @override
  String get nameEverywhere =>
      'All photos that Stube found of this person get the name, for everyone '
      'in the household who sees them.';
  @override
  String get onlyThisFace =>
      'Only this face changes. Everyone in the household who sees the photo '
      'sees the name too.';
  @override
  String joinsInto(String name) =>
      'All photos of this person are then shown as $name, for everyone in the '
      'household. This cannot be undone.';
  @override
  String nameExists(String name) =>
      'There is already somebody called $name. Choose them below, or save '
      'again to add somebody else with this name.';
  @override
  String alreadyIs(String name) =>
      'This face already belongs to $name. Save again to add somebody else '
      'with this name.';
  @override
  String notKnown(String name) => "Not $name, I don't know who";
  @override
  String savedAs(String name) => 'Saved as $name';
  @override
  String takenFrom(String name) => 'No longer shown as $name';
  @override
  String get faceChanged =>
      'This has changed in the meantime. Close this and look again.';
  @override
  String get faceRefused => "You can't change people in this household.";
}

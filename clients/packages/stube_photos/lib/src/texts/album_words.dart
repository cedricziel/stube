import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../album_add.dart' show albumItemWords;
import '../album_contributions.dart' show AlbumAudience;
import '../album_page.dart';
import 'album_words_de.dart';

/// Words that depend on the language of the page they appear on.
typedef AlbumText = String Function(AlbumWords says);

/// The words of the list of albums: making and changing one, adding photos to one, and the
/// albums of people who left.
abstract class AlbumWords {
  /// For the languages.
  const AlbumWords();

  /// The words in the language of the screen around [context].
  static AlbumWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishAlbumWords(),
        StubeLanguage.german => const GermanAlbumWords(),
        StubeLanguage.germanFormal => const GermanAlbumWords(formal: true),
      };

  /// The name of the account [id] in the household's member list [names].
  String person(Map<String, String> names, String id) =>
      names[id] ?? formerMember;

  /// The albums, as a title.
  String get albums;

  /// While the list is read.
  String get loading;

  /// While the list is read again.
  String get refreshing;

  /// While more of the list is read.
  String get loadingMore;

  /// Reads more of the list.
  String get loadMore;

  /// Reads the list again.
  String get refresh;

  /// The list could not be read.
  String get notLoaded;

  /// While one album is opened.
  String get opening;

  /// Leaves a linked album for the list.
  String get showAlbums;

  /// The server asked to wait.
  String get tryLater;

  /// Does something again that failed.
  String get retry;

  /// Reads something again that failed.
  String get reload;

  /// Asks again.
  String get tryAgain;

  /// The sign-in ended.
  String get signInToView;

  /// Goes to the sign-in.
  String get signInAgain;

  /// The switch to one's own albums.
  String get mine;

  /// The switch to what others share.
  String get sharedWithMe;

  /// Above one's own albums.
  String get yours;

  /// Above what others share.
  String get sharedWithYou;

  /// Opens the choice of the order.
  String get sort;

  /// The order by name.
  String get name;

  /// The order by the last change.
  String get recent;

  /// The order the list has now.
  String sortedBy({required bool name});

  /// Goes back to the order by the last change.
  String get showRecentFirst;

  /// Orders by name.
  String get sortByName;

  /// More the list can do.
  String get listOptions;

  /// Looks for an album.
  String get find;

  /// Empties the search.
  String get clearSearch;

  /// How far the search looked: the first [count] albums.
  String matchesOf(int count);

  /// The search found nothing.
  String get noMatch;

  /// Nobody shared an album yet.
  String get nothingShared;

  /// What appears once somebody shares.
  String get nothingSharedMeaning;

  /// There are no own albums yet.
  String get noAlbums;

  /// What appears once there are.
  String get noAlbumsMeaning;

  /// The way to the assistant's suggestions.
  String get review;

  /// How many photos and videos an album holds.
  String count(int items);

  /// An own album that others see.
  String get shared;

  /// Whose album it is.
  String sharedBy(String name);

  /// [sharedBy] inside what a screen reader says.
  String sharedBySpoken(String name);

  /// Who sees an album; [people] are the names of the [audience]'s accounts, as far as they are
  /// known.
  String sharedWith(AlbumAudience? audience, List<String> people);

  /// Stands for a person whose name is gone.
  String get formerMember;

  /// What is new in [album], or null when nothing is, or for a server that does not say.
  String? newMark(PhotosAlbumSummary album) => newWords(
    neverOpened: album.neverOpened ?? false,
    count: album.newCount ?? 0,
  );

  /// Whether an album is new altogether, else how many photos others added; null when nothing is
  /// new.
  String? newWords({required bool neverOpened, required int count});

  /// The menu of the album [title].
  String actionsFor(String title);

  /// Opens an album.
  String get open;

  /// Adds photos to an album.
  String get addPhotos;

  /// Shares an album.
  String get shareAlbum;

  /// Changes an album.
  String get editAlbum;

  /// Leaves an album of somebody else.
  String get leaveAlbum;

  /// Starts an album.
  String get newAlbum;

  /// While an album is made.
  String get creating;

  /// While an album is made for [count] photos.
  String creatingFor(int count);

  /// While [count] photos are added.
  String adding(int count);

  /// While an album's details are read.
  String get loadingAlbum;

  /// While an album is deleted.
  String get deletingAlbum;

  /// While an album is saved.
  String get savingAlbum;

  /// The album [name] is there, but its [count] photos are not in it.
  String createdWithout(String name, int count);

  /// The field for an album's name.
  String get albumName;

  /// What a name may be.
  String get nameLimit;

  /// The field for a description.
  String get description;

  /// What a description may be.
  String get descriptionLimit;

  /// The order inside an album.
  String get photoOrder;

  /// Newest photos first.
  String get newestFirst;

  /// Oldest photos first.
  String get oldestFirst;

  /// Last added photos first.
  String get addedFirst;

  /// Asks before the album [title] is deleted.
  String deleteQuestion(String title);

  /// Leaves things as they are.
  String get cancel;

  /// Leaves once it is done.
  String get done;

  /// Deletes.
  String get delete;

  /// Deletes the album.
  String get deleteAlbum;

  /// Saves the changes.
  String get save;

  /// Makes the album.
  String get create;

  /// Makes the album with the photos.
  String get createAndAdd;

  /// Goes back to the list.
  String get backToAlbums;

  /// Goes back to the album.
  String get backToAlbum;

  /// What the server said about [problem], or [otherwise] without an answer.
  String failure(StubeProblem? problem, String otherwise);

  /// Whether the album was made is not known.
  String get creationUnknown;

  /// Somebody else changed the album first.
  String get changedElsewhere;

  /// The changes were not saved.
  String get notUpdated;

  /// The album was not deleted.
  String get notDeleted;

  /// Adds to the album beside it.
  String get add;

  /// [add] for a screen reader.
  String addTo(String title, String description);

  /// Adds [count] photos, or items once a [video] is among them.
  String addCount(int count, {required bool video});

  /// Asks before [count] photos go into the shared album [title].
  String addQuestion(int count, String title, {required bool video});

  /// What adding to the album [title] answered.
  String added(
    List<AlbumAddResult> result,
    String title, {
    required bool video,
  });

  /// Why adding [count] things failed.
  String notAdded(StubeProblem? problem, int count, {required bool video});

  /// The shared albums could not be read.
  String get sharedNotLoaded;

  /// While it is read who sees an album.
  String get checkingAudience;

  /// It could not be read who sees an album.
  String get audienceNotRead;

  /// The account may not add to the album.
  String get mayNotAdd;

  /// Who sees an album before something is added to it.
  String whoSees(AlbumAudience audience, List<String> people);

  /// The [owner] can show it to more people.
  String ownerMayShare(String? owner);

  /// The originals say where they were taken.
  String originalsSayWhere({required bool video});

  /// Albums of people who left.
  String get leftBehind;

  /// There are none.
  String get noneLeftBehind;

  /// What they are.
  String get leftBehindMeaning;

  /// How many people see such an album.
  String seenBy(int people, {required bool everyone});

  /// [delete] for a screen reader.
  String deleteOf(String title);

  /// Asks before such an album is deleted.
  String deleteLeftBehind(String title);

  /// While such an album is deleted.
  String get deletingLeftBehind;

  /// The album [title] is gone.
  String deleted(String title);
}

/// English.
class EnglishAlbumWords extends AlbumWords {
  /// Creates the words.
  const EnglishAlbumWords();
  @override
  String get albums => 'Albums';
  @override
  String get loading => 'Loading albums';
  @override
  String get refreshing => 'Refreshing albums';
  @override
  String get loadingMore => 'Loading more albums';
  @override
  String get loadMore => 'Load more albums';
  @override
  String get refresh => 'Refresh albums';
  @override
  String get notLoaded => 'Could not load albums';
  @override
  String get opening => 'Opening album';
  @override
  String get showAlbums => 'Show albums';
  @override
  String get tryLater => 'Try again later';
  @override
  String get retry => 'Retry';
  @override
  String get reload => 'Retry';
  @override
  String get tryAgain => 'Try again';
  @override
  String get signInToView => 'Sign in again to view your albums.';
  @override
  String get signInAgain => 'Sign in again';
  @override
  String get mine => 'My albums';
  @override
  String get sharedWithMe => 'Shared with me';
  @override
  String get yours => 'Your albums';
  @override
  String get sharedWithYou => 'Shared with you';
  @override
  String get sort => 'Sort albums';
  @override
  String get name => 'Name';
  @override
  String get recent => 'Recent';
  @override
  String sortedBy({required bool name}) => 'Sort: ${name ? this.name : recent}';
  @override
  String get showRecentFirst => 'Show recent first';
  @override
  String get sortByName => 'Sort albums by name';
  @override
  String get listOptions => 'Album list options';
  @override
  String get find => 'Find an album';
  @override
  String get clearSearch => 'Clear search';
  @override
  String matchesOf(int count) => count == 1
      ? 'Showing matches from the first album'
      : 'Showing matches from the first $count albums';
  @override
  String get noMatch => 'No matching albums';
  @override
  String get nothingShared => 'Nothing shared with you yet';
  @override
  String get nothingSharedMeaning =>
      'Albums people in your household share with you will appear here.';
  @override
  String get noAlbums => 'No albums yet';
  @override
  String get noAlbumsMeaning => 'Albums you own will appear here.';
  @override
  String get review => 'Review from assistant';
  @override
  String count(int items) => AlbumPage.count(items);
  @override
  String get shared => 'Shared';
  @override
  String sharedBy(String name) => 'Shared by $name';
  @override
  String sharedBySpoken(String name) => 'shared by $name';
  @override
  String sharedWith(AlbumAudience? audience, List<String> people) {
    if (audience?.everyone ?? false) return 'Shared with everyone at home';
    return switch (people) {
      [] => shared,
      [final one] => 'Shared with $one',
      [final one, final two] => 'Shared with $one and $two',
      [final one, final two, final three] =>
        'Shared with $one, $two and $three',
      [final one, final two, ...final others] =>
        'Shared with $one, $two and ${others.length} others',
    };
  }

  @override
  String get formerMember => 'Someone who left';
  @override
  String? newWords({required bool neverOpened, required int count}) {
    if (neverOpened) return 'New';
    return count < 1 ? null : '${count > 99 ? '99+' : count} new';
  }

  @override
  String actionsFor(String title) => 'Actions for $title';
  @override
  String get open => 'Open';
  @override
  String get addPhotos => 'Add photos';
  @override
  String get shareAlbum => 'Share album';
  @override
  String get editAlbum => 'Edit album';
  @override
  String get leaveAlbum => 'Leave album';
  @override
  String get newAlbum => 'New album';
  @override
  String get creating => 'Creating album';
  @override
  String creatingFor(int count) =>
      'Creating album and adding ${count > 1 ? 'photos' : 'photo'}';
  @override
  String adding(int count) => 'Adding ${count > 1 ? 'photos' : 'photo'}';
  @override
  String get loadingAlbum => 'Loading album';
  @override
  String get deletingAlbum => 'Deleting album';
  @override
  String get savingAlbum => 'Saving album';
  @override
  String createdWithout(String name, int count) =>
      'Created $name. Retry to add the ${count > 1 ? 'photos' : 'photo'} to this album.';
  @override
  String get albumName => 'Album name';
  @override
  String get nameLimit => 'Use 1 to 200 characters.';
  @override
  String get description => 'Description';
  @override
  String get descriptionLimit => 'Use at most 2000 characters.';
  @override
  String get photoOrder => 'Photo order';
  @override
  String get newestFirst => 'Newest photos first';
  @override
  String get oldestFirst => 'Oldest photos first';
  @override
  String get addedFirst => 'Recently added first';
  @override
  String deleteQuestion(String title) =>
      'Delete “$title”? You can’t undo this. Its photos stay in your library.';
  @override
  String get cancel => 'Cancel';
  @override
  String get done => 'Done';
  @override
  String get delete => 'Delete';
  @override
  String get deleteAlbum => 'Delete album';
  @override
  String get save => 'Save';
  @override
  String get create => 'Create';
  @override
  String get createAndAdd => 'Create and add';
  @override
  String get backToAlbums => 'Back to Albums';
  @override
  String get backToAlbum => 'Back to album';
  @override
  String failure(StubeProblem? problem, String otherwise) =>
      problem?.title ?? otherwise;
  @override
  String get creationUnknown =>
      'Could not confirm album creation. Retry with the same details.';
  @override
  String get changedElsewhere => 'Changed elsewhere, try again';
  @override
  String get notUpdated => 'Could not update the album. Try again.';
  @override
  String get notDeleted => 'Could not delete the album. Try again.';
  @override
  String get add => 'Add';
  @override
  String addTo(String title, String description) =>
      ['Add to $title', if (description.isNotEmpty) description].join(', ');
  @override
  String addCount(int count, {required bool video}) =>
      'Add ${albumItemWords(count, video: video)}';
  @override
  String addQuestion(int count, String title, {required bool video}) =>
      'Add ${albumItemWords(count, video: video)} to “$title”?';
  @override
  String added(
    List<AlbumAddResult> result,
    String title, {
    required bool video,
  }) {
    final unavailable = result
        .where((r) => r == AlbumAddResult.unavailable)
        .length;
    if (result.length > 1) {
      final there = result.length - unavailable;
      final all = albumItemWords(result.length, video: video);
      if (there == 0) return notAdded(null, result.length, video: video);
      final count = unavailable == 0 ? all : '$there of $all';
      final said = result.contains(AlbumAddResult.alreadyPresent)
          ? '$count ${there == 1 ? 'is' : 'are'} now in $title'
          : 'Added $count to $title';
      return unavailable == 0 ? said : '$said. $unavailable unavailable.';
    }
    return switch (result.single) {
      AlbumAddResult.added => 'Added to $title',
      AlbumAddResult.alreadyPresent => 'Already in $title',
      AlbumAddResult.unavailable => notAdded(null, 1, video: video),
    };
  }

  @override
  String notAdded(StubeProblem? problem, int count, {required bool video}) =>
      failure(
        problem,
        count > 1
            ? 'Could not add these ${video ? 'items' : 'photos'}.'
            : 'Could not add this ${video ? 'video' : 'photo'}.',
      );
  @override
  String get sharedNotLoaded => 'Could not load albums shared with you.';
  @override
  String get checkingAudience => 'Checking who can see it';
  @override
  String get audienceNotRead => 'Could not read who can see this album.';
  @override
  String get mayNotAdd => 'You can’t add to this album.';
  @override
  String whoSees(AlbumAudience audience, List<String> people) {
    if (audience.everyone) {
      return 'Everyone in the household can see this album.';
    }
    return switch (people) {
      [] => 'Nobody else can see this album now.',
      [final one] => '$one can see this album.',
      [...final others, final last] =>
        '${others.join(', ')} and $last can see this album.',
    };
  }

  @override
  String ownerMayShare(String? owner) =>
      '${owner ?? 'Its owner'} can share it with more people later.';
  @override
  String originalsSayWhere({required bool video}) =>
      'People who see the album can download the originals, which include where each ${video ? '' : 'photo '}was taken.';
  @override
  String get leftBehind => 'Albums left behind';
  @override
  String get noneLeftBehind => 'No albums left behind';
  @override
  String get leftBehindMeaning =>
      'The people who shared these albums have left the household, so only a household owner can delete them.';
  @override
  String seenBy(int people, {required bool everyone}) => everyone
      ? 'Everyone in the household sees it'
      : people == 1
      ? '1 person sees it'
      : '$people people see it';
  @override
  String deleteOf(String title) => 'Delete: $title';
  @override
  String deleteLeftBehind(String title) =>
      'Delete “$title”? The album ends for everyone who sees it. No photo is deleted.';
  @override
  String get deletingLeftBehind => 'Deleting the album';
  @override
  String deleted(String title) => '“$title” is deleted.';
}

import 'package:flutter/widgets.dart' show BuildContext;
import 'package:material_ui/material_ui.dart'
    show DateUtils, MaterialLocalizations;
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../album_add.dart' show albumItemWords;
import 'album_page_words_de.dart';

/// The photos the person added to an album: how many are known, whether a video is among them,
/// and whether that is all of them.
typedef AlbumOwnPhotos = ({int count, bool video, bool complete});

/// The words of the page of one album, with its cover, leaving it, and the suggestion of an
/// assistant. Those it shares with the list of albums are `AlbumWords`.
abstract class AlbumPageWords {
  /// For the languages.
  const AlbumPageWords();

  /// The words in the language of the screen around [context].
  static AlbumPageWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishAlbumPageWords(),
        StubeLanguage.german => const GermanAlbumPageWords(),
        StubeLanguage.germanFormal => const GermanAlbumPageWords(formal: true),
      };

  /// While the photos are read.
  String get loading;

  /// While the photos are read again.
  String get refreshing;

  /// While more photos are read.
  String get loadingMore;

  /// Reads more photos.
  String get loadMore;

  /// Reads the photos again.
  String get refresh;

  /// The photos could not be read.
  String get notLoaded;

  /// Why, when no server answered.
  String get noAnswerWhy;

  /// Why, when the answer could not be used.
  String get notLoadedWhy;

  /// While it is read whether the photos may still be seen.
  String get checkingAccess;

  /// Shares the album [title].
  String share(String title);

  /// Changes the album [title].
  String edit(String title);

  /// Starts to choose photos.
  String get selectPhotos;

  /// Shows only favourites.
  String get favouritesOnly;

  /// Shows everything again.
  String get showAll;

  /// None of the loaded photos is a favourite.
  String get noFavourites;

  /// How to see the others.
  String get noFavouritesMeaning;

  /// The album holds nothing.
  String get empty;

  /// What appears once it does; the person [mayAdd] photos, or only its owner shares some.
  String emptyMeaning({required bool mayAdd});

  /// What a screen reader calls the [number]th thing, a [photo] or not.
  String tile(int number, {required bool photo});

  /// Shows all of a long description.
  String get more;

  /// [more] for a screen reader.
  String get showDescription;

  /// Shows the start of a long description.
  String get less;

  /// [less] for a screen reader.
  String get hideDescription;

  /// Nobody else in the household sees the album.
  String get notShared;

  /// The album page's line for an owner's album that nobody else sees.
  String get onlyYou;

  /// When the photos were taken, from [first] to [last].
  String days(DateTime first, DateTime last, MaterialLocalizations dates);

  /// A photo is not in the album any more.
  String get gone;

  /// One photo left the album [title].
  String removed(String title);

  /// [count] photos left the album [title], and [kept] could not.
  String removedCount(
    int count,
    String title, {
    required bool video,
    required int kept,
  });

  /// Asks before [count] photos leave the album [title]; they are the person's [own], or not all.
  String removeQuestion(
    int count,
    String title, {
    required bool video,
    required bool own,
  });

  /// Why photos did not leave the album.
  String notRemoved(StubeProblem? problem);

  /// What can be done only with the person's own photos, in an album that is the person's
  /// ([owned]) or not; [shares] where the app can share photos.
  String onlyOwn({required bool owned, required bool shares});

  /// The sheet that sets the cover.
  String get setCover;

  /// The cover the album has.
  String get coverNow;

  /// The cover it would get.
  String get coverAfter;

  /// Others see it as well.
  String get coverSeenByAll;

  /// Goes back to the newest photo as the cover.
  String get useNewest;

  /// The photo is the cover already.
  String get isCover;

  /// Makes the photo the cover.
  String get makeCover;

  /// The album has the new cover.
  String get coverChanged;

  /// Goes back to the cover before.
  String get undo;

  /// Going back failed.
  String get coverNotRestored;

  /// Why the cover was not set.
  String coverNotSet(StubeProblem? problem);

  /// Asks before the person leaves the album [title]. It [stays] visible where the whole household
  /// sees it. [forGood] where nobody can share it again. [own] is what the person added.
  String leaveQuestion(
    String title, {
    required bool stays,
    required bool forGood,
    required AlbumOwnPhotos? own,
  });

  /// The album [title] is shared with the whole household.
  String cannotLeave(String title);

  /// Why the person is still in the album.
  String notLeft(StubeProblem? problem);

  /// While it is read how the album is shared.
  String get checkingShares;

  /// While the person leaves.
  String get leaving;

  /// Leaves.
  String get leave;

  /// Closes a notice.
  String get ok;

  /// The page of a suggestion.
  String get review;

  /// While the suggestion is read.
  String get checkingSuggestion;

  /// There is no suggestion, or no longer.
  String get noSuggestion;

  /// Opens the suggested album.
  String get openAlbum;

  /// Names the album's id.
  String get albumId;

  /// Names the server.
  String get server;

  /// Names the account.
  String get account;

  /// Names the household.
  String get household;
}

/// English.
class EnglishAlbumPageWords extends AlbumPageWords {
  /// Creates the words.
  const EnglishAlbumPageWords();

  @override
  String get loading => 'Loading album contents';
  @override
  String get refreshing => 'Refreshing album contents';
  @override
  String get loadingMore => 'Loading more album contents';
  @override
  String get loadMore => 'Load more album contents';
  @override
  String get refresh => 'Refresh album contents';
  @override
  String get notLoaded => "Photos couldn't be loaded";
  @override
  String get noAnswerWhy => 'Check your connection and try again.';
  @override
  String get notLoadedWhy => 'Try again in a moment.';
  @override
  String get checkingAccess => 'Checking album access';

  @override
  String share(String title) => 'Share album $title';
  @override
  String edit(String title) => 'Edit album $title';
  @override
  String get selectPhotos => 'Select photos';
  @override
  String get favouritesOnly => 'Show favourites only';
  @override
  String get showAll => 'Show all items';
  @override
  String get noFavourites => 'No favourites in loaded items';
  @override
  String get noFavouritesMeaning =>
      'Choose Show all items to see the rest of the album.';
  @override
  String get empty => 'No photos in this album';
  @override
  String emptyMeaning({required bool mayAdd}) => mayAdd
      ? 'Photos added to this album will appear here.'
      : 'Photos its owner shares will appear here.';
  @override
  String tile(int number, {required bool photo}) =>
      '${photo ? 'Photo' : 'Item'} $number';

  @override
  String get more => 'More';
  @override
  String get showDescription => 'Show description';
  @override
  String get less => 'Less';
  @override
  String get hideDescription => 'Hide description';
  @override
  String get notShared => 'Not shared with anyone at home';
  @override
  String get onlyYou => 'Saved on Stube · only you can see it';
  @override
  String days(DateTime first, DateTime last, MaterialLocalizations dates) {
    final month = dates.formatMonthYear(first);
    if (first == last) return '${first.day} $month';
    if (DateUtils.isSameMonth(first, last)) {
      return '${first.day}–${last.day} $month';
    }
    return '${dates.formatShortDate(first)} – ${dates.formatShortDate(last)}';
  }

  @override
  String get gone => 'This photo is no longer available in this album.';
  @override
  String removed(String title) => 'Removed from $title';
  @override
  String removedCount(
    int count,
    String title, {
    required bool video,
    required int kept,
  }) {
    final said = 'Removed ${albumItemWords(count, video: video)} from $title';
    return kept == 0 ? said : '$said. $kept could not be removed.';
  }

  @override
  String removeQuestion(
    int count,
    String title, {
    required bool video,
    required bool own,
  }) {
    final stays = count == 1 ? 'It stays' : 'They stay';
    return 'Remove ${albumItemWords(count, video: video)} from “$title”? '
        '$stays in ${own ? 'your library' : 'the library of whoever added them'}.';
  }

  @override
  String notRemoved(StubeProblem? problem) =>
      problem?.title ?? 'Could not remove these photos. Try again.';
  @override
  String onlyOwn({required bool owned, required bool shares}) => owned
      ? 'Only your own photos can be '
            '${shares ? 'shared or ' : ''}added to another album.'
      : 'Only photos you added can be '
            '${shares ? 'shared, ' : ''}removed or added to another album.';

  @override
  String get setCover => 'Set as album cover';
  @override
  String get coverNow => 'Now';
  @override
  String get coverAfter => 'After';
  @override
  String get coverSeenByAll =>
      'Everyone the album is shared with sees the new cover.';
  @override
  String get useNewest => 'Use the newest photo';
  @override
  String get isCover => 'This is the cover';
  @override
  String get makeCover => 'Set as cover';
  @override
  String get coverChanged => 'Cover changed';
  @override
  String get undo => 'Undo';
  @override
  String get coverNotRestored => 'Couldn’t change the cover back';
  @override
  String coverNotSet(StubeProblem? problem) => problem?.status == 412
      ? 'The album changed elsewhere'
      : problem?.title ?? 'Could not set the cover';

  @override
  String leaveQuestion(
    String title, {
    required bool stays,
    required bool forGood,
    required AlbumOwnPhotos? own,
  }) {
    final question = 'Leave “$title”?';
    if (stays) {
      return '$question It is also shared with everyone in the household, '
          'so you will still see it.';
    }
    final photos = switch (own) {
      null || (count: 0, video: _, complete: true) => null,
      (count: 0, video: _, complete: false) => 'any photos',
      (:final count, :final video, complete: false) =>
        'at least ${albumItemWords(count, video: video)}',
      (count: 1, :final video, complete: true) =>
        'the ${video ? 'video' : 'photo'}',
      (:final count, :final video, complete: true) =>
        'the ${albumItemWords(count, video: video)}',
    };
    final until = forGood ? '' : ', until the album is shared with you again';
    return [
      question,
      'You will no longer see it.',
      if (photos != null) 'Others will no longer see $photos you added$until.',
      if (forGood)
        'Nobody can share it with you again, so this cannot be undone.',
    ].join(' ');
  }

  @override
  String cannotLeave(String title) =>
      '“$title” is shared with everyone in the household, '
      'so you cannot leave it.';
  @override
  String notLeft(StubeProblem? problem) =>
      problem?.title ?? 'Could not leave the album. Try again.';
  @override
  String get checkingShares => 'Checking how it is shared';
  @override
  String get leaving => 'Leaving the album';
  @override
  String get leave => 'Leave';
  @override
  String get ok => 'OK';

  @override
  String get review => 'Review album';
  @override
  String get checkingSuggestion => 'Checking suggestion';
  @override
  String get noSuggestion => 'Suggestion unavailable';
  @override
  String get openAlbum => 'Open album';
  @override
  String get albumId => 'Album ID';
  @override
  String get server => 'Server';
  @override
  String get account => 'Account';
  @override
  String get household => 'Household';
}

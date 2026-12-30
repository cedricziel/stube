import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import 'search_words_de.dart';

/// The statement shown for an empty first page, whatever the cause of the emptiness.
const photosSearchEmptyTitle = 'No photos found in these search results.';

/// The owner line of [photosSearchEmptyTitle].
const photosSearchEmptyHint =
    'If photos you expect are missing, a household owner or admin can rebuild the search index.';

/// Said with the results while the household's photos are read for the first time.
const photosStillReading =
    'Your photos are still being read. Some may be missing here.';

/// The words of the search for photos and albums.
abstract class SearchWords {
  /// For the languages.
  const SearchWords();

  /// The words in the language of the screen around [context].
  static SearchWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishSearchWords(),
        StubeLanguage.german => const GermanSearchWords(),
        StubeLanguage.germanFormal => const GermanSearchWords(formal: true),
      };

  /// The page.
  String get title;

  /// The field.
  String get field;

  /// Before anything was typed.
  String get start;

  /// How to begin.
  String get startMeaning;

  /// While it is read whether the server searches.
  String get checking;

  /// Why the field is off meanwhile.
  String get offWhileChecking;

  /// Why the field is off when that could not be read.
  String get offUntilConfirmed;

  /// Why the field is off on a server that does not search.
  String get offHere;

  /// Why the field is off otherwise.
  String get offForNow;

  /// The server does not search.
  String get notAvailable;

  /// It could not be read whether the server searches.
  String get notChecked;

  /// While it is read again.
  String get checkingAgain;

  /// What happens until then.
  String get sendsNothing;

  /// When it can be asked again.
  String tryAfter(String time);

  /// Asks again.
  String get retry;

  /// The sign-in ended.
  String get signInAgain;

  /// What that does not change.
  String get staysSignedIn;

  /// While the server searches.
  String get searching;

  /// Above the results for [query].
  String resultsFor(String query);

  /// While the results of another query are read.
  String get updating;

  /// While more results are read.
  String get loadingMore;

  /// The rest of the results is gone.
  String get noMore;

  /// Goes back to the field.
  String get newSearch;

  /// No photo was found.
  String get empty;

  /// Who can help then.
  String get emptyHint;

  /// What helps where the query is short.
  String get shortQuery;

  /// While the photos are read for the first time.
  String get stillReading;

  /// The server did not answer.
  String get unavailable;

  /// The answer could not be read.
  String get failed;

  /// Shows all [count] albums that were found.
  String showAllAlbums(int count);

  /// Leaves an album for the results.
  String get backToResults;
}

/// English.
class EnglishSearchWords extends SearchWords {
  /// Creates the words.
  const EnglishSearchWords();

  @override
  String get title => 'Search';
  @override
  String get field => 'Search photos';
  @override
  String get start => 'Search your photos';
  @override
  String get startMeaning => 'Type a word to search.';
  @override
  String get checking => 'Checking search';
  @override
  String get offWhileChecking => 'Search is off while it checks';
  @override
  String get offUntilConfirmed => 'Search is off until the server confirms it';
  @override
  String get offHere => 'Search is off on this server';
  @override
  String get offForNow => 'Search is off for now';
  @override
  String get notAvailable => "Search isn't available on this server right now";
  @override
  String get notChecked => "Can't check whether search is available";
  @override
  String get checkingAgain => 'Checking again.';
  @override
  String get sendsNothing =>
      'Search sends nothing until the server confirms it.';
  @override
  String tryAfter(String time) => 'Try again after $time';
  @override
  String get retry => 'Retry';
  @override
  String get signInAgain => 'Sign in again to search';
  @override
  String get staysSignedIn => 'Your account stays signed in on this device.';
  @override
  String get searching => 'Searching';
  @override
  String resultsFor(String query) => 'Results for “$query”';
  @override
  String get updating => 'Updating results';
  @override
  String get loadingMore => 'Loading more results';
  @override
  String get noMore => 'More results are no longer available for this search.';
  @override
  String get newSearch => 'Start a new search';
  @override
  String get empty => photosSearchEmptyTitle;
  @override
  String get emptyHint => photosSearchEmptyHint;
  @override
  String get shortQuery => 'Try a whole word or at least three letters.';
  @override
  String get stillReading => photosStillReading;
  @override
  String get unavailable => 'Search is unavailable';
  @override
  String get failed => 'Something went wrong';
  @override
  String showAllAlbums(int count) => 'Show all albums ($count)';
  @override
  String get backToResults => 'Back to search results';
}

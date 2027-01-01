import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../album_add.dart' show albumItemWords;
import '../photos_library_failure.dart' show LibraryFault;
import '../photos_library_filter.dart' show PhotosLibraryFilter;
import '../photos_selection_action.dart' show PhotosSelectionKind;
import '../photos_send_copy.dart' show photosShareMaxItems;
import 'library_words_de.dart';

/// The words of the Library: its list, its filters, the selection and why it shows no photos.
abstract class LibraryWords {
  /// For the languages.
  const LibraryWords();

  /// The words in the language of the screen around [context].
  static LibraryWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishLibraryWords(),
        StubeLanguage.german => const GermanLibraryWords(),
        StubeLanguage.germanFormal => const GermanLibraryWords(formal: true),
      };

  /// The way to the albums.
  String get albums;

  /// The way to the search.
  String get search;

  /// The page belongs to someone else's sign-in: the title.
  String get notOpened;

  /// The page belongs to someone else's sign-in: why.
  String get notOpenedWhy;

  /// The chip of [filter].
  String filter(PhotosLibraryFilter filter);

  /// Nothing passes [filter].
  String nothingIn(PhotosLibraryFilter filter);

  /// While the list is read.
  String get loading;

  /// What an empty Library is for.
  String get emptyMeaning;

  /// Leads to the phone's backup.
  String get backUp;

  /// The household does not use Photos: the title.
  String get turnedOff;

  /// The household does not use Photos: what that means.
  String get turnedOffMeaning;

  /// Why the Library is not shown.
  ({String title, String? detail}) problem(LibraryFault fault);

  /// The sign-in ended.
  String get signInToView;

  /// Goes to the sign-in.
  String get signInAgain;

  /// How many things a month holds; [number] is [count] as this language writes it.
  String items(int count, String number);

  /// Said in place of the count: the month left the Library.
  String get monthGone;

  /// Said in place of the count: the month is not saved here.
  String get monthOffline;

  /// Said in place of the count: this person may see none of its photos.
  String get monthNotAccessible;

  /// Why photos chosen in [month] cannot be used; [note] is what the month says itself.
  String monthNotLoaded(String month, String note);

  /// Reads something again.
  String get retry;

  /// Starts choosing photos.
  String get select;

  /// Opens a photo or video from its menu.
  String get open;

  /// Goes on with the chosen photos.
  String get next;

  /// The way to a month, and the title of the question.
  String get goToMonth;

  /// Said once the photo is closed.
  String get previewClosed;

  /// How many are chosen, and whether that is the [limit].
  String selected(int count, {bool limit = false});

  /// No more than [limit] can be chosen.
  String tooMany(int limit, {required bool video});

  /// Too many are chosen to share them.
  String get tooManyToShare;

  /// The menu of [count] photos, or items once a [video] is among them.
  String actionsFor(int count, {required bool video});

  /// [kind] in full.
  String action(PhotosSelectionKind kind);

  /// [kind] below its icon.
  String actionShown(PhotosSelectionKind kind);

  /// [kind] where there is little room.
  String actionShort(PhotosSelectionKind kind);

  /// What a screen reader says for [item].
  String caption(StubeMediaItem item);

  /// What a tap on [caption] does: open it, or, while choosing, take it in or out.
  String tile(String caption, {required bool video, required bool? selected});

  /// Reads the small picture of [caption] again.
  String retryTile(String caption);
}

/// English.
class EnglishLibraryWords extends LibraryWords {
  /// Creates the words.
  const EnglishLibraryWords();

  @override
  String get albums => 'Albums';
  @override
  String get search => 'Search';
  @override
  String get notOpened => "Photos wasn't opened";
  @override
  String get notOpenedWhy =>
      'This page belongs to another account or household than the one '
      'signed in, so nothing was loaded.';
  @override
  String filter(PhotosLibraryFilter filter) => switch (filter) {
    PhotosLibraryFilter.all => 'All',
    PhotosLibraryFilter.photos => 'Photos',
    PhotosLibraryFilter.videos => 'Videos',
    PhotosLibraryFilter.favourites => 'Favourites',
  };
  @override
  String nothingIn(PhotosLibraryFilter filter) => switch (filter) {
    PhotosLibraryFilter.all || PhotosLibraryFilter.photos => 'No photos yet',
    PhotosLibraryFilter.videos => 'No videos yet',
    PhotosLibraryFilter.favourites => 'No favourites yet',
  };
  @override
  String get loading => 'Loading your library';
  @override
  String get emptyMeaning =>
      'Photos in your household library will show up here.';
  @override
  String get backUp => 'Back up your photos';
  @override
  String get turnedOff => 'Photos is turned off';
  @override
  String get turnedOffMeaning => 'Photos is turned off for this household.';
  @override
  ({String title, String detail}) problem(LibraryFault fault) =>
      switch (fault) {
        LibraryFault.offline => (
          title: "Can't reach your server",
          detail: 'Check your connection and try again.',
        ),
        LibraryFault.denied => (
          title: 'No access to Photos',
          detail: 'Ask a household admin for access.',
        ),
        LibraryFault.tooLarge => (
          title: 'Library too large',
          detail: 'This library has more photos than the app can show.',
        ),
        LibraryFault.busy => (
          title: 'Too many requests',
          detail: 'Try again in a moment.',
        ),
        LibraryFault.unavailable => (
          title: 'Photos is unavailable',
          detail: 'Try again in a moment.',
        ),
        LibraryFault.changed => (
          title: 'Your library changed',
          detail: 'Try again to load the latest version.',
        ),
        LibraryFault.other => (
          title: 'Something went wrong',
          detail: 'Try again.',
        ),
      };
  @override
  String get signInToView => 'Sign in again to view your library.';
  @override
  String get signInAgain => 'Sign in again';
  @override
  String items(int count, String number) =>
      '$number ${count == 1 ? 'item' : 'items'}';
  @override
  String get monthGone => 'Month no longer available';
  @override
  String get monthOffline => 'Its photos need the server';
  @override
  String get monthNotAccessible => 'No accessible photos in this month';
  @override
  String monthNotLoaded(String month, String note) =>
      'Couldn\u2019t load $month. $note.';
  @override
  String get retry => 'Retry';
  @override
  String get select => 'Select';
  @override
  String get open => 'Open';
  @override
  String get next => 'Next';
  @override
  String get goToMonth => 'Go to month';
  @override
  String get previewClosed => 'Preview closed';
  @override
  String selected(int count, {bool limit = false}) =>
      '$count selected${limit ? ' (limit)' : ''}';
  @override
  String tooMany(int limit, {required bool video}) =>
      'You can select up to $limit ${video ? 'items' : 'photos'} at once.';
  @override
  String get tooManyToShare => 'Choose $photosShareMaxItems or fewer to share.';
  @override
  String actionsFor(int count, {required bool video}) =>
      'Actions for ${albumItemWords(count, video: video)}';
  @override
  String action(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Share',
    PhotosSelectionKind.addToAlbum => 'Add to album',
    PhotosSelectionKind.removeFromAlbum => 'Remove from album',
    PhotosSelectionKind.notThisPerson => 'Not this person',
    PhotosSelectionKind.saveZip => 'Save ZIP…',
    PhotosSelectionKind.saveZipToFiles => 'Save ZIP to Files',
  };
  @override
  String actionShown(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Share',
    PhotosSelectionKind.addToAlbum => 'Add to album',
    PhotosSelectionKind.removeFromAlbum => 'Remove',
    PhotosSelectionKind.notThisPerson => 'Not this person',
    PhotosSelectionKind.saveZip ||
    PhotosSelectionKind.saveZipToFiles => 'Save ZIP',
  };
  @override
  String actionShort(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Share',
    PhotosSelectionKind.addToAlbum => 'Add',
    PhotosSelectionKind.removeFromAlbum => 'Remove',
    PhotosSelectionKind.notThisPerson => 'Not them',
    PhotosSelectionKind.saveZip || PhotosSelectionKind.saveZipToFiles => 'ZIP',
  };
  @override
  String caption(StubeMediaItem item) => item.label;
  @override
  String tile(String caption, {required bool video, required bool? selected}) =>
      switch (selected) {
        null => video ? 'Open $caption' : 'Open photo, $caption',
        false => 'Select ${video ? 'video' : 'photo'}, $caption',
        true => 'Deselect ${video ? 'video' : 'photo'}, $caption',
      };
  @override
  String retryTile(String caption) => 'Retry thumbnail, $caption';
}

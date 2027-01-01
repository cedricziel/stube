import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_ui/stube_ui.dart';

import '../byte_size.dart';
import '../import/album_guard.dart' show AlbumViewers;
import '../import/share_eligibility.dart' show Ineligible;
import 'share_words_de.dart';

/// The words of the sheet a share is confirmed on, and of its preparing view, in one language.
abstract class ShareWords {
  /// For the languages.
  const ShareWords();

  /// The words in [language].
  static ShareWords inLanguage(StubeLanguage language) => switch (language) {
    StubeLanguage.english => const EnglishShareWords(),
    StubeLanguage.german => const GermanShareWords(),
    StubeLanguage.germanFormal => const GermanShareWords(formal: true),
  };

  /// The words for a part that English screens share: German only under a translated one.
  static ShareWords of(BuildContext context) =>
      inLanguage(StubeTranslated.languageOf(context));

  /// The sheet's title.
  String get title;

  /// Above the places the items can go.
  String get addTo;

  /// The choice of no album.
  String get libraryOnly;

  /// Under [libraryOnly].
  String get libraryOnlyNote;

  /// Where an account is, in the household named [household] or, without one, the current one.
  String where(String server, String? household);

  /// Nobody is signed in.
  String get signInFirst;

  /// The account chosen before is gone.
  String get chooseAccount;

  /// Under an album that somebody else owns.
  String get sharedWithYou;

  /// An album without a name.
  String get unnamedAlbum;

  /// The box under a warning.
  String get understood;

  /// While the albums are read.
  String get readingAlbums;

  /// The albums could not be read.
  String get albumsUnavailable;

  /// The account may not list albums.
  String get albumsDenied;

  /// The warning of an album whose audience is not known.
  String get audienceUnknown;

  /// The warning of a shared album; [theirs] when somebody else owns it.
  String audienceShared({required bool theirs});

  /// The warning of an album shared with [viewers].
  String audienceNamed(AlbumViewers viewers, {required bool theirs});

  /// The mobile data switch.
  String get mobileData;

  /// Under [mobileData].
  String get mobileDataNote;

  /// Beside the bar while items are still being prepared.
  String get preparing;

  /// How many items and their [size].
  String summary(int count, String size);

  /// [bytes] as a size, with this language's decimal mark.
  String size(int bytes);

  /// The button that adds.
  String get add;

  /// The button that leaves.
  String get cancel;

  /// The button where there is nothing to add to.
  String get close;

  /// While the share is added.
  String get adding;

  /// The first [shown] names, and how many [more] there are.
  String andMore(String shown, int more);

  /// Items that are no photo or video.
  String notMedia(int count, String names);

  /// Items whose type nobody said.
  String unidentified(int count, String names);

  /// Items that could not be read.
  String unreadable(int count, String names);

  /// Items that took too long to open.
  String tooSlow(int count, String names);

  /// Items over the size limit of one share.
  String overSize(int count, String names);

  /// Items past the number one share takes.
  String overCap(int count);

  /// Items the [device] had no room for.
  String noSpace(int count, String names, String device);

  /// The title of the preparing view.
  String get preparingTitle;

  /// Before the items are counted.
  String get readingItems;

  /// How many items were looked at.
  String checked(int ready, int total);

  /// Why an Add was refused.
  String refusal(Ineligible reason);

  /// The copies could not be removed.
  String get removeFailed;

  // The short messages the app shows around the sheet: reasons and counts only.

  /// A share is held and the screen offers a signed-in account to open.
  String get openOrSignIn;

  /// The platform could not take the share.
  String get notTaken;

  /// Another part of the app holds the account; the share waits.
  String get busyWaiting;

  /// The same, given up.
  String get busyGaveUp;

  /// The import did not open.
  String get notReady;

  /// The room for waiting shares is taken.
  String get earlierWaiting;

  /// Every item took too long to open.
  String get allTooSlow;

  /// No item could be added.
  String get noneAdded;

  /// An unexpected failure, before or after Add.
  String failed({required bool confirmed});

  /// A Cancel could not remove the copies; nobody can try again.
  String get copiesStay;

  /// The account changed under the share.
  String get accountChanged;

  /// The share was decided elsewhere.
  String get alreadyDecided;

  /// The share ended with no better reason.
  String get notAdded;

  /// Why the app did not take the share.
  String notTakenFor(Ineligible reason);
}

/// English.
class EnglishShareWords extends ShareWords {
  /// Creates the words.
  const EnglishShareWords();

  @override
  String get title => 'Add to Stube Photos';
  @override
  String get addTo => 'Add to';
  @override
  String get libraryOnly => 'Library only';
  @override
  String get libraryOnlyNote => 'Added to your library, in no album.';
  @override
  String where(String server, String? household) => household == null
      ? '$server · Current household'
      : '$server · Household $household';
  @override
  String get signInFirst => 'Sign in to Stube Photos first.';
  @override
  String get chooseAccount => 'Choose the account to add these to.';
  @override
  String get sharedWithYou => 'Shared with you';
  @override
  String get unnamedAlbum => 'Album';
  @override
  String get understood => 'I understand';
  @override
  String get readingAlbums => 'Reading your albums';
  @override
  String get albumsUnavailable => "Albums can't be listed right now.";
  @override
  String get albumsDenied => "Albums can't be listed for this account.";
  @override
  String get audienceUnknown =>
      "Stube Photos can't check who can see this album. Photos you add join "
      'it, with their location, for everyone who can see it.';
  static String _viewers(AlbumViewers viewers) {
    if (viewers.everyone) {
      return 'everyone in the household, including people who join later';
    }
    final AlbumViewers(:names, :others) = viewers;
    final more = names.isEmpty ? '' : 'other ';
    final all = [
      ...names,
      if (others == 1) 'one ${more}person',
      if (others > 1) '$others ${more}people',
    ];
    if (all.length == 1) return all.single;
    return '${all.take(all.length - 1).join(', ')} and ${all.last}';
  }

  static const _more = ' Its owner can share it with more people later.';
  @override
  String audienceShared({required bool theirs}) =>
      'This album is shared. Photos you add join it, with their location, for '
      'everyone who can see it.${theirs ? _more : ''}';
  @override
  String audienceNamed(AlbumViewers viewers, {required bool theirs}) =>
      'This album is shared with ${_viewers(viewers)}. Photos you add join it, with their '
      'location, for everyone who can see it.${theirs ? _more : ''}';
  @override
  String get mobileData => 'Upload over mobile data for this share';
  @override
  String get mobileDataNote =>
      'Without it the upload waits for an allowed network.';
  @override
  String get preparing => 'Preparing';
  @override
  String size(int bytes) => byteSize(bytes);
  @override
  String summary(int count, String size) =>
      '${count == 1 ? '1 item' : '$count items'}, $size';
  @override
  String get add => 'Add';
  @override
  String get cancel => 'Cancel';
  @override
  String get close => 'Close';
  @override
  String get adding => 'Adding';
  @override
  String andMore(String shown, int more) => '$shown and $more more';
  @override
  String notMedia(int count, String names) => count == 1
      ? '1 item is not a photo or video and was left out: $names'
      : '$count items are not photos or videos and were left out: $names';
  @override
  String unidentified(int count, String names) => count == 1
      ? '1 item could not be identified and was left out: $names'
      : '$count items could not be identified and were left out: $names';
  @override
  String unreadable(int count, String names) => count == 1
      ? '1 item could not be read and was left out: $names'
      : '$count items could not be read and were left out: $names';
  @override
  String tooSlow(int count, String names) => count == 1
      ? '1 item took too long to open and was left out: $names'
      : '$count items took too long to open and were left out: $names';
  @override
  String overSize(int count, String names) => count == 1
      ? '1 item is over the size limit for one share and was left out: $names'
      : '$count items are over the size limit for one share and were left out: $names';
  @override
  String overCap(int count) => count == 1
      ? '1 more item is over the limit for one share and was left out.'
      : '$count more items are over the limit for one share and were left out.';
  @override
  String noSpace(int count, String names, String device) => count == 1
      ? 'Not enough space on this $device for 1 item: $names'
      : 'Not enough space on this $device for $count items: $names';
  @override
  String get preparingTitle => 'Preparing the shared items…';
  @override
  String get readingItems => 'Reading the shared items';
  @override
  String checked(int ready, int total) => '$ready of $total items checked';
  @override
  String refusal(Ineligible reason) => switch (reason) {
    Ineligible.choiceInvalid =>
      "That choice can't be used. Check it and try again.",
    Ineligible.choiceStale =>
      'This was staged for another account. Choose that account to add it.',
    Ineligible.unavailable => "Couldn't add this right now. Try again.",
    Ineligible.alreadyDecided => 'This share was already added.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged ||
    Ineligible.noAccount ||
    Ineligible.noHousehold =>
      'This account is not signed in here any more. Nothing was added.',
    _ => "This share can't be added any more.",
  };
  @override
  String get removeFailed => "Couldn't remove the copies right now. Try again.";

  @override
  String get openOrSignIn => 'Open an account or sign in first.';
  @override
  String get notTaken =>
      'Stube could not take that share. Try sharing fewer items at once.';
  @override
  String get busyWaiting =>
      'Stube Photos is busy with this account. The shared items are waiting.';
  @override
  String get busyGaveUp =>
      'Stube Photos is still busy with this account. Nothing was sent. Share the '
      'items again in a moment.';
  @override
  String get notReady =>
      'Stube Photos is not ready to add shared items. Nothing was sent.';
  @override
  String get earlierWaiting =>
      'Earlier shared items are still waiting. Add or cancel them first.';
  @override
  String get allTooSlow =>
      'The shared items took too long to open. Nothing was sent.';
  @override
  String get noneAdded =>
      'None of the shared items could be added. Nothing was sent.';
  @override
  String failed({required bool confirmed}) => confirmed
      ? 'Adding the shared items could not be completed. What was queued stays in Shared photos.'
      : 'That share could not be added. Nothing was sent.';
  @override
  String get copiesStay =>
      'Stube could not remove the copies of the shared items just now. They are removed later.';
  @override
  String get accountChanged =>
      'The account changed, so the shared items were not added.';
  @override
  String get alreadyDecided => 'That share was already decided.';
  @override
  String get notAdded => 'The shared items could not be added.';
  @override
  String notTakenFor(Ineligible reason) => switch (reason) {
    Ineligible.noAccount => 'Sign in to Stube to add shared photos.',
    Ineligible.noHousehold =>
      'Choose a household in Stube before adding shared photos.',
    Ineligible.moduleOff => 'Photos is not turned on in Stube.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged => accountChanged,
    Ineligible.shareEnded => 'The share ended before it was copied.',
    Ineligible.unavailable =>
      'Stube could not read the shared items. Nothing was added.',
    _ => notAdded,
  };
}

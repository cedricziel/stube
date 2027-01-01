import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_core/stube_core.dart' show StubeProblem;
import 'package:stube_ui/stube_ui.dart';

import '../byte_size.dart';
import 'viewer_words_de.dart';

/// Words that depend on the language of the page they appear on.
typedef ViewerText = String Function(ViewerWords says);

/// The photos the viewer moves through.
enum ViewerPlace {
  /// The Library, month by month.
  library,

  /// One album.
  album,
}

/// Why the photos of a month could not be shown.
enum MonthFault {
  /// The server asked to wait.
  busy,

  /// The month left the Library.
  gone,

  /// The phone has no connection to the server.
  offline,

  /// The server said why.
  server,
}

/// What the app itself could not do, without an answer of the server to show.
class ViewerProblem extends StubeProblem {
  const ViewerProblem._(String title, {super.detail})
    : super(type: 'urn:stube:problem:internal', title: title, status: 500);

  /// The preview did not arrive.
  static const preview = ViewerProblem._('Could not load preview');

  /// The preview cannot be decoded here.
  static const display = ViewerProblem._('Could not display preview');

  /// The photo's details did not arrive.
  static const info = ViewerProblem._('Could not load photo info');

  /// The photo a link names did not arrive.
  static const open = ViewerProblem._('Could not open this photo');

  /// The player failed.
  static const play = ViewerProblem._(
    "Can't play this video",
    detail: 'Check your connection, or open the video in your browser.',
  );
}

/// The words of the photo viewer, the photo's details and the video page.
abstract class ViewerWords {
  /// For the languages.
  const ViewerWords();

  /// The words in the language of the screen around [context].
  static ViewerWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishViewerWords(),
        StubeLanguage.german => const GermanViewerWords(),
        StubeLanguage.germanFormal => const GermanViewerWords(formal: true),
      };

  /// A photo without a date.
  String get photo;

  /// The video page, and the video for a screen reader.
  String get video;

  /// The page of a photo's clip.
  String get motionPhoto;

  /// Plays the clip.
  String get playMotion;

  /// Beside what stays shown after the server refused a read.
  String get signInToGoOn;

  /// Where the shown photo stands; without [count] the total is unknown.
  String position(int number, int? count);

  /// Said on reaching the first photo.
  String first(ViewerPlace place);

  /// Said on reaching the last photo.
  String last(ViewerPlace place);

  /// The arrow that leaves the viewer.
  String back(ViewerPlace place);

  /// Closes the viewer beside the grid.
  String get closePhoto;

  /// Moves on.
  String get next;

  /// Moves back.
  String get previous;

  /// Said once the photo is enlarged.
  String get zoomedIn;

  /// Enlarges the photo.
  String get zoomIn;

  /// Shows the whole photo again.
  String get resetZoom;

  /// The picture for a screen reader.
  String get picture;

  /// While the photo is read.
  String get loadingPhoto;

  /// While the photo of a link is read.
  String get openingPhoto;

  /// While the video is read.
  String get loadingVideo;

  /// While the original is read.
  String get loadingDetail;

  /// The original did not arrive.
  String get detailFailed;

  /// The original cannot be shown here.
  String get detailUnavailable;

  /// The photo's details.
  String get info;

  /// Closes them.
  String get closeInfo;

  /// Below a date that the file's name gave.
  String get takenFromFileName;

  /// Below the day of the file, shown when there is no capture date.
  String get takenFromFileDay;

  /// While they are read.
  String get loadingInfo;

  /// How big the file is.
  String size(int bytes);

  /// Opens the original file.
  String get openInFiles;

  /// While it opens.
  String get openingFiles;

  /// It did not open.
  String get fileFailed;

  /// Puts the photo into an album.
  String get addToAlbum;

  /// Takes it out.
  String get removeFromAlbum;

  /// Makes it the album's cover.
  String get setCover;

  /// The menu with the other actions.
  String get more;

  /// Sends a copy.
  String get sendCopy;

  /// Saves the original to this [device].
  String saveTo(String device);

  /// Starts the video.
  String get play;

  /// Pauses it.
  String get pause;

  /// Where the video stands, for a screen reader.
  String playedOf(String at, String end);

  /// Keeps the photo in the album.
  String get cancel;

  /// Agrees to take it out.
  String get remove;

  /// While it is taken out.
  String get removing;

  /// Asks before a photo or [video], with its [clip], leaves [album]. It is [others] when someone
  /// else added it; [names] says that the household's names are known, [adder] is null for
  /// someone who left.
  String removalQuestion({
    required String album,
    required bool video,
    required bool clip,
    required bool others,
    required bool names,
    required String? adder,
  });

  /// The server asked to wait before it is taken out.
  String get removeLater;

  /// It was not taken out, with the server's [title] when it answered.
  String removalFailed(String? title);

  /// The person added it themselves.
  String get addedByYou;

  /// [name] added it, or someone who left.
  String addedBy(String? name);

  /// No month with photos follows.
  String get noMorePhotos;

  /// While [month] is read.
  String loadingMonth(String month);

  /// [month] did not arrive; [title] is what the server said.
  String monthFailed(String month, MonthFault fault, String? title);

  /// While an album loads on.
  String get loadingMore;

  /// The album did not load on.
  String get moreFailed;

  /// Nothing is there, or nothing this account may see.
  String get notFound;

  /// Why; [thing] is `album`, `photo`, `video` or `clip`.
  String notFoundWhy(String thing);

  /// The action of a photo and the title of its sheet.
  String get shareLink;

  /// What a link gives, said before one is made.
  String get linkGives;

  /// A Live Photo's link shows its still alone.
  String get linkNoMotion;

  /// Over the choices of how long a link lasts.
  String get linkLasts;

  /// One of those choices.
  String linkDays(int days);

  /// The optional field.
  String get linkPassword;

  /// The page of the links made to photos, and the row that opens it.
  String get sharedLinks;

  /// That page with no link left.
  String get noSharedLinks;

  /// That page while the server does not answer.
  String get linksOffline;

  /// The "End link" button of one row, for a screen reader.
  String endLinkOf(String date);

  /// What a link's password needs, under its field.
  String get linkPasswordRule;

  /// The button that makes a link.
  String get createLink;

  /// Opens the system's share sheet with the address.
  String get sendLink;

  /// Puts the address on the clipboard.
  String get copyLink;

  /// Said once it is there.
  String get linkCopied;

  /// Shows the form again.
  String get newLink;

  /// Ends one link.
  String get endLink;

  /// Said once it has ended.
  String get linkEnded;

  /// Ending it failed.
  String get linkNotEnded;

  /// Leaves the sheet.
  String get close;

  /// The label of the address just made.
  String get link;

  /// The photo has links of this person already.
  String get linkExists;

  /// When a listed link ends, and whether it asks for a password.
  String linkExpires(String date, {required bool password});

  /// No link can be asked about or made now.
  String get linkOffline;

  /// The server said no.
  String get linkNotMade;

  /// The request got no answer.
  String get linkMayExist;

  /// Asks again.
  String get tryAgain;

  /// The app's own problem in words.
  ({String title, String? detail}) problem(ViewerProblem problem);
}

/// English.
class EnglishViewerWords extends ViewerWords {
  /// Creates the words.
  const EnglishViewerWords();

  static String _in(ViewerPlace place) => switch (place) {
    ViewerPlace.library => 'this month',
    ViewerPlace.album => 'this album',
  };

  @override
  String get shareLink => 'Share link';
  @override
  String get linkGives =>
      'People with the link see and can download a smaller copy, without '
      'location or camera data.';
  @override
  String get linkNoMotion => 'The motion is not included.';
  @override
  String get linkLasts => 'Link lasts';
  @override
  String linkDays(int days) => days == 1 ? '1 day' : '$days days';
  @override
  String get linkPassword => 'Password (optional)';
  @override
  String get linkPasswordRule => 'At least 12 characters';
  @override
  String get sharedLinks => 'Shared links';
  @override
  String get noSharedLinks => 'No shared links';
  @override
  String get linksOffline =>
      'No connection. Your links show once the server answers.';
  @override
  String endLinkOf(String date) => 'End link: photo of $date';
  @override
  String get createLink => 'Create link';
  @override
  String get sendLink => 'Send link';
  @override
  String get copyLink => 'Copy link';
  @override
  String get linkCopied => 'Link copied';
  @override
  String get newLink => 'New link';
  @override
  String get endLink => 'End link';
  @override
  String get linkEnded => 'Link ended';
  @override
  String get linkNotEnded => 'The link could not be ended.';
  @override
  String get close => 'Close';
  @override
  String get link => 'Link';
  @override
  String get linkExists =>
      'You already have a link here. Its address cannot be shown again: end it, '
      'or make a new one.';
  @override
  String linkExpires(String date, {required bool password}) =>
      'Expires $date${password ? ' · Password' : ''}';
  @override
  String get linkOffline =>
      'No connection. A link can be made once the server answers.';
  @override
  String get linkNotMade => 'The link could not be made.';
  @override
  String get linkMayExist =>
      'The link may have been made. Nobody can see its address; end it here.';
  @override
  String get tryAgain => 'Try again';

  @override
  String get photo => 'Photo';
  @override
  String get video => 'Video';
  @override
  String get motionPhoto => 'Motion photo';
  @override
  String get playMotion => 'Play motion';

  @override
  String get signInToGoOn => 'Sign in again to go on.';
  @override
  String position(int number, int? count) =>
      count == null ? 'Photo $number' : 'Photo $number of $count';
  @override
  String first(ViewerPlace place) => 'First photo in ${_in(place)}';
  @override
  String last(ViewerPlace place) => 'Last photo in ${_in(place)}';
  @override
  String back(ViewerPlace place) => switch (place) {
    ViewerPlace.library => 'Back to Library',
    ViewerPlace.album => 'Back to album contents',
  };
  @override
  String get closePhoto => 'Close photo';
  @override
  String get next => 'Next photo';
  @override
  String get previous => 'Previous photo';
  @override
  String get zoomedIn => 'Zoomed in. Reset zoom is available.';
  @override
  String get zoomIn => 'Zoom in';
  @override
  String get resetZoom => 'Reset zoom';
  @override
  String get picture => 'Photo preview';
  @override
  String get loadingPhoto => 'Loading photo';
  @override
  String get openingPhoto => 'Opening photo';
  @override
  String get loadingVideo => 'Loading video';
  @override
  String get loadingDetail => 'Loading full detail…';
  @override
  String get detailFailed => 'Couldn’t load full detail';
  @override
  String get detailUnavailable => 'Full detail isn’t available for this photo';
  @override
  String get info => 'Photo info';
  @override
  String get closeInfo => 'Close photo info';
  @override
  String get takenFromFileName => 'Taken from the file name; time zone unknown';
  @override
  String get takenFromFileDay =>
      'No capture date; this is the day the file was added or last changed';
  @override
  String get loadingInfo => 'Loading photo info';
  @override
  String size(int bytes) => byteSize(bytes);
  @override
  String get openInFiles => 'Open in Files';
  @override
  String get openingFiles => 'Opening Files…';
  @override
  String get fileFailed => 'Could not open this file.';
  @override
  String get addToAlbum => 'Add to album';
  @override
  String get removeFromAlbum => 'Remove from album';
  @override
  String get setCover => 'Set as album cover';
  @override
  String get more => 'More actions';
  @override
  String get sendCopy => 'Send copy';
  @override
  String saveTo(String device) => 'Save to $device';
  @override
  String get play => 'Play';
  @override
  String get pause => 'Pause';
  @override
  String playedOf(String at, String end) => '$at of $end';
  @override
  String get cancel => 'Cancel';
  @override
  String get remove => 'Remove';
  @override
  String get removing => 'Removing from album';

  @override
  String removalQuestion({
    required String album,
    required bool video,
    required bool clip,
    required bool others,
    required bool names,
    required String? adder,
  }) {
    final what = video ? 'video' : 'photo';
    final paired = clip ? ' and its paired clip' : '';
    final by = others && names ? ', added by ${adder ?? _left},' : '';
    return 'Remove this $what$paired$by from “$album”? '
        '${others ? 'It stays in their library.' : 'The $what stays in your library.'}';
  }

  static const _left = 'Someone who left';

  @override
  String get removeLater => 'Try again later';
  @override
  String removalFailed(String? title) =>
      title ?? 'Could not remove this photo. Try again.';
  @override
  String get addedByYou => 'Added by you';
  @override
  String addedBy(String? name) => 'Added by ${name ?? _left}';
  @override
  String get noMorePhotos => 'No more photos';
  @override
  String loadingMonth(String month) => 'Loading $month…';
  @override
  String monthFailed(String month, MonthFault fault, String? title) {
    final why = switch (fault) {
      MonthFault.busy => 'Too many requests',
      MonthFault.gone => 'Month no longer available',
      MonthFault.offline => 'Its photos need the server',
      MonthFault.server => title,
    };
    return 'Couldn’t load $month. $why.';
  }

  @override
  String get loadingMore => 'Loading more photos…';
  @override
  String get moreFailed => 'Couldn’t load more photos';
  @override
  String get notFound => 'Not found';
  @override
  String notFoundWhy(String thing) =>
      "This $thing isn't available in this household. It may have been "
      'deleted, or belong to someone else.';
  @override
  ({String title, String? detail}) problem(ViewerProblem problem) =>
      (title: problem.title, detail: problem.detail);
}

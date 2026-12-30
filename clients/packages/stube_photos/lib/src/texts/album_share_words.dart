import 'package:flutter/widgets.dart' show BuildContext;
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../album_sharing.dart' show AlbumRole;
import 'album_share_words_de.dart';

/// Words that depend on the language of the page they appear on.
typedef AlbumShareText = String Function(AlbumShareWords says);

/// The words of the page that shares an album. A `name` that is null is everyone in the household.
abstract class AlbumShareWords {
  /// For the languages.
  const AlbumShareWords();

  /// The words in the language of the screen around [context].
  static AlbumShareWords of(BuildContext context) =>
      switch (StubeTranslated.languageOf(context)) {
        StubeLanguage.english => const EnglishAlbumShareWords(),
        StubeLanguage.german => const GermanAlbumShareWords(),
        StubeLanguage.germanFormal => const GermanAlbumShareWords(formal: true),
      };

  /// The page of the album [title].
  String title(String title);

  /// Everyone in the household, as a row and as what is quoted.
  String get everyone;

  /// Who [everyone] is.
  String get everyoneMeaning;

  /// A person whose name is not known.
  String get someoneElse;

  /// What the people can do; with [adding] they can be allowed to add photos.
  String intro({required bool adding});

  /// The [role] in words.
  String role(AlbumRole role);

  /// What the [role] allows.
  String roleMeaning(AlbumRole role);

  /// The access of [name], as a title.
  String access(String? name);

  /// Above the people the album is shared with.
  String get whoSees;

  /// Above the people it can be shared with.
  String get shareWith;

  /// Shares it with a person.
  String get share;

  /// Ends the access of a person.
  String get remove;

  /// While the page is read or something is changed.
  String get updating;

  /// While the access of [name] is changed.
  String changing(String? name);

  /// A person has more access through [everyone].
  String get addsThroughEveryone;

  /// How many photos others do not see; null where the server does not say.
  String notShown(int? count);

  /// The backup of some device might fill the album.
  String get backupMayFill;

  /// The backup of this device fills the album.
  String get backupFills;

  /// While it is read whether it does.
  String get checkingBackup;

  /// It is not known whether it does.
  String get backupUnknown;

  /// Reads it again.
  String get checkBackupAgain;

  /// Asks before the access of [name] ends.
  String stopQuestion(String? name);

  /// Ends the access.
  String get stop;

  /// The person keeps the album through [everyone], and [losesAdding] to it or not.
  String keepsThroughEveryone({required bool losesAdding});

  /// People who were chosen by name keep the album.
  String get namedKeep;

  /// Nobody the share reaches keeps the album.
  String get accessEnds;

  /// The album is shared with [name], who may [add] photos.
  String canSee(String? name, {required bool add});

  /// [name] still sees the album through [everyone].
  String stillSees(String? name);

  /// [name] does not see the album any more.
  String noLongerShared(String? name);

  /// [name] has the [role] now.
  String roleSet(String? name, AlbumRole role);

  /// Somebody else ended the access of [name] first.
  String removedMeanwhile(String? name);

  /// Somebody else changed the access of [name] first.
  String changedMeanwhile(String? name);

  /// It could not be read who sees the album.
  String get notRead;

  /// The album could not be shared.
  String get notShared;

  /// The access could not be ended.
  String get notRemoved;

  /// The access of [name] could not be changed.
  String notChanged(String? name);

  /// What the server said about [problem], or [otherwise] and to try again without an answer.
  String failure(StubeProblem? problem, String otherwise);
}

/// English.
class EnglishAlbumShareWords extends AlbumShareWords {
  /// Creates the words.
  const EnglishAlbumShareWords();

  String _name(String? name) => name ?? everyone;

  @override
  String title(String title) => 'Share “$title”';
  @override
  String get everyone => 'Everyone in the household';
  @override
  String get everyoneMeaning =>
      'Also people who join later. Guests cannot see it.';
  @override
  String get someoneElse => 'Someone else';
  @override
  String intro({required bool adding}) => adding
      ? 'People you share with can look at the photos and videos. '
            'With “Can view and add” they can also add their own '
            'and take those out again.'
      : 'People you share with can look at the photos and videos. '
            'They cannot add, change or remove any.';
  @override
  String role(AlbumRole role) => role.label;
  @override
  String roleMeaning(AlbumRole role) => switch (role) {
    AlbumRole.view => 'Look at and save the photos.',
    AlbumRole.add => 'Also add their own photos and take them out.',
  };
  @override
  String access(String? name) => 'Access for ${_name(name)}';
  @override
  String get whoSees => 'Who can see it';
  @override
  String get shareWith => 'Share with';
  @override
  String get share => 'Share';
  @override
  String get remove => 'Remove';
  @override
  String get updating => 'Updating who can see it';
  @override
  String changing(String? name) => 'Changing access for ${_name(name)}';
  @override
  String get addsThroughEveryone => 'Can view and add through “$everyone”';
  @override
  String notShown(int? count) => switch (count) {
    // The server leaves the count out for a library too large to count.
    null =>
      'Others only see photos you can edit and have not hidden, so they may '
          'not see all of them.',
    0 => 'Others see every photo in this album.',
    1 =>
      '1 photo is not shown to others. They only see photos you can edit and '
          'have not hidden.',
    _ =>
      '$count photos are not shown to others. They only see photos you can '
          'edit and have not hidden.',
  };

  @override
  String get backupMayFill =>
      'If a phone or tablet’s backup fills this album, new photos and '
      'videos are added and shared too, with their location.';
  @override
  String get backupFills =>
      'Backup adds new photos and videos from your phone or tablet’s '
      'album to this album. Everyone it is shared with sees them, '
      'with the location they carry.';
  @override
  String get checkingBackup =>
      'Checking whether backup adds photos and videos to this album…';
  @override
  String get backupUnknown =>
      'Could not check whether backup adds photos and videos to this album. '
      'Check again before sharing with anyone new.';
  @override
  String get checkBackupAgain => 'Retry backup check';

  @override
  String stopQuestion(String? name) => name == null
      ? 'Stop sharing with everyone in the household?'
      : 'Stop sharing with $name?';
  @override
  String get stop => 'Stop sharing';
  @override
  String keepsThroughEveryone({required bool losesAdding}) =>
      'They can still see the album through “$everyone”.'
      '${losesAdding ? ' They can no longer add to it.' : ''}';
  @override
  String get namedKeep =>
      'People you chose by name keep the album. The others lose it, '
      'and what they added is no longer shown. Copies they saved stay '
      'with them.';
  @override
  String get accessEnds =>
      'They lose the album, and the others no longer see what they '
      'added. Copies they saved stay with them.';

  @override
  String canSee(String? name, {required bool add}) => add
      ? '${_name(name)} can see this album and add to it now.'
      : '${_name(name)} can see this album now.';
  @override
  String stillSees(String? name) =>
      '${_name(name)} can still see this album through “$everyone”.';
  @override
  String noLongerShared(String? name) =>
      'The album is no longer shared with ${_name(name)}.';
  @override
  String roleSet(String? name, AlbumRole role) =>
      '${_name(name)} is set to “${this.role(role)}”.';
  @override
  String removedMeanwhile(String? name) =>
      'Access for ${_name(name)} was removed meanwhile, so it was not changed.';
  @override
  String changedMeanwhile(String? name) =>
      'Access for ${_name(name)} was changed meanwhile. Check it and choose again.';
  @override
  String get notRead => 'Could not read who can see this album.';
  @override
  String get notShared => 'Could not share the album.';
  @override
  String get notRemoved => 'Could not remove access.';
  @override
  String notChanged(String? name) =>
      'The access for ${_name(name)} could not be changed.';
  @override
  String failure(StubeProblem? problem, String otherwise) =>
      problem?.title ?? '$otherwise Try again.';
}

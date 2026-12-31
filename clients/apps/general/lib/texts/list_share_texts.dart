/// The words for sharing a task list with chosen people, in one language.
abstract class ListShareTexts {
  /// For the languages.
  const ListShareTexts();

  /// The button and menu entry that open the page.
  String get share;

  /// The title of the page.
  String title(String list);

  /// What the two kinds of access mean, and what stays with the owner.
  String get intro;

  /// The heading over the people who have it.
  String get whoSees;

  /// Nobody has it yet.
  String get nobody;

  /// The heading over the people who can still get it.
  String get shareWith;

  /// Everybody in the household.
  String get everyone;

  /// What that means.
  String get everyoneMeaning;

  /// Somebody whose name is not known.
  String get someone;

  /// The access to look at tasks, or to change them.
  String role({required bool change});

  /// Takes the access away again.
  String get stop;

  /// The question before [who], or everyone, gets the list or more access to it.
  String gains(
    String? who,
    String list,
    int? tasks, {
    required bool change,
    required bool raised,
  });

  /// Gives it.
  String get give;

  /// The question before [who], or everyone, loses the list.
  String loses(String? who);

  /// Said instead when they keep it through the household, maybe with less access.
  String keeps(String who, {required bool losesChanging});

  /// Said after everyone, when people were also chosen by name.
  String get namedKeep;

  /// It was shared.
  String shared(String? who);

  /// It was taken away.
  String stopped(String? who);

  /// Nothing could be read.
  String get notRead;

  /// The server did not do it, or did not say so.
  String get notChanged;

  /// Somebody else was faster.
  String get changedMeanwhile;

  /// The heading of lists that chosen people see.
  String get someLists;

  /// Names, and how many [others] there are besides them.
  String people(List<String> names, int others);

  /// Who sees a list of the person's own: [people], or everyone.
  String sharedWith(String? people);

  /// Who shares the open list with the person, and what they can do.
  String sharedBy(String? owner, {required bool change, required bool all});

  /// [people], or everyone, gain sight of a task.
  String moveShows(String? people);

  /// Everyone else loses sight of it.
  String get moveHidesForOthers;

  /// Others lose the list when it is deleted.
  String get deleteForOthers;

  /// The button and menu entry that end the person's own share.
  String get leave;

  /// The question before that.
  String leaveQuestion(String list);

  /// What it means: the household may [keep] the list for the person, and an [ownerless] one
  /// has nobody who could share it again.
  String leaveEffect(
    String? owner, {
    required bool keep,
    required bool ownerless,
  });

  /// It was left.
  String left(String list);

  /// Says that the owner of the open list has left, whether the person can [change] its tasks,
  /// and whether they can [take] it over.
  String ownerLeft({required bool change, required bool take});

  /// The button and menu entry that make the person the owner.
  String get takeOver;

  /// The question before that.
  String takeOverQuestion(String list);

  /// What it means, for somebody who can already [change] the tasks or not.
  String takeOverEffect({required bool change});

  /// It is theirs.
  String tookOver(String list);

  /// Somebody else was faster.
  String get hasOwner;

  /// The person lost the right to do that.
  String get notAllowed;

  /// The weekly task was given to somebody who cannot change the list.
  String get cannotDoTask;
}

/// English.
class EnglishListShareTexts extends ListShareTexts {
  /// Creates the texts.
  const EnglishListShareTexts();

  @override
  String get share => 'Share';
  @override
  String title(String list) => 'Share “$list”';
  @override
  String get intro =>
      '“Can see” is for looking at the tasks. “Can change” is also for adding, changing and deleting them. Only you can share, rename or delete the list.';
  @override
  String get whoSees => 'Shared with';
  @override
  String get nobody => 'Nobody yet';
  @override
  String get shareWith => 'Share with';
  @override
  String get everyone => 'Everyone in the household';
  @override
  String get everyoneMeaning => 'Also people who join later. Not guests.';
  @override
  String get someone => 'Someone';
  @override
  String role({required bool change}) => change ? 'Can change' : 'Can see';
  @override
  String get stop => 'Stop sharing';
  @override
  String gains(
    String? who,
    String list,
    int? tasks, {
    required bool change,
    required bool raised,
  }) {
    final subject = who ?? 'Everyone in your household except guests';
    final can = raised
        ? 'will be able to change'
        : change
        ? 'will see and can change'
        : 'will see';
    final later = who == null ? ' That includes people who join later.' : '';
    if (tasks == 0) {
      return '“$list” has no tasks yet. $subject $can what is added.$later';
    }
    final all = switch (tasks) {
      null => 'all tasks',
      1 => 'the 1 task',
      final n => 'all $n tasks',
    };
    return '$subject $can $all in “$list”.$later';
  }

  @override
  String get give => 'Give access';
  @override
  String loses(String? who) =>
      '${who ?? 'They'} no longer ${who == null ? 'see' : 'sees'} the list. Copies on phones go away at the next refresh.';
  @override
  String keeps(String who, {required bool losesChanging}) =>
      '$who can still see the list through “$everyone”.${losesChanging ? ' They can no longer change it.' : ''}';
  @override
  String get namedKeep => 'People you chose by name keep the list.';
  @override
  String shared(String? who) =>
      'Shared with ${who ?? 'everyone in the household'}.';
  @override
  String stopped(String? who) =>
      'No longer shared with ${who ?? 'everyone in the household'}.';
  @override
  String get notRead => 'Could not load who sees this list.';
  @override
  String get notChanged => 'The server did not confirm this. Check the list.';
  @override
  String get changedMeanwhile =>
      'This was changed meanwhile. Check it and choose again.';
  @override
  String get someLists => 'Shared with some people';
  @override
  String people(List<String> names, int others) {
    final all = [
      ...names,
      if (others > 0) '$others other ${others == 1 ? 'person' : 'people'}',
    ];
    if (all.length < 2) return all.firstOrNull ?? 'other people';
    return '${all.take(all.length - 1).join(', ')} and ${all.last}';
  }

  @override
  String sharedWith(String? people) =>
      'Shared with ${people ?? 'everyone in this household except guests'}.';
  @override
  String sharedBy(String? owner, {required bool change, required bool all}) =>
      '${owner ?? 'Someone else'} shares this list with ${all ? 'everyone in this household except guests' : 'you'}. ${change ? 'You can change the tasks.' : 'You can only look at it.'}';
  @override
  String moveShows(String? people) =>
      '${people == null ? 'Everyone in this household except guests' : '${people[0].toUpperCase()}${people.substring(1)}'} will see it.';
  @override
  String get moveHidesForOthers => 'It disappears for everyone else.';
  @override
  String get deleteForOthers =>
      'The others no longer see it. After you restore it, only you see it.';
  @override
  String get leave => 'Leave list';
  @override
  String leaveQuestion(String list) => 'Leave “$list”?';
  @override
  String leaveEffect(
    String? owner, {
    required bool keep,
    required bool ownerless,
  }) => keep
      ? 'This ends only the share with your name. You still see the list, because the whole household has it, but you may no longer be able to change it.'
      : 'You no longer see the list and its tasks, also on your phones. ${ownerless ? 'It has no owner now who could share it with you again.' : 'Only ${owner ?? 'its owner'} can share it with you again.'}';
  @override
  String left(String list) => 'Left the list “$list”.';
  @override
  String get notAllowed =>
      'You cannot do this any more, so nothing was changed.';
  @override
  String ownerLeft({required bool change, required bool take}) =>
      'Its owner has left. ${change ? 'You can change the tasks' : 'You can only look at it'}${take ? ', or take it over' : ''}.';
  @override
  String get takeOver => 'Take over list';
  @override
  String takeOverQuestion(String list) => 'Take over “$list”?';
  @override
  String takeOverEffect({required bool change}) =>
      'Its owner has left. You become its owner, so you can ${change ? '' : 'change its tasks, and '}share, rename and delete it. Nobody else gets or loses access.';
  @override
  String tookOver(String list) => 'The list “$list” is yours now.';
  @override
  String get hasOwner => 'This list has an owner now.';
  @override
  String get cannotDoTask =>
      'This person cannot change this list. Choose someone who can.';
}

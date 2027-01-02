/// The words of the tasks in Hub in one language.
abstract class TasksTexts {
  /// For the languages.
  const TasksTexts();

  /// The person may not use tasks.
  String get unavailable;

  /// What to do then.
  String get unavailableMeaning;

  /// The button that asks the server again then.
  String get tryAgain;

  /// While the page loads.
  String get loading;

  /// Said by the bar while something is sent or read.
  String get updating;

  /// Nothing could be read.
  String get notRefreshed;

  /// The rows shown were read earlier.
  String get stale;

  /// The button that reads again.
  String get refresh;

  /// The button that sends an unconfirmed change again.
  String get retry;

  /// The button that leaves a form or question.
  String get cancel;

  /// The button that saves a form.
  String get save;

  /// The button that deletes a task.
  String get delete;

  /// The list was deleted elsewhere.
  String get listGone;

  /// The list to change was deleted before.
  String get listAlreadyGone;

  /// The task to change was deleted before.
  String get taskGone;

  /// What a move needs is gone.
  String get taskOrListGone;

  /// Another list was asked for with a change unconfirmed.
  String get retryFirst;

  /// It is too late to send a change again.
  String get retryExpired;

  /// The server did not answer.
  String get unconfirmed;

  /// A list with tasks cannot be deleted.
  String get listNotEmpty;

  /// The server refused what was typed.
  String get checkDetails;

  /// The server refused a name and said why, in English.
  String nameRefused(String reason);

  /// The person has as many lists as they can have.
  String get tooManyLists;

  /// Someone else changed the task, which is described as [now].
  String taskChanged(String now);

  /// Someone else changed the list.
  String listRenamed(String name);

  /// The list has other rows than the change expected.
  String get listChanged;

  /// A task in a sentence.
  String describeTask(String name, {required bool done});

  /// A weekly task in a sentence, with the person unless only one sees it.
  String describeWeekly(String name, String? who, String date);

  /// Nobody does the task.
  String get unassigned;

  /// Instead of the person until one is chosen.
  String get assignedTo;

  /// Something is missing in the form: a date for a [weekly] task, and [who] does it.
  String enterTask({required bool weekly, required bool who});

  /// The name of a list is missing or too long.
  String get enterListName;

  /// The button that completes a task, or opens a [done] one again.
  String check({required bool done});

  /// The button that completes a weekly task, or a task of nobody.
  String complete({required bool takeOver});

  /// The box before the task [name], for a screen reader.
  String completeNamed(String name, {required bool takeOver});

  /// What completing a task of nobody means.
  String get takes;

  /// Why one of several ticks was not made.
  String tickRefused(String name, String why);

  /// Nobody knows whether a tick was made, and [waiting] more are not sent before it is.
  String tickLost(String name, int waiting);

  /// The button to the form of a list.
  String editList({required bool renameOnly});

  /// The menu of a task or list, for a screen reader.
  String actionsFor(String name);

  /// The way to the form of a task, for a screen reader with its [name].
  String edit([String? name]);

  /// The way to the choice of another list, and its title.
  String get moveTo;

  /// The button that deletes a list.
  String get deleteList;

  /// A task was deleted.
  String deletedTask(String name);

  /// The button that brings it back.
  String get undoDelete;

  /// The form has changes that a move would lose.
  String get saveBeforeMove;

  /// Only the person sees a list.
  String get onlyYou;

  /// The household sees a list.
  String get household;

  /// The heading of the lists that the household sees.
  String get sharedLists;

  /// The question before a move that changes who sees the task.
  String moveQuestion(String name, String list);

  /// The button that moves it.
  String moveConfirm(String list);

  /// Others lose sight of it.
  String get moveHides;

  /// Others gain sight of it.
  String get moveShows;

  /// Others also get what the phone added to it.
  String get moveNotes;

  /// Why a task cannot be ticked off here, or reopened when it is done.
  String onPhone({required bool done});

  /// Why the name and date of a task cannot change here.
  String get editOnPhone;

  /// The person has to do it then.
  String get becomesYours;

  /// It was moved.
  String moved(String name, String list);

  /// No completed task was left.
  String get nothingToClear;

  /// [n] completed tasks were deleted.
  String cleared(int n);

  /// The button that brings them back.
  String get undoClear;

  /// They cannot come back any more.
  String get undoGone;

  /// The question before a list of the person goes.
  String deleteListQuestion(String name);

  /// What goes with it.
  String deleteListEffect(int tasks);

  /// How many tasks a list has.
  String count(int tasks);

  /// The way to the lists that can be restored, and its title.
  String get deletedLists;

  /// How many tasks such a list has, and until when it can be restored.
  String restorable(int tasks, String until);

  /// The button that restores one, for a screen reader with its [name].
  String restore([String? name]);

  /// It cannot be restored any more.
  String notRestorable(String name);

  /// It was restored.
  String restored(String name);

  /// The way to what was deleted from the open list, and its title.
  String get recentlyDeleted;

  /// What to call [n] tasks that were cleared together.
  String completedTasks(int n);

  /// The first [names] of [count] tasks that were cleared together, and until
  /// when they can be restored. A single task has no names here.
  String recentUntil(List<String> names, int count, String until);

  /// No task was deleted from the list lately.
  String get nothingDeleted;

  /// A task or cleared tasks came back.
  String recentRestored(String name);

  /// The deleted tasks could not be read.
  String get recentNotLoaded;

  /// Shows how a phone gets the lists.
  String get connectPhone;

  /// The server cannot do that.
  String get connectUnknown;

  /// The server cannot say what was deleted.
  String get recentUnknown;

  /// A list was deleted.
  String listDeleted(String name, {required bool restorable});

  /// Several tasks could not be added.
  String get nothingAdded;

  /// Who sees and edits the open list.
  String audience({required bool onlyYou});

  /// The heading over who sees a new list.
  String get whoSeesIt;

  /// Everybody in the household sees it.
  String get everyone;

  /// What that means.
  String get everyoneMeaning;

  /// The label of a task's name.
  String get name;

  /// The label of a list's name.
  String get listNameLabel;

  /// The button that chooses the day a weekly task is due, [first] or next.
  String dueDate(String? date, {required bool first});

  /// The button to the form of a new list.
  String get newList;

  /// The button that makes it.
  String get create;

  /// The label of the field for a task, or for [many].
  String task({required bool many});

  /// Makes the task a weekly one.
  String get repeatWeekly;

  /// The button that adds the task, or several [tasks].
  String add([int? tasks]);

  /// More tasks than can be added at once.
  String tooManyTasks(int tasks);

  /// The task on [line] is too long.
  String taskTooLong(int line, String start);

  /// The heading of the completed tasks.
  String get completed;

  /// The button that deletes them.
  String get clearCompleted;

  /// What a list is called: the [private] one and the [first] lists, `shopping`
  /// and `chores`, have their names from the server.
  String listName(String name, {required bool private, String? first});

  /// A day given as `2026-12-31`.
  String day(String date);

  /// That a task comes back every week, beside who does it and when.
  String get weekly;

  /// When a task is due: on [date], which is past.
  String overdue(String date);

  /// When a task is due: this day.
  String get today;

  /// When a task is due: the next day.
  String get tomorrow;
}

/// English.
class EnglishTasksTexts extends TasksTexts {
  /// Creates the texts.
  const EnglishTasksTexts();

  @override
  String get unavailable => 'Tasks unavailable';
  @override
  String get unavailableMeaning =>
      'Check your household access or sign in again.';
  @override
  String get tryAgain => 'Try again';
  @override
  String get loading => 'Loading tasks…';
  @override
  String get updating => 'Updating tasks';
  @override
  String get notRefreshed => 'Could not refresh tasks.';
  @override
  String get stale => 'Could not refresh. These tasks may be out of date.';
  @override
  String get refresh => 'Refresh';
  @override
  String get retry => 'Retry';
  @override
  String get cancel => 'Cancel';
  @override
  String get save => 'Save';
  @override
  String get delete => 'Delete';
  @override
  String get listGone => 'That list was removed.';
  @override
  String get listAlreadyGone => 'That list was already removed.';
  @override
  String get taskGone => 'That task was already removed.';
  @override
  String get taskOrListGone => 'That task or list was removed.';
  @override
  String get retryFirst => 'Retry the unconfirmed change first.';
  @override
  String get retryExpired =>
      'Retry expired. Check the list before trying again.';
  @override
  String get unconfirmed => 'Change unconfirmed.';
  @override
  String get listNotEmpty =>
      'This list still has tasks. Delete or clear them, then try again.';
  @override
  String get checkDetails => 'Check the details and try again.';
  @override
  String nameRefused(String reason) => reason;
  @override
  String get tooManyLists =>
      'You have 20 lists of your own, which is the most that one person can have. A deleted one counts for 30 days.';
  @override
  String taskChanged(String now) =>
      'Someone else changed this task. It is now $now.';
  @override
  String listRenamed(String name) =>
      'Someone else changed this list. It is now “$name”.';
  @override
  String get listChanged => 'The list changed. Check it again.';
  @override
  String describeTask(String name, {required bool done}) =>
      '“$name”${done ? ', completed' : ''}';
  @override
  String describeWeekly(String name, String? who, String date) =>
      '“$name”, ${who == null ? '' : '$who, '}${day(date)}';
  @override
  String get unassigned => 'Unassigned';
  @override
  String get assignedTo => 'Assigned to';
  @override
  String enterTask({required bool weekly, required bool who}) => !weekly
      ? 'Enter a task.'
      : who
      ? 'Enter a task, date and assignee.'
      : 'Enter a task and date.';
  @override
  String get enterListName => 'Enter a list name of 1–80 characters.';
  @override
  String check({required bool done}) => done ? 'Undo' : 'Done';
  @override
  String complete({required bool takeOver}) =>
      takeOver ? 'Complete and take over' : 'Complete';
  @override
  String completeNamed(String name, {required bool takeOver}) =>
      '${complete(takeOver: takeOver)} $name';
  @override
  String get takes => 'Whoever completes it takes it over.';
  @override
  String tickRefused(String name, String why) => '“$name”: $why';
  @override
  String tickLost(String name, int waiting) => [
    'Couldn’t confirm the change to “$name”.',
    if (waiting == 1) '1 more change waits.',
    if (waiting > 1) '$waiting more changes wait.',
  ].join(' ');
  @override
  String editList({required bool renameOnly}) =>
      renameOnly ? 'Rename' : 'Edit list';
  @override
  String actionsFor(String name) => 'Actions for $name';
  @override
  String edit([String? name]) => name == null ? 'Edit' : 'Edit $name';
  @override
  String get moveTo => 'Move to …';
  @override
  String get deleteList => 'Delete list';
  @override
  String deletedTask(String name) => 'Deleted “$name”.';
  @override
  String get undoDelete => 'Undo delete';
  @override
  String get saveBeforeMove => 'Save your changes before you move it.';
  @override
  String get onlyYou => 'Only you';
  @override
  String get household => 'Household';
  @override
  String get sharedLists => 'Shared with the household';
  @override
  String moveQuestion(String name, String list) => 'Move “$name” to $list?';
  @override
  String moveConfirm(String list) => 'Move to $list';
  @override
  String get moveHides => 'Only you will see it. It disappears for the others.';
  @override
  String get moveShows =>
      'Everyone in this household except guests will see and can change it.';
  @override
  String get moveNotes =>
      'What you added on your phone, such as notes, goes with it.';
  @override
  String get editOnPhone =>
      'Change its name and date in your reminders or calendar app.';
  @override
  String onPhone({required bool done}) => done
      ? 'Reopen it in your reminders or calendar app.'
      : 'Tick it off in your reminders or calendar app.';
  @override
  String get becomesYours => 'It becomes your task.';
  @override
  String moved(String name, String list) => 'Moved “$name” to $list.';
  @override
  String get nothingToClear => 'There was nothing left to clear.';
  @override
  String cleared(int n) => 'Cleared $n completed ${n == 1 ? 'task' : 'tasks'}.';
  @override
  String get undoClear => 'Undo clear';
  @override
  String get undoGone => 'Undo is no longer possible.';
  @override
  String deleteListQuestion(String name) => 'Delete “$name”?';
  @override
  String deleteListEffect(int tasks) =>
      '${tasks == 0 ? 'This deletes the list. It has no tasks.' : 'This deletes the list with its ${count(tasks)}.'} You can restore it for 30 days under Deleted lists.';
  @override
  String count(int tasks) => tasks == 1 ? '1 task' : '$tasks tasks';
  @override
  String get deletedLists => 'Deleted lists';
  @override
  String restorable(int tasks, String until) => '${count(tasks)}, until $until';
  @override
  String restore([String? name]) => name == null ? 'Restore' : 'Restore $name';
  @override
  String notRestorable(String name) => '“$name” cannot be restored any more.';
  @override
  String restored(String name) => 'Restored the list “$name”.';
  @override
  String get recentlyDeleted => 'Recently deleted';
  @override
  String completedTasks(int n) => '$n completed tasks';
  @override
  String recentUntil(List<String> names, int count, String until) =>
      names.isEmpty
      ? 'Can be restored until $until'
      : '${names.join(', ')}${count > names.length ? ' and ${count - names.length} more' : ''}, until $until';
  @override
  String get nothingDeleted =>
      'Nothing was deleted from this list in the last 30 days.';
  @override
  String recentRestored(String name) => 'Restored “$name”.';
  @override
  String get recentNotLoaded => 'Could not load the deleted tasks. Try again.';
  @override
  String get connectPhone => 'Connect a phone';
  @override
  String get connectUnknown =>
      'This server needs an update to connect a phone to your tasks.';
  @override
  String get recentUnknown =>
      'This server needs an update to show deleted tasks.';
  @override
  String listDeleted(String name, {required bool restorable}) =>
      'Deleted the list “$name”.${restorable ? ' You can restore it under Deleted lists.' : ''}';
  @override
  String get nothingAdded =>
      'Nothing was added. The list was removed, or this server needs an update.';
  @override
  String audience({required bool onlyYou}) => onlyYou
      ? 'Only you can see and edit the tasks in this list.'
      : 'Everyone in this household except guests can see and edit this list.';
  @override
  String get whoSeesIt => 'Who sees it';
  @override
  String get everyone => 'Everyone in your household';
  @override
  String get everyoneMeaning =>
      'Except guests. They can also change the tasks and the list.';
  @override
  String get name => 'Name';
  @override
  String get listNameLabel => 'List name';
  @override
  String dueDate(String? date, {required bool first}) => date == null
      ? (first ? 'Choose first due date' : 'Choose due date')
      : '${first ? 'First due date' : 'Due date'}: $date';
  @override
  String get newList => 'New list';
  @override
  String get create => 'Create';
  @override
  String task({required bool many}) =>
      many ? 'Tasks, one on each line' : 'Task';
  @override
  String get repeatWeekly => 'Repeat weekly';
  @override
  String add([int? tasks]) => tasks == null ? 'Add' : 'Add ${count(tasks)}';
  @override
  String tooManyTasks(int tasks) =>
      'Add at most 100 tasks at once. These are $tasks.';
  @override
  String taskTooLong(int line, String start) =>
      'Task $line has more than 200 characters: “$start…”';
  @override
  String get completed => 'Completed';
  @override
  String get clearCompleted => 'Clear completed';
  @override
  String listName(String name, {required bool private, String? first}) => name;
  @override
  String day(String date) => date;
  @override
  String get weekly => 'Weekly';
  @override
  String overdue(String date) => 'Overdue · $date';
  @override
  String get today => 'Today';
  @override
  String get tomorrow => 'Tomorrow';
}

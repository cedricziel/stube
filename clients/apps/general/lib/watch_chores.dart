import 'package:stube_core/stube_core.dart';

/// Both Tasks and Today use the signed-in member and the phone's calendar date.
bool isDueAssignment(WeeklyChore chore, String accountId, String today) =>
    chore.assignee == accountId && chore.dueOn.compareTo(today) <= 0;

/// Whether the Watch may complete it. Only the program that wrote them goes on with some weeks.
bool canComplete(WeeklyChore chore, String accountId, String today) =>
    chore.repeatsOnPhone != true && isDueAssignment(chore, accountId, today);

/// Read every page of the authorized shared lists before publishing a count.
/// When [completing], a row that names its list gets a button, and one that cannot says why.
Future<List<Map<String, Object>>> assignedChores(
  TasksApi tasks,
  Iterable<String> sharedListIds,
  String accountId,
  String today, {
  bool completing = false,
}) async {
  final found = await Future.wait([
    for (final id in sharedListIds)
      tasks
          .listChoresAll(listId: id)
          .where((chore) => isDueAssignment(chore, accountId, today))
          .map(
            (chore) => <String, Object>{
              'id': chore.id,
              'title': chore.title,
              'due_on': chore.dueOn,
              if (!completing || canComplete(chore, accountId, today))
                'list': id,
              if (completing && chore.repeatsOnPhone == true)
                'repeats_on_phone': true,
            },
          )
          .toList(),
  ], eagerError: true);
  return found.expand((rows) => rows).toList()..sort(
    (a, b) => (a['due_on']! as String).compareTo(b['due_on']! as String),
  );
}

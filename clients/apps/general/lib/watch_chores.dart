import 'package:stube_core/stube_core.dart';

/// Both Tasks and Today use the signed-in member and the phone's calendar date.
bool isDueAssignment(WeeklyChore chore, String accountId, String today) =>
    chore.assignee == accountId && chore.dueOn.compareTo(today) <= 0;

/// Whether the Watch may complete it. Only the phone goes on with some weeks.
bool canComplete(WeeklyChore chore, String accountId, String today) =>
    chore.repeatsOnPhone != true && isDueAssignment(chore, accountId, today);

/// Read every page of the authorized shared lists before publishing a count.
/// A row that names its list gets a button when [completing].
Future<List<Map<String, String>>> assignedChores(
  TasksApi tasks,
  Iterable<String> sharedListIds,
  String accountId,
  String today, {
  bool completing = false,
}) async {
  final rows = <Map<String, String>>[];
  for (final id in sharedListIds) {
    await for (final chore in tasks.listChoresAll(listId: id)) {
      if (isDueAssignment(chore, accountId, today)) {
        rows.add({
          'id': chore.id,
          'title': chore.title,
          'due_on': chore.dueOn,
          if (!completing || canComplete(chore, accountId, today)) 'list': id,
        });
      }
    }
  }
  return rows..sort((a, b) => a['due_on']!.compareTo(b['due_on']!));
}

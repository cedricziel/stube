import 'package:stube_core/stube_core.dart';

/// Both Tasks and Today use the signed-in member and the phone's calendar date.
bool isDueAssignment(WeeklyChore chore, String accountId, String today) =>
    chore.assignee == accountId && chore.dueOn.compareTo(today) <= 0;

/// Read every page of the authorized shared lists before publishing a count.
Future<List<Map<String, String>>> assignedChores(
  TasksApi tasks,
  Iterable<String> sharedListIds,
  String accountId,
  String today,
) async {
  final rows = <Map<String, String>>[];
  for (final id in sharedListIds) {
    await for (final chore in tasks.listChoresAll(listId: id)) {
      if (isDueAssignment(chore, accountId, today)) {
        rows.add({
          'id': chore.id,
          'title': chore.title,
          'due_on': chore.dueOn,
          'list': id,
        });
      }
    }
  }
  return rows..sort((a, b) => a['due_on']!.compareTo(b['due_on']!));
}

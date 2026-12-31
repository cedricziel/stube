import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;

import 'watch_chores.dart';

/// The phone supplies the local day and IANA zone. Calendar expands series and
/// applies the member's visibility settings before paging.
Future<Map<String, Object>> watchToday(
  StubeClient api,
  String accountId,
  Map<Object?, Object?> args, {
  required bool tasksEnabled,
  required bool calendarEnabled,
}) async {
  final date = args['from']! as String;
  final zone = args['zone']! as String;
  final now = DateTime.parse(args['now']! as String);
  final result = <String, Object>{
    'selected': 'today',
    'lists': <Object>[],
    'items': <Object>[],
    'zone': zone,
    'today': date,
    'calendarAvailable': false,
  };

  Future<void> section(Future<void> Function() load) async {
    try {
      await load();
    } on StubeProblem catch (e) {
      if (e.status == 401 || e.status == 410) rethrow;
    } on Exception {
      // A failed section remains unavailable, never an authorized empty read.
    }
  }

  await Future.wait([
    if (tasksEnabled && accountId.isNotEmpty)
      section(() async {
        final tasks = TasksApi(api);
        final lists = await tasks
            .listTaskListsAll()
            .where((row) => row.kind == 'shared')
            .map((row) => row.id)
            .toList();
        result['chores'] = await assignedChores(tasks, lists, accountId, date);
      }),
    if (calendarEnabled)
      section(() async {
        String? cursor;
        do {
          final page = await CalendarApi(api).listCalendarOccurrences(
            from: date,
            to: args['to']! as String,
            timeZone: zone,
            shown: true,
            cursor: cursor,
          );
          if (page.incomplete) return;
          for (final event in page.items) {
            if (event.cancelled == true) continue;
            if (event.tooOften && !event.allDay) return;
            if (event.allDay || !event.start.startsWith('${date}T')) {
              continue;
            }
            if (DateTime.parse(event.start).isBefore(now)) continue;
            result['event'] = {'title': event.title, 'start': event.start};
            result['calendarAvailable'] = true;
            return;
          }
          cursor = page.nextCursor;
        } while (cursor != null);
        result['calendarAvailable'] = true;
      }),
  ], eagerError: true);
  return result;
}

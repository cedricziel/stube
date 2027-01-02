import 'package:stube_api/stube_api.dart';

/// An appointment or birthday of today that is not over.
final class TodayEvent {
  /// Creates the appointment [id]. Without [starts] and [until] it takes all of the day.
  const TodayEvent({
    required this.id,
    required this.day,
    this.title,
    this.place,
    this.birthday = false,
    this.starts,
    this.until,
  });

  /// The event's global id, or for a [birthday] the contact's id.
  final String id;

  /// Today as the server was asked for it, such as `2026-12-31`.
  final String day;

  /// What it is called, or null when it has no title.
  final String? title;

  /// Where it is, when that is known.
  final String? place;

  /// Whether it is somebody's birthday.
  final bool birthday;

  /// When it starts today, by the clock of the zone that was asked for.
  final DateTime? starts;

  /// When it ends today, by that clock, if it started on an earlier day.
  final DateTime? until;
}

/// A task that is due today or was due before.
final class TodayTask {
  /// Creates the task [id].
  const TodayTask({
    required this.id,
    required this.listId,
    required this.title,
    required this.dueOn,
    required this.overdue,
    required this.assigned,
  });

  /// The task's id within Tasks.
  final String id;

  /// The id within Tasks of the list it is on.
  final String listId;

  /// What is to be done.
  final String title;

  /// The day it is or was due.
  final DateTime dueOn;

  /// Whether that day is over.
  final bool overdue;

  /// Whether it was given to the person who asked, and not to nobody.
  final bool assigned;
}

String _day(DateTime at) =>
    '${at.year.toString().padLeft(4, '0')}-'
    '${at.month.toString().padLeft(2, '0')}-'
    '${at.day.toString().padLeft(2, '0')}';

/// What the calendars this person shows still have for today: whole days and birthdays first,
/// then by start. [day] is today in [timeZone], an IANA name, and the times are by its clock.
/// Dart's own clock may still be in the zone the app started in. Empty when the
/// server left something out, because nobody can rely on a day with holes.
Future<List<TodayEvent>> todaysEvents(
  StubeClient api, {
  required DateTime now,
  required DateTime day,
  required String timeZone,
}) async {
  final calendar = CalendarApi(api);
  final today = _day(day);
  final tomorrow = _day(DateTime(day.year, day.month, day.day + 1));
  final found = <CalendarOccurrence>[];
  final cursors = <String>{};
  String? cursor;
  do {
    final page = await calendar.listCalendarOccurrences(
      from: today,
      to: tomorrow,
      timeZone: timeZone,
      shown: true,
      cursor: cursor,
      limit: 200,
    );
    if (page.incomplete) return const [];
    found.addAll(page.items);
    cursor = page.nextCursor;
    if (cursor != null && !cursors.add(cursor)) {
      throw StateError('The server repeats a page.');
    }
  } while (cursor != null);

  final left = [
    for (final event in found)
      if (event.cancelled != true &&
          // Only its first day is named, which can be long ago.
          !event.tooOften &&
          (event.allDay || DateTime.parse(event.end).isAfter(now)))
        event,
  ];
  return [
    for (final event in left.where((event) => event.allDay))
      _event(event, today),
    for (final event in left.where((event) => !event.allDay))
      _event(event, today),
  ];
}

TodayEvent _event(CalendarOccurrence event, String today) {
  final started = event.start.substring(0, 10).compareTo(today) < 0;
  final wholeDay =
      event.allDay ||
      started && event.end.substring(0, 10).compareTo(today) > 0;
  return TodayEvent(
    id: event.id,
    day: today,
    title: event.title.isEmpty ? null : event.title,
    place: event.place,
    birthday: event.birthday != null,
    starts: wholeDay || started ? null : _clock(event.start),
    until: wholeDay || !started ? null : _clock(event.end),
  );
}

/// The time as written, without its offset: that is what a clock in the asked zone shows.
DateTime _clock(String time) => DateTime.parse(time.substring(0, 19));

/// The tasks that are due by [day], which is today: those of [accountId], then those that nobody was given,
/// which nobody else would be told about. Each keeps the server's order. A server that does
/// not know the question answers with a problem, which is thrown.
Future<List<TodayTask>> todaysTasks(
  StubeClient api, {
  required String accountId,
  required DateTime day,
}) async {
  final today = _day(day);
  // Every page: a task that is missing without a word would be missed.
  final found = await TasksApi(api)
      .listDueChoresAll(by: today, limit: 200)
      .toList();
  return [
    for (final assignee in [accountId, null])
      for (final task in found.where((task) => task.assignee == assignee))
        TodayTask(
          id: task.id,
          listId: task.listId,
          title: task.title,
          dueOn: DateTime.parse(task.dueOn),
          overdue: task.dueOn.compareTo(today) < 0,
          assigned: assignee != null,
        ),
  ];
}

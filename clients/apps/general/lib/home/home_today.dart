import 'dart:math' show min;

import 'package:flutter/semantics.dart' show FocusSemanticEvent;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';

/// What is on today, with at least one thing in it.
@immutable
class HomeToday {
  /// Creates the day.
  const HomeToday({required this.events, required this.tasks});

  static const _rows = 5;
  static const _keptForTasks = 2;

  /// The appointments that are not over.
  final List<TodayEvent> events;

  /// The tasks that are due.
  final List<TodayTask> tasks;

  /// The appointments with a row of their own.
  List<TodayEvent> get shownEvents => events.sublist(
    0,
    min(events.length, _rows - min(_keptForTasks, tasks.length)),
  );

  /// The tasks with one.
  List<TodayTask> get shownTasks =>
      tasks.sublist(0, min(tasks.length, _rows - shownEvents.length));

  /// Whether none of the tasks is for today only.
  bool get overdue => tasks.every((task) => task.overdue);
}

/// A button whose words start where the text around it does.
ButtonStyle _atTheEdge(BuildContext context) => touchTarget().copyWith(
  padding: WidgetStatePropertyAll(
    EdgeInsets.symmetric(
      vertical: Theme.of(context).extension<StubeTokens>()!.space2,
    ),
  ),
  alignment: AlignmentDirectional.centerStart,
);

/// The names of the apps that know about today; null for one that is not there.
typedef TodayApps = ({String? calendar, String? tasks});

/// The line under the date, which leads to the list. It keeps its room from the start, so the
/// apps below stay where they are when it fills in.
class TodayLine extends StatelessWidget {
  /// Creates the line for [today], which [list] shows further down.
  const TodayLine({
    required this.today,
    required this.apps,
    required this.list,
    super.key,
  });

  /// The day; null while it is not known or empty.
  final HomeToday? today;

  /// The apps it can name.
  final TodayApps apps;

  /// The heading of the list.
  final GlobalKey list;

  void _show() {
    final heading = list.currentContext;
    if (heading == null) return;
    final RenderObject? place = heading.findRenderObject();
    Scrollable.ensureVisible(
      heading,
      duration: MediaQuery.disableAnimationsOf(heading)
          ? Duration.zero
          : Durations.medium2,
    );
    place?.sendSemanticsEvent(const FocusSemanticEvent());
  }

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context);
    Widget line(String text, VoidCallback? show) => TextButton(
      onPressed: show,
      style: _atTheEdge(context),
      child: Text(text),
    );
    return Stack(
      children: <Widget>[
        Visibility(
          visible: false,
          maintainSize: true,
          maintainAnimation: true,
          maintainState: true,
          child: line(
            says.todayLine(
              apps.calendar == null ? 0 : 10,
              apps.tasks == null ? 0 : 10,
              overdue: true,
            ),
            null,
          ),
        ),
        if (today case final today?)
          line(
            says.todayLine(
              today.events.length,
              today.tasks.length,
              overdue: today.overdue,
            ),
            _show,
          ),
      ],
    );
  }
}

/// Up to five appointments and tasks of today, and the way to the rest.
class TodayList extends StatelessWidget {
  /// Creates the list.
  const TodayList({
    required this.today,
    required this.apps,
    required this.heading,
    required this.openEvent,
    required this.openTask,
    required this.openApp,
    super.key,
  });

  /// The day.
  final HomeToday today;

  /// The apps by name.
  final TodayApps apps;

  /// What the line above leads to.
  final GlobalKey heading;

  /// Opens an appointment or birthday.
  final ValueChanged<TodayEvent> openEvent;

  /// Opens the list of a task.
  final ValueChanged<TodayTask> openTask;

  /// Opens the app with this id.
  final ValueChanged<String> openApp;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final words = MaterialLocalizations.of(context);
    final says = HubTexts.of(context);
    String clock(DateTime at) => words.formatTimeOfDay(
      TimeOfDay.fromDateTime(at),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    String when(TodayEvent event) => switch (event) {
      TodayEvent(birthday: true) => says.birthday,
      TodayEvent(:final starts?) => clock(starts),
      TodayEvent(:final until?) => says.until(clock(until)),
      _ => says.allDay,
    };
    Widget row(
      String icon,
      String name,
      String about,
      VoidCallback open, {
      bool overdue = false,
    }) => ListTile(
      contentPadding: EdgeInsets.zero,
      leading: StubeIcon(icon),
      title: Text(name, maxLines: 2, overflow: TextOverflow.ellipsis),
      subtitle: Text.rich(
        TextSpan(
          children: [
            if (overdue)
              TextSpan(
                text: '${says.overdue} \u00b7 ',
                style: TextStyle(color: theme.colorScheme.error),
              ),
            TextSpan(text: about),
          ],
        ),
      ),
      onTap: open,
    );
    Widget more(int rest, String? app, String id) => rest == 0 || app == null
        ? const SizedBox.shrink()
        : Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              onPressed: () => openApp(id),
              style: _atTheEdge(context),
              child: Text(says.todayMore(rest, app)),
            ),
          );
    final events = today.shownEvents;
    final tasks = today.shownTasks;
    return Column(
      key: const ValueKey('home-today'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SizedBox(height: tokens.space6),
        Semantics(
          key: heading,
          header: true,
          child: Text(says.today, style: theme.textTheme.titleMedium),
        ),
        for (final event in events)
          row(
            event.birthday ? 'birthday' : 'calendar',
            event.title ?? says.untitledEvent,
            [when(event), ?event.place].join(' \u00b7 '),
            () => openEvent(event),
          ),
        more(today.events.length - events.length, apps.calendar, 'calendar'),
        for (final task in tasks)
          row(
            'list',
            task.title,
            [
              task.overdue
                  ? words.formatShortMonthDay(task.dueOn)
                  : says.dueToday,
              if (!task.assigned) says.assignedToNobody,
            ].join(' \u00b7 '),
            () => openTask(task),
            overdue: task.overdue,
          ),
        more(today.tasks.length - tasks.length, apps.tasks, 'tasks'),
      ],
    );
  }
}

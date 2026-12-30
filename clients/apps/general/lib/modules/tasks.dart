import 'dart:async';
import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import 'module_status_page.dart';
import 'task_lines.dart';

/// Household shopping and weekly chores in one Hub destination.
class TasksModule implements host.NativeModule {
  /// Uses the client supplied by the active native mount.
  const TasksModule();
  @override
  String get id => 'tasks';
  @override
  String get contract => '^1';
  @override
  Widget build(BuildContext context, host.NativeModuleContext ctx) =>
      _Tasks(key: ObjectKey(ctx), ctx: ctx);
}

class _Tasks extends StatefulWidget {
  const _Tasks({required this.ctx, super.key});
  final host.NativeModuleContext ctx;
  host.StubeClient get api => ctx.api;
  @override
  State<_Tasks> createState() => _TasksState();
}

typedef _ListInfo = ({
  String id,
  String name,
  String? legacy,
  int revision,
  bool? deletable,

  /// Who sees it. Older servers have only lists of the household and send none.
  String? kind,
  int tasks,

  /// Until when a deleted list can be restored.
  DateTime? until,
});

/// A change that was removed and can be brought back.
typedef _Undo = ({String text, String label, String deletion, String? list});

enum _Edit { create, rename }

class _TasksState extends State<_Tasks> {
  final listName = TextEditingController();
  List<_ListInfo> lists = [];
  bool originalApi = false;
  String? selected;
  _Edit? editing;
  _ListInfo? original;

  /// The item or chore being edited, as it was when the form opened.
  Object? task;
  final taskName = TextEditingController();
  DateTime? taskDue;
  String? taskAssignee;

  /// Whether the open task was completed: its form stays where it was opened.
  bool taskDone = false;

  /// Why the open form's values were not saved.
  String? changed;
  _Undo? undo;

  /// Whether only this person sees the list: the private one, or one they added.
  bool isOwn(_ListInfo list) => isFixed(list) || list.kind == 'added';

  /// The private list keeps its name and stays.
  bool isFixed(_ListInfo list) => list.kind == 'private';

  /// Lists of their own that this person deleted and can restore.
  List<_ListInfo> deleted = [];

  /// Whether the server lets a person add lists that only they see.
  bool adds = false;

  /// Whether only this person will see the new list.
  bool onlyMe = true;

  /// Whether only this person sees the open list. Then nobody else does its tasks.
  bool get mine => lists.any((list) => list.id == selected && isOwn(list));

  /// Servers with corrections say which lists can be deleted.
  bool get corrections => lists.any((list) => list.deletable != null);
  final label = TextEditingController();
  final labelFocus = FocusNode();

  /// Whether the field holds several pasted tasks, one on each line.
  bool many = false;
  DateTime? due;
  String? loaded;
  bool stale = false;
  bool weekly = false, visible = false, busy = false, denied = false;
  String? assignee, notice;
  List<ShoppingItem>? shopping;
  List<WeeklyChore> chores = [];
  Map<String, String> names = {};
  Future<void> Function()? retry;
  bool refreshAgain = false;
  late final AppLifecycleListener lifecycle;

  /// A path the app asked to show, until the lists have been read.
  String? wanted;
  late final StreamSubscription<host.ModuleRoute> routes;

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onResume: () {
        if (visible) unawaited(refresh());
      },
    );
    // The mount starts at "/" unless a search result opened the module.
    final path = widget.ctx.route.path;
    if (path != '/') wanted = path;
    routes = widget.ctx.routeChanges.listen((route) {
      wanted = route.path;
      // A hidden tab reads when it is shown; a second read would clear its notice.
      if (visible) unawaited(refresh());
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown = TickerMode.valuesOf(context).enabled;
    if (shown && !visible) unawaited(refresh());
    visible = shown;
  }

  @override
  void dispose() {
    lifecycle.dispose();
    unawaited(routes.cancel());
    listName.dispose();
    taskName.dispose();
    label.dispose();
    labelFocus.dispose();
    super.dispose();
  }

  void clearDraft() {
    weekly = false;
    many = false;
    label.clear();
    due = null;
    assignee = null;
  }

  Future<void> readLists(List<_ListInfo> into, {bool deleted = false}) => widget
      .api
      .pages(
        '/api/tasks/v1/lists',
        query: {if (deleted) 'deleted': 'true'},
        item: (value) {
          final row = value as Map<String, dynamic>;
          final until = row['restorable_until'] as String?;
          return (
            id: row['id'] as String,
            name: row['name'] as String,
            legacy: row['legacy'] as String?,
            revision: row['revision'] as int,
            deletable: row['deletable'] as bool?,
            kind: row['kind'] as String?,
            tasks: row['tasks'] as int? ?? 0,
            until: until == null ? null : DateTime.parse(until),
          );
        },
      )
      .forEach(into.add);

  Future<void> discoverLists() async {
    if (originalApi) return;
    final available = <_ListInfo>[];
    final removed = <_ListInfo>[];
    try {
      await Future.wait([
        readLists(available),
        readLists(removed, deleted: true),
      ]);
    } on StubeProblem catch (e) {
      // Never redirect a selected list or its retry to the original defaults.
      if (selected != null ||
          available.isNotEmpty ||
          e.status != 404 ||
          e.type != 'urn:stube:problem:not-found') {
        rethrow;
      }
      originalApi = true;
      return;
    }
    if (!mounted) return;
    openWanted(available);
    var current = available
        .where((row) => row.id == (selected ?? available.first.id))
        .firstOrNull;
    if (current == null) {
      // Someone else deleted it.
      current = available.first;
      clearDraft();
      endEdit();
      endTask();
      dropRows();
      retry = null;
      notice = 'That list was removed.';
    }
    lists = available;
    // An older server ignores the question and answers with the lists in use.
    adds =
        available.every((list) => list.kind != null) &&
        removed.every((list) => list.until != null);
    deleted = adds ? removed : [];
    selected = current.id;
    // With a change unconfirmed, the new revision may be its own.
    if (original != null &&
        current.revision != original!.revision &&
        retry == null) {
      original = current;
      changed = listChanged(current);
    }
  }

  /// Selects the list a route names, dropping what was typed for another one.
  void openWanted(List<_ListInfo> available) {
    final path = wanted;
    if (path == null) return;
    wanted = null;
    if (retry != null) {
      notice = 'Retry the unconfirmed change first.';
      return;
    }
    final target = available
        .where(
          (row) =>
              path == '/lists/stube:tasks:list:${row.id}' ||
              path == '/${row.legacy}',
        )
        .firstOrNull;
    if (target == null) {
      notice = 'That list was removed.';
    } else if (target.id != selected) {
      selected = target.id;
      clearDraft();
      endEdit();
      endTask();
      dropRows();
    }
  }

  /// Rows never show under a list they don't belong to.
  void dropRows() {
    shopping = null;
    chores = [];
    loaded = null;
    stale = false;
  }

  Future<void> refresh({String? message}) async {
    if (denied) return;
    if (busy) {
      refreshAgain = true;
      return;
    }
    refreshAgain = false;
    setState(() {
      busy = true;
      // Rows stay during a refresh, but never under another list.
      if (loaded != selected) dropRows();
      notice = message;
    });
    var discovering = true;
    try {
      await discoverLists();
      discovering = false;
      if (!mounted) return;
      final query = {'list_id': selected};
      final items = await widget.api
          .pages(
            '/api/tasks/v1/shopping',
            query: query,
            item: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
          )
          .toList();
      if (!mounted) return;
      final weeklyRows = await widget.api
          .pages(
            '/api/tasks/v1/chores',
            query: query,
            item: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
          )
          .toList();
      if (!mounted) return;
      final roster = mine
          ? const <HouseholdMember>[]
          : (await widget.api.get<HouseholdMembers>(
              '/api/v1/household/members',
              decode: (json) =>
                  HouseholdMembers.fromJson(json as Map<String, dynamic>),
            )).items;
      if (!mounted) return;
      final editors = roster.where(
        (m) => const {'owner', 'admin', 'member'}.contains(m.role),
      );
      names = {
        for (final m in editors)
          m.id:
              editors.any(
                (other) =>
                    other.id != m.id && other.displayName == m.displayName,
              )
              ? '${m.displayName} (${m.username})'
              : m.displayName,
      };
      if (!names.containsKey(assignee)) assignee = null;
      if (!names.containsKey(taskAssignee)) taskAssignee = null;
      shopping = items;
      loaded = selected;
      stale = false;
      // A member can leave between the chore and roster reads.
      chores = [
        for (final row in weeklyRows)
          if (mine || names.containsKey(row.assignee))
            row
          else
            WeeklyChore(
              id: row.id,
              title: row.title,
              dueOn: row.dueOn,
              assignee: null,
              revision: row.revision,
            ),
      ];
      // Removed elsewhere while being edited: no row is left to hold the form.
      final edited = task;
      if (edited != null && !rows.contains(idOf(edited))) {
        endTask();
        // An unconfirmed change may be what removed it, and says so itself.
        if (retry == null) notice = 'That task was already removed.';
      }
    } catch (e) {
      if (!mounted) return;
      // A list deleted between two reads is stale, not lost access.
      if (deny(e, missing: discovering || originalApi)) return;
      if (shopping == null) {
        notice = 'Could not refresh tasks.';
      } else {
        stale = true;
      }
    } finally {
      if (mounted) {
        setState(() => busy = false);
        if (refreshAgain) unawaited(refresh(message: message));
      }
    }
  }

  Set<String> get rows => {
    for (final item in shopping ?? const <ShoppingItem>[]) item.id,
    for (final chore in chores) chore.id,
  };

  String idOf(Object task) =>
      task is ShoppingItem ? task.id : (task as WeeklyChore).id;

  bool deny(Object error, {bool missing = false}) {
    if (error is! StubeProblem ||
        !(const {401, 403}.contains(error.status) ||
            missing && error.status == 404)) {
      return false;
    }
    denied = true;
    lists = [];
    deleted = [];
    selected = null;
    endEdit();
    endTask();
    undo = null;
    shopping = null;
    loaded = null;
    stale = false;
    chores = [];
    names = {};
    retry = null;
    clearDraft();
    return true;
  }

  void write(
    String path,
    Map<String, Object>? body, {
    String method = 'post',
    Map<String, String>? query,
    bool add = false,
    _Edit? edit,
    ShoppingItem? item,
    WeeklyChore? chore,
    _ListInfo? list,

    /// An edit: a conflict keeps its form and what was typed.
    bool keep = false,

    /// Applies a confirmed reply and returns what to say about it.
    String? Function(Object? result)? done,
    String? gone,
  }) {
    if (busy || retry != null || shopping == null) return;
    final random = Random.secure();
    final key = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    final started = DateTime.now();
    final send = switch (method) {
      'put' => widget.api.put<Object?>,
      'delete' => widget.api.delete<Object?>,
      _ => widget.api.post<Object?>,
    };
    Future<void> save() async {
      if (busy || denied) return;
      setState(() {
        busy = true;
        retry = null;
        notice = null;
        changed = null;
        undo = null;
      });
      if (DateTime.now().difference(started) >= const Duration(hours: 24)) {
        busy = false;
        clearDraft();
        endEdit();
        endTask();
        await refresh(
          message: 'Retry expired. Check the list before trying again.',
        );
        return;
      }
      String? message;
      var conflicted = false;
      final typing = add && labelFocus.hasFocus;
      try {
        final result = await send(
          '/api/tasks/v1/$path',
          body: body,
          query: query,
          idempotencyKey: key,
        );
        if (!mounted) return;
        if (edit != null) {
          selected = (result as Map<String, dynamic>)['id'] as String;
          if (edit == _Edit.create) clearDraft();
          endEdit();
        }
        if (add) clearDraft();
        message = done?.call(result);
      } catch (e) {
        if (!mounted) return;
        if (deny(e)) {
          setState(() => busy = false);
          return;
        }
        // A server that does not know a path may answer 405.
        if (e is StubeProblem && const {404, 405}.contains(e.status)) {
          message = gone ?? 'That task was already removed.';
          endTask();
          endEdit();
        } else if (e is StubeProblem &&
            e.type == 'urn:stube:problem:tasks:list-not-empty') {
          message = 'This list still has tasks. Delete or clear them, then try again.';
          endEdit();
        } else if (e is StubeProblem && e.status == 400) {
          message =
              (edit == null ? null : reasonOf(e)) ??
              'Check the details and try again.';
        } else if (e is StubeProblem && e.status == 507) {
          message =
              'You have 20 lists of your own, which is the most that one '
              'person can have. A deleted one counts for 30 days.';
        } else {
          conflicted = e is StubeProblem && e.status == 409;
          retry = save;
          message = 'Change unconfirmed.';
        }
      }
      busy = false;
      await refresh(message: message);
      // Ready for the next task, once the field takes text again.
      if (typing && mounted && retry == null) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) labelFocus.requestFocus();
        });
      }
      // A 409 can also mean the first write still holds the key.
      if (!conflicted || !mounted || retry == null || shopping == null) return;
      final nowItem = shopping!.where((row) => row.id == item?.id).firstOrNull;
      final nowChore = chores.where((row) => row.id == chore?.id).firstOrNull;
      final nowList = lists.where((row) => row.id == list?.id).firstOrNull;
      final sameItem = item == null || nowItem?.revision == item.revision;
      // A member who left changes a chore without moving its revision.
      final sameChore =
          chore == null ||
          nowChore?.revision == chore.revision &&
              (keep ||
                  nowChore?.dueOn == chore.dueOn &&
                      nowChore?.assignee == chore.assignee);
      final sameList = list == null || nowList?.revision == list.revision;
      if (sameItem && sameChore && sameList) return;
      final Object? latest = nowItem ?? nowChore;
      setState(() {
        retry = null;
        if (keep && latest != null) {
          notice = null;
          task = latest;
          changed =
              'Someone else changed this task. It is now ${described(latest)}.';
        } else if (keep && nowList != null) {
          notice = null;
          original = nowList;
          changed = listChanged(nowList);
        } else {
          endTask();
          if (list != null) endEdit();
          notice = 'The list changed. Check it again.';
        }
      });
    }

    unawaited(save());
  }

  /// What the server says about a name that it refused.
  String? reasonOf(StubeProblem problem) =>
      switch (problem.extensions['errors']) {
        [{'detail': final String detail}, ...] => detail,
        _ => null,
      };

  String listChanged(_ListInfo list) =>
      'Someone else changed this list. It is now “${list.name}”.';

  String described(Object row) => row is ShoppingItem
      ? '“${row.label}”${row.checked ? ', completed' : ''}'
      : '“${(row as WeeklyChore).title}”, '
            '${mine ? '' : '${names[row.assignee] ?? 'Unassigned'}, '}${row.dueOn}';

  void endTask() {
    changed = null;
    task = null;
    taskName.clear();
    taskDue = null;
    taskAssignee = null;
  }

  void beginTask(Object row) {
    setState(() {
      task = row;
      taskDone = row is ShoppingItem && row.checked;
      notice = null;
      changed = null;
      if (row is ShoppingItem) {
        taskName.text = row.label;
      } else if (row is WeeklyChore) {
        taskName.text = row.title;
        taskDue = DateTime.parse(row.dueOn);
        taskAssignee = mine || names.containsKey(row.assignee)
            ? row.assignee
            : null;
      }
    });
  }

  String taskPath(Object row) => row is ShoppingItem
      ? 'shopping/${row.id}'
      : 'chores/${(row as WeeklyChore).id}';

  int revisionOf(Object row) =>
      row is ShoppingItem ? row.revision : (row as WeeklyChore).revision!;

  void saveTask() {
    final row = task!;
    final name = taskName.text.trim();
    final date = taskDue?.toIso8601String().substring(0, 10);
    final weeklyTask = row is WeeklyChore;
    if (name.isEmpty || weeklyTask && (date == null || taskAssignee == null)) {
      setState(
        () => notice = weeklyTask
            ? mine
                  ? 'Enter a task and date.'
                  : 'Enter a task, date and assignee.'
            : 'Enter a task.',
      );
      return;
    }
    write(
      taskPath(row),
      {
        if (weeklyTask) ...{
          'title': name,
          'due_on': date!,
          'assignee': taskAssignee!,
        } else
          'label': name,
        'revision': revisionOf(row),
      },
      method: 'put',
      item: row is ShoppingItem ? row : null,
      chore: row is WeeklyChore ? row : null,
      keep: true,
      done: (_) {
        endTask();
        return null;
      },
    );
  }

  String? Function(Object?) removed(String text, String label) => (result) {
    endTask();
    undo = (
      text: text,
      label: label,
      deletion: (result! as Map<String, dynamic>)['deletion_id'] as String,
      list: selected,
    );
    return null;
  };

  void check(ShoppingItem item) {
    write(
      'shopping/${item.id}/checked',
      {'checked': !item.checked, 'revision': item.revision},
      method: 'put',
      item: item,
    );
  }

  void complete(WeeklyChore chore) {
    write('chores/${chore.id}/complete', {
      'due_on': chore.dueOn,
      'take_over': chore.assignee == null,
    }, chore: chore);
  }

  String checkWord(ShoppingItem item) => item.checked ? 'Undo' : 'Done';
  String completeWord(WeeklyChore chore) =>
      chore.assignee != null ? 'Complete' : 'Complete and take over';
  String get editListWord => corrections ? 'Edit list' : 'Rename';

  /// One form at a time: nothing else changes while a task is open.
  bool get idle => !busy && retry == null && task == null;

  /// An action of a menu, which can still be open when a change starts or the page is gone.
  StubeMenuAction action(
    String label,
    VoidCallback run, {
    bool destructive = false,
  }) => StubeMenuAction(
    label: label,
    destructive: destructive,
    onSelected: () {
      if (mounted && idle) run();
    },
  );

  /// Gives a task its menu, which offers what its row and its form do.
  Widget taskMenu(Object row, Widget child) => StubeItemMenu(
    label:
        'Actions for ${row is ShoppingItem ? row.label : (row as WeeklyChore).title}',
    hold: true,
    controls: true,
    actions: () => [
      if (idle) ...[
        if (row is ShoppingItem)
          action(checkWord(row), () => check(row))
        else if (row is WeeklyChore)
          action(completeWord(row), () => complete(row)),
        if (corrections) ...[
          action('Edit', () => beginTask(row)),
          if (canMove) action('Move to …', () => unawaited(moveTask(row))),
          action('Delete', () => deleteTask(row), destructive: true),
        ],
      ],
    ],
    child: child,
  );

  /// Gives the open list its menu. The private one keeps its name, so it has none.
  Widget listMenu(_ListInfo? list, Widget child) => StubeItemMenu(
    label: 'Actions for ${list?.name ?? ''}',
    hold: true,
    controls: true,
    actions: () => [
      if (idle && list != null && !isFixed(list)) ...[
        action(editListWord, () => beginEdit(_Edit.rename)),
        if (list.deletable == true)
          action('Delete list', () => removeList(list), destructive: true),
      ],
    ],
    child: child,
  );

  void deleteTask(Object row) {
    final name = row is ShoppingItem ? row.label : (row as WeeklyChore).title;
    write(
      taskPath(row),
      null,
      method: 'delete',
      query: {'revision': '${revisionOf(row)}'},
      item: row is ShoppingItem ? row : null,
      chore: row is WeeklyChore ? row : null,
      done: removed('Deleted “$name”.', 'Undo delete'),
    );
  }

  /// Older servers cannot move a task, and send no kind.
  bool get canMove =>
      lists.length > 1 && lists.every((list) => list.kind != null);

  /// Asks where a task goes, and once more when that changes who sees it.
  Future<void> moveTask(Object row) async {
    final form = task;
    final due = taskDue?.toIso8601String().substring(0, 10);
    if (form != null &&
        (row is ShoppingItem
            ? taskName.text != row.label
            : row is WeeklyChore &&
                  (taskName.text != row.title ||
                      due != row.dueOn ||
                      taskAssignee != row.assignee))) {
      setState(() => notice = 'Save your changes before you move it.');
      return;
    }
    final to = await showStubeChoiceSheet<_ListInfo, _ListInfo>(
      context: context,
      title: 'Move to …',
      choices: [
        ...lists.where(isOwn),
        ...lists.where((row) => !isOwn(row)),
      ].where((list) => list.id != selected).toList(),
      labelOf: (list) => list.name,
      row: (context, list) => ListTile(
        leading: isOwn(list)
            ? const StubeIcon('lock', semanticLabel: 'Only you')
            : const StubeIcon('household', semanticLabel: 'Household'),
        title: Text(list.name),
        onTap: () => Navigator.pop(context, list),
      ),
    );
    if (to == null || !mounted || task != form) return;
    final name = row is ShoppingItem ? row.label : (row as WeeklyChore).title;
    // The person of a weekly task has to be able to use the new list.
    final becomesMine =
        row is WeeklyChore &&
        !mine &&
        (row.assignee == null ||
            isOwn(to) && row.assignee != widget.ctx.session.accountId);
    if (isOwn(to) != mine || becomesMine) {
      final agreed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Move “$name” to ${to.name}?'),
          content: Text(
            [
              if (isOwn(to))
                'Only you will see it. It disappears for the others.'
              else if (mine)
                'Everyone in this household except guests will see and can '
                    'change it.',
              if (becomesMine) 'It becomes your task.',
            ].join(' '),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text('Move to ${to.name}'),
            ),
          ],
        ),
      );
      if (agreed != true || !mounted || task != form) return;
    }
    write(
      '${taskPath(row)}/move',
      {'list_id': to.id, 'revision': revisionOf(row)},
      item: row is ShoppingItem ? row : null,
      chore: row is WeeklyChore ? row : null,
      gone: 'That task or list was removed.',
      done: (_) {
        endTask();
        return 'Moved “$name” to ${to.name}.';
      },
    );
  }

  void clearCompleted() {
    write(
      'shopping/clear-completed',
      {'list_id': ?selected},
      gone: 'That list was removed.',
      done: (result) {
        // Others may have changed the list since this screen read it.
        final count = (result! as Map<String, dynamic>)['count'] as int;
        if (count == 0) return 'There was nothing left to clear.';
        final tasks = count == 1 ? 'task' : 'tasks';
        return removed('Cleared $count completed $tasks.', 'Undo clear')(
          result,
        );
      },
    );
  }

  /// An added list goes with its tasks, so the person agrees first.
  Future<void> removeList(_ListInfo list) async {
    if (isOwn(list)) {
      final tasks = list.tasks == 0
          ? 'This deletes the list. It has no tasks.'
          : 'This deletes the list with its ${countOf(list)}.';
      final agreed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text('Delete “${list.name}”?'),
          content: Text(
            '$tasks You can restore it for 30 days under Deleted lists.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Delete list'),
            ),
          ],
        ),
      );
      if (agreed != true || !mounted) return;
    }
    deleteList(list);
  }

  String countOf(_ListInfo list) =>
      list.tasks == 1 ? '1 task' : '${list.tasks} tasks';

  Future<void> restoreList() async {
    final list = await showStubeChoiceSheet<_ListInfo, _ListInfo>(
      context: context,
      title: 'Deleted lists',
      choices: deleted,
      labelOf: (list) => list.name,
      row: (context, list) => ListTile(
        title: Text(list.name),
        subtitle: inDeviceLocale(
          Builder(
            builder: (context) => Text(
              '${countOf(list)}, until '
              '${MaterialLocalizations.of(context).formatShortDate(list.until!.toLocal())}',
            ),
          ),
        ),
        trailing: TextButton(
          onPressed: () => Navigator.pop(context, list),
          child: Text('Restore', semanticsLabel: 'Restore ${list.name}'),
        ),
      ),
    );
    if (list == null || !mounted) return;
    write(
      'lists/${list.id}/restore',
      null,
      gone: '“${list.name}” cannot be restored any more.',
      done: (_) {
        clearDraft();
        selected = list.id;
        return 'Restored the list “${list.name}”.';
      },
    );
  }

  void deleteList(_ListInfo list) {
    write(
      'lists/${list.id}',
      null,
      method: 'delete',
      list: list,
      query: {'revision': '${list.revision}'},
      gone: 'That list was already removed.',
      done: (_) {
        endEdit();
        clearDraft();
        selected = null;
        return 'Deleted the list “${list.name}”.'
            '${isOwn(list) ? ' You can restore it under Deleted lists.' : ''}';
      },
    );
  }

  void endEdit() {
    changed = null;
    original = null;
    editing = null;
    listName.clear();
  }

  void beginEdit(_Edit mode) {
    setState(() {
      editing = mode;
      notice = null;
      changed = null;
      original = mode == _Edit.rename
          ? lists.singleWhere((row) => row.id == selected)
          : null;
      listName.text = original?.name ?? '';
      onlyMe = true;
    });
  }

  void saveName() {
    final name = listName.text.trim();
    if (name.isEmpty || name.runes.length > 80) {
      setState(() => notice = 'Enter a list name of 1–80 characters.');
      return;
    }
    final row = original;
    write(
      row == null ? 'lists' : 'lists/${row.id}',
      {
        'name': name,
        if (row != null)
          'revision': row.revision
        else if (adds)
          'kind': onlyMe ? 'added' : 'shared',
      },
      method: row == null ? 'post' : 'put',
      edit: editing,
      list: row,
      keep: true,
      gone: 'That list was already removed.',
    );
  }

  void addMany() {
    final tasks = pastedTasks(label.text);
    if (tasks.isEmpty || pastedRefusal(tasks) != null) return;
    write(
      'shopping/batch',
      {'labels': tasks, 'list_id': ?selected},
      add: true,
      gone:
          'Nothing was added. The list was removed, or this server needs an '
          'update.',
    );
  }

  void add() {
    final text = label.text.trim();
    final assignee = mine ? widget.ctx.session.accountId : this.assignee;
    final date = due?.toIso8601String().substring(0, 10);
    if (text.isEmpty || weekly && (assignee == null || date == null)) {
      setState(
        () => notice = weekly
            ? mine
                  ? 'Enter a task and date.'
                  : 'Enter a task, date and assignee.'
            : 'Enter a task.',
      );
      return;
    }
    if (weekly) {
      write('chores', {
        'list_id': ?selected,
        'title': text,
        'due_on': date!,
        'assignee': assignee!,
      }, add: true);
    } else {
      write('shopping', {'label': text, 'list_id': ?selected}, add: true);
    }
  }

  // Hub's words are English; the date and its picker follow the device.
  Widget inDeviceLocale(Widget child) => Builder(
    builder: (context) {
      final device = View.of(context).platformDispatcher.locale;
      return Localizations.override(
        context: context,
        locale: GlobalMaterialLocalizations.delegate.isSupported(device)
            ? device
            : const Locale('en'),
        delegates: GlobalMaterialLocalizations.delegates,
        child: child,
      );
    },
  );

  Future<void> pickDue(DateTime? current, ValueSetter<DateTime> use) async {
    // A date set elsewhere may lie outside the usual years.
    final first = DateTime(2000);
    final last = DateTime(2100, 12, 31);
    final picked = await showDatePicker(
      context: context,
      initialDate: current,
      firstDate: current != null && current.isBefore(first) ? current : first,
      lastDate: current != null && current.isAfter(last) ? current : last,
      builder: (_, child) => inDeviceLocale(child!),
    );
    if (picked != null && mounted) setState(() => use(picked));
  }

  Widget dateButton(
    String label,
    String empty,
    DateTime? value,
    VoidCallback? onPressed,
  ) => inDeviceLocale(
    Builder(
      builder: (context) => OutlinedButton(
        onPressed: onPressed,
        child: Text(
          value == null
              ? empty
              : '$label: '
                    '${MaterialLocalizations.of(context).formatFullDate(value)}',
        ),
      ),
    ),
  );

  /// The menu paints the chosen entry in the focus colour, which hides its text.
  Widget readableChoice(Widget picker) {
    final theme = Theme.of(context);
    return Theme(
      data: theme.copyWith(focusColor: theme.colorScheme.primaryContainer),
      child: picker,
    );
  }

  Widget assigneePicker(String? value, ValueChanged<String?>? onChanged) =>
      readableChoice(
        DropdownButton<String>(
          icon: const StubeIcon('chevron-down'),
          value: value,
          hint: const Text('Assigned to'),
          isExpanded: true,
          items: [
            for (final m in names.entries)
              DropdownMenuItem(
                value: m.key,
                child: Text(m.value, overflow: TextOverflow.ellipsis),
              ),
          ],
          onChanged: onChanged,
        ),
      );

  /// The lists by who sees them, or all together from a server that has no private one.
  List<DropdownMenuItem<String>> listChoices() {
    DropdownMenuItem<String> choice(_ListInfo row) =>
        DropdownMenuItem(value: row.id, child: Text(row.name));
    DropdownMenuItem<String> heading(String text) => DropdownMenuItem(
      enabled: false,
      child: Semantics(
        header: true,
        child: Text(text, style: Theme.of(context).textTheme.labelMedium),
      ),
    );
    final own = lists.where(isOwn);
    final shared = lists.where((row) => !isOwn(row));
    return [
      if (own.isNotEmpty) heading('Only you'),
      ...own.map(choice),
      if (own.isNotEmpty && shared.isNotEmpty)
        heading('Shared with the household'),
      ...shared.map(choice),
    ];
  }

  Widget audience(StubeTokens tokens) {
    // An older server makes a new list for the household, whatever list is open.
    final only = mine && editing != _Edit.create;
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space2),
      child: Row(
        children: [
          StubeIcon(only ? 'lock' : 'household'),
          SizedBox(width: tokens.space2),
          Expanded(
            child: Text(
              only
                  ? 'Only you can see and edit the tasks in this list.'
                  : 'Everyone in this household except guests can see and edit '
                        'this list.',
            ),
          ),
        ],
      ),
    );
  }

  Widget whoSeesIt(StubeTokens tokens, bool enabled) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SizedBox(height: tokens.space4),
      Semantics(
        header: true,
        child: Text(
          'Who sees it',
          style: Theme.of(context).textTheme.titleSmall,
        ),
      ),
      RadioGroup<bool>(
        groupValue: onlyMe,
        onChanged: (value) => setState(() => onlyMe = value!),
        child: Column(
          children: [
            RadioListTile<bool>(
              value: true,
              enabled: enabled,
              title: const Text('Only you'),
            ),
            RadioListTile<bool>(
              value: false,
              enabled: enabled,
              title: const Text('Everyone in your household'),
              subtitle: const Text(
                'Except guests. They can also change the tasks and the list.',
              ),
            ),
          ],
        ),
      ),
    ],
  );

  Widget conflictNote() => Semantics(liveRegion: true, child: Text(changed!));

  Widget taskForm(bool enabled) => Column(
    key: ValueKey('edit-${idOf(task!)}'),
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (changed != null) conflictNote(),
      TextField(
        controller: taskName,
        enabled: enabled,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'Name'),
      ),
      if (task is WeeklyChore) ...[
        dateButton(
          'Due date',
          'Choose due date',
          taskDue,
          enabled
              ? () => unawaited(pickDue(taskDue, (day) => taskDue = day))
              : null,
        ),
        if (!mine)
          assigneePicker(
            taskAssignee,
            enabled ? (value) => setState(() => taskAssignee = value) : null,
          ),
      ],
      Wrap(
        alignment: WrapAlignment.end,
        children: [
          TextButton(
            onPressed: enabled ? () => deleteTask(task!) : null,
            child: const Text('Delete'),
          ),
          if (canMove)
            TextButton(
              onPressed: enabled ? () => unawaited(moveTask(task!)) : null,
              child: const Text('Move to …'),
            ),
          TextButton(
            // Retry would still send what a closed form showed.
            onPressed: enabled
                ? () => setState(() {
                    endTask();
                    notice = null;
                  })
                : null,
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: enabled ? saveTask : null,
            child: const Text('Save'),
          ),
        ],
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    if (denied) {
      return const ModuleStatusPage(
        title: 'Tasks unavailable',
        description: 'Check your household access or sign in again.',
      );
    }
    final items = shopping;
    if (items == null && busy) {
      return const StubeLoading(label: 'Loading tasks…');
    }
    final enabled = !busy && retry == null;
    final idle = this.idle;
    final undoable = undo?.list == selected ? undo : null;
    final chosen = lists.where((row) => row.id == selected).firstOrNull;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final lines = many ? pastedTasks(label.text) : const <String>[];
    final refusal = pastedRefusal(lines);
    Widget more(Object row, String name) => IconButton(
      icon: const StubeIcon('more'),
      tooltip: 'Edit $name',
      onPressed: idle ? () => beginTask(row) : null,
    );
    bool open(String id) => task != null && idOf(task!) == id;
    bool completed(ShoppingItem item) =>
        open(item.id) ? taskDone : item.checked;
    Widget itemTile(ShoppingItem item) => open(item.id)
        ? taskForm(enabled)
        : taskMenu(
            item,
            ListTile(
              title: Text(item.label),
              trailing: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  TextButton(
                    onPressed: idle ? () => check(item) : null,
                    child: Text(checkWord(item)),
                  ),
                  if (corrections) more(item, item.label),
                ],
              ),
            ),
          );

    final list = ListView(
      padding: EdgeInsets.all(tokens.space4),
      children: [
        if (items != null && !originalApi && editing == null)
          listMenu(
            chosen,
            readableChoice(
              DropdownButton<String>(
                icon: const StubeIcon('chevron-down'),
                value: selected,
                itemHeight: null,
                isExpanded: true,
                items: listChoices(),
                onChanged: idle
                    ? (id) {
                        if (id == null || id == selected) return;
                        selected = id;
                        clearDraft();
                        unawaited(refresh());
                      }
                    : null,
              ),
            ),
          ),
        Wrap(
          alignment: WrapAlignment.spaceBetween,
          children: [
            if (items != null && !originalApi && editing == null) ...[
              // A guest makes no list for the household.
              if (lists.any((list) => !isOwn(list)))
                TextButton(
                  onPressed: idle ? () => beginEdit(_Edit.create) : null,
                  child: const Text('New list'),
                ),
              if (chosen == null || !isFixed(chosen))
                TextButton(
                  onPressed: idle ? () => beginEdit(_Edit.rename) : null,
                  child: Text(editListWord),
                ),
              if (deleted.isNotEmpty)
                TextButton(
                  onPressed: idle ? () => unawaited(restoreList()) : null,
                  child: const Text('Deleted lists'),
                ),
            ],
            TextButton(
              onPressed: busy ? null : refresh,
              child: const Text('Refresh'),
            ),
          ],
        ),
        // The form of a new list asks who sees it.
        if (items != null &&
            lists.any(isOwn) &&
            !(adds && editing == _Edit.create))
          audience(tokens),
        if (items != null && editing != null) ...[
          if (changed != null) conflictNote(),
          TextField(
            controller: listName,
            enabled: enabled,
            autofocus: true,
            decoration: const InputDecoration(labelText: 'List name'),
            onSubmitted: enabled ? (_) => saveName() : null,
          ),
          if (adds && editing == _Edit.create) whoSeesIt(tokens, enabled),
          Wrap(
            children: [
              if (editing == _Edit.rename && chosen?.deletable == true)
                TextButton(
                  onPressed: enabled ? () => removeList(chosen!) : null,
                  child: const Text('Delete list'),
                ),
              TextButton(
                onPressed: enabled
                    ? () => setState(() {
                        endEdit();
                        notice = null;
                      })
                    : null,
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: enabled ? saveName : null,
                child: Text(editing == _Edit.create ? 'Create' : 'Save'),
              ),
            ],
          ),
        ] else if (items != null) ...[
          TextField(
            controller: label,
            focusNode: labelFocus,
            enabled: enabled,
            minLines: many ? 4 : 1,
            maxLines: many ? 8 : null,
            // Several lines are allowed for pasting. Enter adds a single task.
            keyboardType: many ? TextInputType.multiline : TextInputType.text,
            textInputAction: many
                ? TextInputAction.newline
                : TextInputAction.done,
            inputFormatters: [
              if (!many && !originalApi) const PastedTasksFormatter(),
            ],
            decoration: InputDecoration(
              labelText: many ? 'Tasks, one on each line' : 'Task',
              errorText: refusal,
              errorMaxLines: 3,
            ),
            onChanged: (text) {
              if (many || text.contains('\n')) {
                setState(() {
                  many = true;
                  weekly = false;
                });
              }
            },
            onEditingComplete: many ? null : () {},
            onSubmitted: many || !idle ? null : (_) => add(),
          ),
          if (!many)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: ChoiceChip(
                label: const Text('Repeat weekly'),
                selected: weekly,
                onSelected: enabled
                    ? (value) => setState(() => weekly = value)
                    : null,
              ),
            ),
          if (weekly && !many) ...[
            dateButton(
              'First due date',
              'Choose first due date',
              due,
              enabled
                  ? () => unawaited(pickDue(due, (day) => due = day))
                  : null,
            ),
            if (!mine)
              assigneePicker(
                assignee,
                enabled ? (value) => setState(() => assignee = value) : null,
              ),
          ],
          SizedBox(height: tokens.space2),
          if (many)
            Wrap(
              spacing: tokens.space2,
              alignment: WrapAlignment.end,
              children: [
                TextButton(
                  onPressed: enabled ? () => setState(clearDraft) : null,
                  child: const Text('Cancel'),
                ),
                FilledButton(
                  onPressed: idle && lines.isNotEmpty && refusal == null
                      ? addMany
                      : null,
                  child: Text(
                    'Add ${lines.length} ${lines.length == 1 ? 'task' : 'tasks'}',
                  ),
                ),
              ],
            )
          else
            FilledButton(
              onPressed: idle ? add : null,
              child: const Text('Add'),
            ),
          for (final item in items)
            if (!completed(item)) itemTile(item),
          for (final chore in chores)
            if (open(chore.id))
              taskForm(enabled)
            else
              taskMenu(
                chore,
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    ListTile(
                      title: Text(chore.title),
                      subtitle: Text(
                        mine
                            ? chore.dueOn
                            : '${names[chore.assignee] ?? "Unassigned"} · ${chore.dueOn}',
                      ),
                      trailing: corrections ? more(chore, chore.title) : null,
                    ),
                    TextButton(
                      onPressed: idle ? () => complete(chore) : null,
                      child: Text(completeWord(chore)),
                    ),
                  ],
                ),
              ),
          if (items.any(completed)) ...[
            Padding(
              padding: EdgeInsets.fromLTRB(
                tokens.space4,
                tokens.space4,
                tokens.space4,
                tokens.space2,
              ),
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Semantics(
                    header: true,
                    child: Text(
                      'Completed',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                  ),
                  if (corrections)
                    TextButton(
                      onPressed: idle ? clearCompleted : null,
                      child: const Text('Clear completed'),
                    ),
                ],
              ),
            ),
            for (final item in items)
              if (completed(item)) itemTile(item),
          ],
        ],
      ],
    );
    // Status sits outside the scroll view, so it shows at any scroll position.
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(
          height: tokens.space1,
          child: busy
              ? const LinearProgressIndicator(semanticsLabel: 'Updating tasks')
              : null,
        ),
        if (stale || notice != null || retry != null || undoable != null)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (stale)
                  Semantics(
                    liveRegion: true,
                    child: const StubeMessageBlock.error(
                      message:
                          'Could not refresh. These tasks may be out of date.',
                    ),
                  ),
                if (notice != null)
                  Semantics(liveRegion: true, child: Text(notice!)),
                if (undoable != null)
                  Wrap(
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: tokens.space2,
                    children: [
                      Semantics(liveRegion: true, child: Text(undoable.text)),
                      TextButton(
                        onPressed: idle
                            ? () => write(
                                'deletions/${undoable.deletion}/restore',
                                null,
                                gone: 'Undo is no longer possible.',
                              )
                            : null,
                        child: Text(undoable.label),
                      ),
                    ],
                  ),
                if (stale || retry != null)
                  FilledButton(
                    onPressed: retry ?? (busy ? null : refresh),
                    child: const Text('Retry'),
                  ),
              ],
            ),
          ),
        Expanded(child: list),
      ],
    );
  }
}

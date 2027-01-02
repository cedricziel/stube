import 'dart:async';
import 'dart:math';

import 'package:flutter/semantics.dart' show FocusSemanticEvent;
import 'package:flutter/services.dart' show KeyUpEvent;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import '../device_zone.dart';
import '../texts/hub_texts.dart';
import '../texts/list_share_texts.dart';
import '../texts/tasks_texts.dart';
import 'chip_label.dart';
import 'held_form.dart';
import 'module_status_page.dart';
import 'task_due.dart';
import 'task_lines.dart';
import 'task_share.dart';
import 'task_ticks.dart';

/// Household shopping and weekly chores in one Hub destination.
class TasksModule implements host.NativeModule {
  /// Uses the client supplied by the active native mount. [held] carries what [account] typed,
  /// and an unsent change, across signing in again.
  const TasksModule({this.held, this.account, this.now = DateTime.now});

  /// Where what is typed or unsent waits while the person signs in again.
  final HeldForm? held;

  /// The account they belong to, as the app stores it.
  final String? account;

  /// The clock that says which task is due today.
  final DateTime Function() now;
  @override
  String get id => 'tasks';
  @override
  String get contract => '^1';
  @override
  Widget build(BuildContext context, host.NativeModuleContext ctx) => _Tasks(
    key: ObjectKey(ctx),
    ctx: ctx,
    held: held,
    account: account,
    now: now,
  );
}

class _Tasks extends StatefulWidget {
  const _Tasks({
    required this.ctx,
    required this.now,
    this.held,
    this.account,
    super.key,
  });
  final host.NativeModuleContext ctx;
  final HeldForm? held;
  final String? account;
  final DateTime Function() now;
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

  /// `you`, `people` or `household`. Older servers send none.
  String? seenBy,

  /// Who added it, if a person did.
  String? owner,

  /// Whether it has no owner, and the person can become it.
  bool canTakeOver,

  /// The others who see it, unless the person may not know them.
  List<String>? people,

  /// Whether the person can change its tasks, or only look at them.
  bool canChange,
  int tasks,

  /// Until when a deleted list can be restored.
  DateTime? until,
});

/// A change that was removed and can be brought back.
typedef _Undo = ({String text, String label, String deletion, String? list});

enum _Edit { create, rename }

/// A change to send, with the key that makes sending it again safe. It names no page, so that
/// the page after signing in again can send it.
typedef _Change = ({
  String path,
  Map<String, Object>? body,
  String method,
  Map<String, String>? query,
  String key,
  DateTime started,
  bool add,
  _Edit? edit,
  ShoppingItem? item,
  WeeklyChore? chore,
  _ListInfo? list,
  bool keep,
  String? Function(_TasksState page, Object? result)? done,
  String? gone,
});

/// What was typed, and a change that waits, as the page was left to sign in again.
typedef _Left = ({
  _Change? change,
  String? selected,
  _Edit? editing,
  _ListInfo? original,
  Object? task,
  bool taskDone,
  String listName,
  String taskName,
  DateTime? taskDue,
  String? taskAssignee,
  String label,
  bool weekly,
  bool many,
  DateTime? due,
  String? assignee,
  bool onlyMe,
  List<TaskTick<Object>> ticks,
});

class _TasksState extends State<_Tasks> {
  /// Kept, so an answer that arrives after the page closed can still be worded.
  late TasksTexts says;
  late ListShareTexts share;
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
  bool isOwn(_ListInfo list) => list.seenBy == null
      ? isFixed(list) || list.kind == 'added'
      : list.seenBy == 'you';

  /// Whether chosen people see the list, not the whole household.
  bool isChosen(_ListInfo list) => list.seenBy == 'people';

  /// Whether its owner has left, and the others go on using it.
  bool ownerless(_ListInfo list) => ofOther(list) && list.owner == null;

  /// Whether somebody else added the list and lets this person use it.
  bool ofOther(_ListInfo list) =>
      list.kind == 'added' &&
      list.seenBy != null &&
      list.owner != widget.ctx.session.accountId;

  /// Whether the person can choose who else uses it.
  bool canShare(_ListInfo list) =>
      list.kind == 'added' &&
      list.seenBy != null &&
      list.owner == widget.ctx.session.accountId;

  /// The names of the others who see a list.
  String peopleOf(_ListInfo list) {
    final people = list.people ?? const [];
    final known = [for (final id in people) ?names[id]].take(3).toList();
    return share.people(known, people.length - known.length);
  }

  /// The shares that name this person, by list.
  Map<String, String> shares = {};
  String objectOf(_ListInfo list) => 'stube:tasks:added:${list.id}';

  /// What the list is called on the screen.
  String nameOf(_ListInfo list) =>
      says.listName(list.name, private: isFixed(list), first: list.legacy);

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

  /// The list on the screen.
  _ListInfo? get openList =>
      lists.where((list) => list.id == selected).firstOrNull;

  /// Whether the person can only look at the open list.
  bool get looks => !(openList?.canChange ?? true);

  /// Servers with corrections say which lists can be deleted.
  bool get corrections => lists.any((list) => list.deletable != null);
  final label = TextEditingController();
  final labelFocus = FocusNode();

  /// Keeps the keyboard, the cursor and the undo history as the form around the field changes.
  final labelField = GlobalKey();

  /// Whether the form for a new task is in use.
  bool adding = false;

  /// The list of which the page says at length who sees it.
  String? told;

  /// Whether the field holds several pasted tasks, one on each line.
  bool many = false;
  DateTime? due;
  String? loaded;
  bool stale = false;
  bool weekly = false, visible = false, busy = false, denied = false;

  /// Whether it is only reading, which a tick may interrupt.
  bool reading = false;
  String? assignee, notice;
  List<ShoppingItem>? shopping;
  List<WeeklyChore> chores = [];
  Map<String, String> names = {};

  /// A change the server did not confirm, which "Retry" sends again.
  _Change? waiting;
  Future<void> Function()? get retry => switch (waiting) {
    final change? => () => send(change),
    null when ticks.lost != null => () async => retryTick(),
    null => null,
  };

  /// What was asked by the boxes and is not on the page yet.
  late final TaskTicks<Object> ticks = TaskTicks(
    idOf: idOf,
    isDone: (row) => row is ShoppingItem && row.checked,
    newKey: newKey,
    send: sendTick,
    refusal: whyNot,
    unchanged: (row) async {
      await refresh(now: true);
      return stale ||
          [...?shopping, ...chores].any(
            (now) =>
                idOf(now) == idOf(row) && revisionOf(now) == revisionOf(row),
          );
    },
    read: refresh,
  );

  /// Said with the first read of a page that took over a waiting change.
  bool tookOverChange = false;
  bool refreshAgain = false;
  late final AppLifecycleListener lifecycle;

  /// Where the device was when the list was last read.
  DeviceZone? zone;
  DateTime get now => deviceTime(widget.now(), zone);

  /// A path the app asked to show, until the lists have been read.
  String? wanted;

  /// The task that the path names beside its list, as `?task=<id>`, until its row is there.
  String? sought;

  /// The one that was shown last. Its row keeps the keyboard's place, and is [marked] until the
  /// person does something.
  String? found;
  bool marked = false;

  /// Whether the list builds every row, so that the one to show can be scrolled to.
  bool arriving = false;
  final foundTitle = GlobalKey();
  final foundFocus = FocusNode();
  late final StreamSubscription<host.ModuleRoute> routes;

  @override
  void initState() {
    super.initState();
    ticks.addListener(() => setState(() {}));
    // The mount ends with the sign-in, the household and the app.
    unawaited(widget.ctx.disposed.then((_) => ticks.drop()));
    takeLeft();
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
    says = HubTexts.ofScreen(context).tasksTexts;
    share = HubTexts.ofScreen(context).listShare;
    final shown = TickerMode.valuesOf(context).enabled;
    if (shown && !visible) {
      unawaited(refresh(message: tookOverChange ? says.unconfirmed : null));
      tookOverChange = false;
    }
    visible = shown;
  }

  @override
  void dispose() {
    widget.held?.unwatch(left);
    ticks.dispose();
    lifecycle.dispose();
    unawaited(routes.cancel());
    listName.dispose();
    taskName.dispose();
    label.dispose();
    labelFocus.dispose();
    foundFocus.dispose();
    super.dispose();
  }

  /// What is left to the next page if the person signs in again now.
  Object? left() {
    if (waiting == null &&
        editing == null &&
        task == null &&
        ticks.unsent.isEmpty &&
        label.text.isEmpty) {
      return null;
    }
    return (
      change: waiting,
      selected: selected,
      editing: editing,
      original: original,
      task: task,
      taskDone: taskDone,
      listName: listName.text,
      taskName: taskName.text,
      taskDue: taskDue,
      taskAssignee: taskAssignee,
      label: label.text,
      weekly: weekly,
      many: many,
      due: due,
      assignee: assignee,
      onlyMe: onlyMe,
      ticks: ticks.unsent,
    );
  }

  /// Takes over what this account and household left to sign in again.
  void takeLeft() {
    final held = widget.held;
    final account = widget.account;
    final household = widget.ctx.session.householdId;
    if (held == null || account == null) return;
    held.watch(account, household, left);
    final was = held.take(account, household);
    if (was is! _Left) return;
    waiting = was.change;
    tookOverChange = was.change != null;
    selected = was.selected;
    editing = was.editing;
    original = was.original;
    task = was.task;
    taskDone = was.taskDone;
    listName.text = was.listName;
    taskName.text = was.taskName;
    taskDue = was.taskDue;
    taskAssignee = was.taskAssignee;
    label.text = was.label;
    weekly = was.weekly;
    many = was.many;
    due = was.due;
    assignee = was.assignee;
    onlyMe = was.onlyMe;
    ticks.takeOver(was.ticks);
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
            seenBy: row['seen_by'] as String?,
            owner: row['owner'] as String?,
            canTakeOver: row['can_take_over'] == true,
            people: (row['people'] as List<Object?>?)?.cast<String>(),
            canChange: row['can_change'] as bool? ?? true,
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
      waiting = null;
      notice = says.listGone;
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

  /// Tells Hub which list is open, once this frame is done.
  void reportPage() {
    final path = denied || selected == null
        ? '/'
        : '/lists/stube:tasks:list:$selected';
    if (path == widget.ctx.route.path) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && wanted == null) widget.ctx.navigate(path);
    });
  }

  /// Selects the list a route names, dropping what was typed for another one.
  void openWanted(List<_ListInfo> available) {
    if (wanted == null) return;
    final [path, ...rest] = wanted!.split('?task=');
    wanted = null;
    if (retry != null) {
      notice = says.retryFirst;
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
      notice = says.listGone;
      return;
    }
    if (target.id != selected) {
      selected = target.id;
      clearDraft();
      endEdit();
      endTask();
      dropRows();
    }
    sought = rest.firstOrNull;
  }

  /// Marks the task that was asked for. One that is done or not there leaves the list as it is.
  void find() {
    final id = sought;
    sought = null;
    if (id == null || task != null || editing != null) return;
    if (!shopping!.any((row) => row.id == id && !row.checked) &&
        !chores.any((row) => row.id == id)) {
      return;
    }
    found = id;
    marked = true;
    // The list has built all of its rows by then, for this one frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      setState(() => arriving = false);
      final title = foundTitle.currentContext;
      if (title == null) return;
      unawaited(Scrollable.ensureVisible(title, alignment: 0.5));
      foundFocus.requestFocus();
      // While the page with the search results moves away, a screen reader knows no row here.
      final over = ModalRoute.of(context)?.secondaryAnimation;
      void tell([_]) {
        if (over != null && !over.isDismissed) return;
        over?.removeStatusListener(tell);
        WidgetsBinding.instance.addPostFrameCallback((_) {
          final RenderObject? place = foundTitle.currentContext
              ?.findRenderObject();
          if (marked) place?.sendSemanticsEvent(const FocusSemanticEvent());
        });
      }

      over?.addStatusListener(tell);
      tell();
    });
    arriving = true;
  }

  /// The next thing the person does ends the mark.
  void unmark() {
    sought = null;
    if (marked) setState(() => marked = false);
  }

  Widget findable(String id, Widget row) {
    if (id != found) return row;
    final scheme = Theme.of(context).colorScheme;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Focus(
      focusNode: foundFocus,
      child: Material(
        key: const ValueKey('found-task'),
        color: scheme.primaryContainer.withValues(alpha: marked ? 1 : 0),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(tokens.radiusSm),
          side: marked ? BorderSide(color: scheme.primary) : BorderSide.none,
        ),
        child: row,
      ),
    );
  }

  /// Rows never show under a list they don't belong to.
  void dropRows() {
    shopping = null;
    chores = [];
    found = null;
    marked = false;
    loaded = null;
    stale = false;
  }

  /// Apart from the lists, as the day is another one without a connection too.
  Future<void> learnZone() async {
    final current = await deviceZone();
    if (mounted && current != zone) setState(() => zone = current);
  }

  /// Without [now] it leaves the rows where they are while ticks are on their way.
  Future<void> refresh({String? message, bool now = false}) async {
    unawaited(learnZone());
    if (ticks.moving && !now) return;
    if (busy) {
      refreshAgain = true;
      return;
    }
    refreshAgain = false;
    final made = ticks.made();
    setState(() {
      busy = reading = true;
      // Access can come back, so every read asks again.
      denied = false;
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
      // Names are also for the lists that people share, whichever one is open.
      final roster =
          mine && !lists.any((list) => isChosen(list) || ofOther(list))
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
      if (!helpers.containsKey(assignee)) assignee = null;
      if (!helpers.containsKey(taskAssignee)) taskAssignee = null;
      await learnShares();
      if (!mounted) return;
      // What was read is from before a tick, which reads again itself.
      if (ticks.moving && !now) return;
      ticks.wasRead(made);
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
              repeatsOnPhone: row.repeatsOnPhone,
              hasPhoneNotes: row.hasPhoneNotes,
            ),
      ];
      // Removed elsewhere while being edited: no row is left to hold the form.
      final edited = task;
      if (edited != null && !rows.contains(idOf(edited))) {
        endTask();
        // An unconfirmed change may be what removed it, and says so itself.
        if (retry == null) notice = says.taskGone;
      }
      find();
    } catch (e) {
      if (!mounted) return;
      // A list deleted between two reads is stale, not lost access.
      if (deny(e, missing: discovering || originalApi)) return;
      if (shopping == null) {
        notice = says.notRefreshed;
      } else {
        stale = true;
      }
    } finally {
      if (mounted) {
        setState(() => busy = reading = false);
        if (refreshAgain) unawaited(refresh(message: message, now: now));
      }
    }
  }

  /// Who can be given a weekly task of the open list.
  Map<String, String> get helpers {
    final list = openList;
    if (list == null || !isChosen(list) || list.people == null) return names;
    final users = {list.owner, widget.ctx.session.accountId, ...list.people!};
    return {
      for (final MapEntry(:key, :value) in names.entries)
        if (users.contains(key)) key: value,
    };
  }

  /// Without an answer, the page does not offer to leave a list.
  Future<void> learnShares() async {
    if (!lists.any(ofOther)) {
      shares = {};
      return;
    }
    try {
      shares = {
        await for (final share in CoreApi(
          widget.api,
        ).listSharesAll(subject: 'me'))
          if (share.subject == widget.ctx.session.accountId)
            share.object.id: share.id,
      };
    } on Object {
      // The next refresh asks again.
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
        !(error.status == 403 || missing && error.status == 404)) {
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
    shares = {};
    waiting = null;
    clearDraft();
    ticks.drop();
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
    String? Function(_TasksState page, Object? result)? done,
    String? gone,
  }) {
    if (busy || retry != null || shopping == null) return;

    unawaited(
      send((
        path: path,
        body: body,
        method: method,
        query: query,
        key: newKey(),
        started: DateTime.now(),
        add: add,
        edit: edit,
        item: item,
        chore: chore,
        list: list,
        keep: keep,
        done: done,
        gone: gone,
      )),
    );
  }

  static String newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }

  static bool isTooOld(DateTime started) =>
      DateTime.now().difference(started) >= const Duration(hours: 24);

  Future<void> send(_Change change) async {
    final (
      :path,
      :body,
      :method,
      :query,
      :key,
      :started,
      :add,
      :edit,
      :item,
      :chore,
      :list,
      :keep,
      :done,
      :gone,
    ) = change;
    final request = switch (method) {
      'put' => widget.api.put<Object?>,
      'delete' => widget.api.delete<Object?>,
      _ => widget.api.post<Object?>,
    };
    if (busy || denied) return;
    setState(() {
      busy = true;
      waiting = null;
      notice = null;
      changed = null;
      undo = null;
    });
    if (isTooOld(started)) {
      busy = false;
      clearDraft();
      endEdit();
      endTask();
      await refresh(message: says.retryExpired);
      return;
    }
    String? message;
    var conflicted = false;
    final typing = add && labelFocus.hasFocus;
    try {
      final result = await request(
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
      message = done?.call(this, result);
    } catch (e) {
      if (!mounted) return;
      // A refused change can be about a list of somebody else. The next read tells.
      final partly = e is StubeProblem && e.status == 403 && lists.any(ofOther);
      if (!partly && deny(e)) {
        setState(() => busy = false);
        return;
      }
      if (partly) {
        message = share.notAllowed;
        endTask();
        endEdit();
        // A server that does not know a path may answer 405.
      } else if (e is StubeProblem && const {404, 405}.contains(e.status)) {
        message = gone ?? says.taskGone;
        endTask();
        endEdit();
      } else if (e is StubeProblem &&
          e.type == 'urn:stube:problem:tasks:list-not-empty') {
        message = says.listNotEmpty;
        endEdit();
      } else if (e is StubeProblem && e.status == 400) {
        final reason = edit == null ? null : reasonOf(e);
        message = reason != null
            ? says.nameRefused(reason)
            : isAbout(e, '/assignee')
            ? share.cannotDoTask
            : says.checkDetails;
      } else if (e is StubeProblem && e.status == 507) {
        message = says.tooManyLists;
      } else {
        conflicted = e is StubeProblem && e.status == 409;
        waiting = change;
        message = says.unconfirmed;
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
      waiting = null;
      if (keep && latest != null) {
        notice = null;
        task = latest;
        changed = says.taskChanged(described(latest));
      } else if (keep && nowList != null) {
        notice = null;
        original = nowList;
        changed = listChanged(nowList);
      } else {
        endTask();
        if (list != null) endEdit();
        notice = says.listChanged;
      }
    });
  }

  /// What the server says about a name that it refused.
  String? reasonOf(StubeProblem problem) =>
      switch (problem.extensions['errors']) {
        [{'detail': final String detail}, ...] => detail,
        _ => null,
      };

  bool isAbout(StubeProblem problem, String field) =>
      switch (problem.extensions['errors']) {
        [{'pointer': final String pointer}, ...] => pointer == field,
        _ => false,
      };

  String listChanged(_ListInfo list) => says.listRenamed(nameOf(list));

  String described(Object row) => row is ShoppingItem
      ? says.describeTask(row.label, done: row.checked)
      : says.describeWeekly(
          (row as WeeklyChore).title,
          mine ? null : names[row.assignee] ?? says.unassigned,
          row.dueOn,
        );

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
        taskAssignee = mine || helpers.containsKey(row.assignee)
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
      setState(() => notice = says.enterTask(weekly: weeklyTask, who: !mine));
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
      done: (page, _) {
        page.endTask();
        return null;
      },
    );
  }

  static String? Function(_TasksState, Object?) removed(
    String text,
    String label,
  ) => (page, result) {
    page
      ..endTask()
      ..undo = (
        text: text,
        label: label,
        deletion: (result! as Map<String, dynamic>)['deletion_id'] as String,
        list: page.selected,
      );
    return null;
  };

  void tick(Object row) {
    if (busy && !reading || ticks.holds(idOf(row))) return;
    notice = null;
    changed = null;
    undo = null;
    ticks.press(row);
  }

  Future<Object> sendTick(Object row, String key) => row is ShoppingItem
      ? widget.api.put(
          '/api/tasks/v1/shopping/${row.id}/checked',
          body: {'checked': !row.checked, 'revision': row.revision},
          idempotencyKey: key,
          decode: (json) => ShoppingItem.fromJson(json as Map<String, dynamic>),
        )
      : widget.api.post(
          '/api/tasks/v1/chores/${idOf(row)}/complete',
          body: {
            'due_on': (row as WeeklyChore).dueOn,
            'take_over': row.assignee == null,
          },
          idempotencyKey: key,
          decode: (json) => WeeklyChore.fromJson(json as Map<String, dynamic>),
        );

  /// Why the server refused a tick. Null when nobody knows what happened.
  String? whyNot(Object row, Object error) {
    if (error is! StubeProblem) return null;
    // A refused change can be about a list of somebody else. The next read tells.
    if (mounted && !lists.any(ofOther)) deny(error);
    return switch (error.status) {
      403 => share.notAllowed,
      404 || 405 => says.taskGone,
      409 => says.listChanged,
      400 when isAbout(error, '/assignee') => share.cannotDoTask,
      400 => says.checkDetails,
      _ => null,
    };
  }

  void retryTick() {
    // A second tap can come before the button is gone.
    final lost = ticks.lost;
    if (lost == null) return;
    if (!isTooOld(lost.started)) return ticks.retry();
    ticks.drop();
    unawaited(refresh(message: says.retryExpired));
  }

  String nameOfTask(Object row) =>
      row is ShoppingItem ? row.label : (row as WeeklyChore).title;

  String checkWord(ShoppingItem item) => says.check(done: item.checked);
  String completeWord(WeeklyChore chore) =>
      says.complete(takeOver: chore.assignee == null);
  String get editListWord => says.editList(renameOnly: !corrections);

  /// One form at a time: nothing else changes while a task is open.
  bool get idle => free && !ticks.moving;

  /// Whether another list can open, also while ticks are on their way.
  bool get free => !busy && retry == null && task == null;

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
    label: says.actionsFor(
      row is ShoppingItem ? row.label : (row as WeeklyChore).title,
    ),
    hold: true,
    controls: true,
    actions: () => [
      if (idle && !looks) ...[
        if (row is ShoppingItem) ...[
          // Its own app alone knows when it comes back.
          if (row.repeatsOnPhone != true)
            action(checkWord(row), () => tick(row)),
        ] else if (row is WeeklyChore && row.repeatsOnPhone != true)
          action(completeWord(row), () => tick(row)),
        if (corrections) ...[
          action(says.edit(), () => beginTask(row)),
          if (canMove) action(says.moveTo, () => unawaited(moveTask(row))),
          action(says.delete, () => deleteTask(row), destructive: true),
        ],
      ],
    ],
    child: child,
  );

  /// The private list keeps its name, and one of somebody else is theirs to name.
  bool canName(_ListInfo list) => !isFixed(list) && !ofOther(list);

  Future<void> shareList(_ListInfo list) async {
    final navigator = Navigator.of(context);
    final route = MaterialPageRoute<void>(
      builder: (_) => StubeTranslated(
        child: TaskSharePage(
          api: widget.api,
          object: objectOf(list),
          name: list.name,
          tasks: () async {
            final now = <_ListInfo>[];
            await readLists(now);
            return now.where((row) => row.id == list.id).firstOrNull?.tasks;
          },
          account: widget.ctx.session.accountId,
          household: widget.ctx.session.householdId,
        ),
      ),
    );
    // The page goes with the module, as when the sign-in ended.
    unawaited(
      widget.ctx.disposed.then((_) {
        if (route.isActive) navigator.removeRoute(route);
      }),
    );
    await navigator.push(route);
    if (mounted) await refresh();
  }

  /// Ends the share that names this person. Only the owner can give the list back.
  Future<void> leaveList(_ListInfo list, String id) async {
    final agreed = await showStubeDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(share.leaveQuestion(list.name)),
        content: Text(
          share.leaveEffect(
            names[list.owner],
            keep: !isChosen(list),
            ownerless: ownerless(list),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(says.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(share.leave),
          ),
        ],
      ),
    );
    if (agreed != true || !mounted || !idle) return;
    setState(() {
      busy = true;
      notice = null;
    });
    var message = share.left(list.name);
    try {
      await SharingClient(widget.api).end(id);
    } on Object {
      message = says.unconfirmed;
    }
    if (!mounted) return;
    busy = false;
    // Its tasks go before the next read, which starts at the first list.
    if (message != says.unconfirmed && isChosen(list) && selected == list.id) {
      selected = null;
      dropRows();
    }
    await refresh(message: message);
  }

  /// Makes the person the owner of a list whose owner has left.
  Future<void> takeOver(_ListInfo list) async {
    final agreed = await showStubeDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(share.takeOverQuestion(list.name)),
        content: Text(share.takeOverEffect(change: list.canChange)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(says.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(share.takeOver),
          ),
        ],
      ),
    );
    if (agreed != true || !mounted || !idle) return;
    setState(() {
      busy = true;
      notice = null;
    });
    var message = share.tookOver(list.name);
    try {
      await TasksApi(widget.api).takeOverTaskList(id: list.id);
    } on Object catch (e) {
      message = switch (e) {
        StubeProblem(status: 403 || 404) => share.notAllowed,
        StubeProblem(status: 409) => share.hasOwner,
        StubeProblem(status: 507) => says.tooManyLists,
        _ => says.unconfirmed,
      };
    }
    if (!mounted) return;
    busy = false;
    await refresh(message: message);
  }

  /// Gives the open list its menu. The private one has nothing to offer.
  Widget listMenu(_ListInfo? list, Widget child) => StubeItemMenu(
    label: says.actionsFor(list == null ? '' : nameOf(list)),
    hold: true,
    controls: true,
    actions: () => [
      if (idle && list != null) ...[
        if (canShare(list))
          action(share.share, () => unawaited(shareList(list))),
        if (list.canTakeOver)
          action(share.takeOver, () => unawaited(takeOver(list))),
        if (canName(list)) action(editListWord, () => beginEdit(_Edit.rename)),
        if (canName(list) && list.deletable == true)
          action(says.deleteList, () => removeList(list), destructive: true),
        if (shares[objectOf(list)] case final id?)
          action(
            share.leave,
            () => unawaited(leaveList(list, id)),
            destructive: true,
          ),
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
      done: removed(says.deletedTask(name), says.undoDelete),
    );
  }

  bool hasPhoneNotes(Object row) =>
      (row is ShoppingItem
          ? row.hasPhoneNotes
          : (row as WeeklyChore).hasPhoneNotes) ==
      true;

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
      setState(() => notice = says.saveBeforeMove);
      return;
    }
    final to = await showStubeChoiceSheet<_ListInfo, _ListInfo>(
      context: context,
      title: says.moveTo,
      choices: [
        ...lists.where(isOwn),
        ...lists.where(isChosen),
        ...lists.where((row) => !isOwn(row) && !isChosen(row)),
      ].where((list) => list.id != selected && list.canChange).toList(),
      labelOf: nameOf,
      row: (context, list) => ListTile(
        leading: isOwn(list)
            ? StubeIcon('lock', semanticLabel: says.onlyYou)
            : StubeIcon(
                isChosen(list) ? 'people' : 'household',
                semanticLabel: isChosen(list) ? peopleOf(list) : says.household,
              ),
        title: Text(nameOf(list)),
        onTap: () => Navigator.pop(context, list),
      ),
    );
    if (to == null || !mounted || task != form) return;
    final name = row is ShoppingItem ? row.label : (row as WeeklyChore).title;
    // The person of a weekly task has to be able to use the new list.
    final becomesMine =
        row is WeeklyChore &&
        !mine &&
        row.assignee != widget.ctx.session.accountId &&
        (row.assignee == null ||
            isOwn(to) ||
            isChosen(to) && ![to.owner, ...?to.people].contains(row.assignee));
    final from = openList;
    final chosen = isChosen(to) || from != null && isChosen(from);
    if (isOwn(to) != mine || chosen || becomesMine) {
      final agreed = await showStubeDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(says.moveQuestion(name, nameOf(to))),
          content: Text(
            [
              if (isOwn(to))
                says.moveHides
              else if (isChosen(to)) ...[
                share.moveShows(peopleOf(to)),
                if (!mine) share.moveHidesForOthers,
              ] else if (mine || chosen)
                to.kind == 'added' ? share.moveShows(null) : says.moveShows,
              if ((mine || chosen) && !isOwn(to) && hasPhoneNotes(row))
                says.moveNotes,
              if (becomesMine) says.becomesYours,
            ].join(' '),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(says.cancel),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(says.moveConfirm(nameOf(to))),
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
      gone: says.taskOrListGone,
      done: (page, _) {
        page.endTask();
        return page.says.moved(name, page.nameOf(to));
      },
    );
  }

  void clearCompleted() {
    write(
      'shopping/clear-completed',
      {'list_id': ?selected},
      gone: says.listGone,
      done: (page, result) {
        // Others may have changed the list since this screen read it.
        final count = (result! as Map<String, dynamic>)['count'] as int;
        if (count == 0) return page.says.nothingToClear;
        return removed(page.says.cleared(count), page.says.undoClear)(
          page,
          result,
        );
      },
    );
  }

  /// An added list goes with its tasks, so the person agrees first.
  Future<void> removeList(_ListInfo list) async {
    if (list.kind == 'added') {
      final agreed = await showStubeDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(says.deleteListQuestion(list.name)),
          content: Text(
            [
              says.deleteListEffect(list.tasks),
              if (!isOwn(list)) share.deleteForOthers,
            ].join(' '),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(says.cancel),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(says.deleteList),
            ),
          ],
        ),
      );
      if (agreed != true || !mounted) return;
    }
    deleteList(list);
  }

  Future<void> restoreList() async {
    final list = await showStubeChoiceSheet<_ListInfo, _ListInfo>(
      context: context,
      title: says.deletedLists,
      choices: deleted,
      labelOf: nameOf,
      row: (context, list) => _ActionTile(
        title: Text(list.name),
        subtitle: inDeviceLocale(
          Builder(
            builder: (context) => Text(
              says.restorable(
                list.tasks,
                MaterialLocalizations.of(context)
                    .formatShortDate(list.until!.toLocal()),
              ),
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, list),
            child: Text(
              says.restore(),
              semanticsLabel: says.restore(list.name),
            ),
          ),
        ],
      ),
    );
    if (list == null || !mounted) return;
    write(
      'lists/${list.id}/restore',
      null,
      gone: says.notRestorable(list.name),
      done: (page, _) {
        page
          ..clearDraft()
          ..selected = list.id;
        return page.says.restored(list.name);
      },
    );
  }

  /// What to call a deletion. Only clearing completed tasks removes several.
  String deletionName(RecentDeletion row) => row.count == 1
      ? row.names.firstOrNull ?? ''
      : says.completedTasks(row.count);

  /// Opens the page that connects a phone to the lists.
  Future<void> connectPhone() async {
    try {
      await widget.ctx.openModule(
        'system:settings',
        path: '/app-passwords?connect=tasks',
      );
    } on UnsupportedError {
      if (mounted) setState(() => notice = says.connectUnknown);
    }
  }

  /// Offers what was deleted from the open list, also on a phone.
  Future<void> restoreRecent() async {
    final list = selected;
    if (list == null) return;
    setState(() {
      busy = true;
      notice = null;
    });
    final List<RecentDeletion> found;
    try {
      found = await TasksApi(widget.api)
          .listTaskDeletionsAll(id: list)
          .toList();
    } catch (e) {
      if (!mounted) return;
      if (deny(e)) {
        setState(() => busy = false);
        return;
      }
      busy = false;
      // The list is gone, which the refresh says, or the server is older.
      final unknown = e is StubeProblem && const {404, 405}.contains(e.status);
      await refresh(
        message: unknown ? says.recentUnknown : says.recentNotLoaded,
      );
      return;
    }
    if (!mounted) return;
    setState(() => busy = false);
    if (refreshAgain) await refresh();
    if (!mounted || selected != list) return;
    final row = await showStubeChoiceSheet<RecentDeletion, RecentDeletion>(
      context: context,
      title: says.recentlyDeleted,
      choices: found,
      labelOf: deletionName,
      emptyMessage: says.nothingDeleted,
      row: (context, row) => _ActionTile(
        title: Text(deletionName(row)),
        subtitle: inDeviceLocale(
          Builder(
            builder: (context) => Text(
              says.recentUntil(
                row.count == 1 ? const [] : row.names,
                row.count,
                MaterialLocalizations.of(context)
                    .formatShortDate(row.restorableUntil.toLocal()),
              ),
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, row),
            child: Text(
              says.restore(),
              semanticsLabel: says.restore(deletionName(row)),
            ),
          ),
        ],
      ),
    );
    if (row == null || !mounted || selected != list) return;
    write(
      'deletions/${row.id}/restore',
      null,
      gone: says.notRestorable(deletionName(row)),
      done: (page, _) => page.says.recentRestored(page.deletionName(row)),
    );
  }

  void deleteList(_ListInfo list) {
    write(
      'lists/${list.id}',
      null,
      method: 'delete',
      list: list,
      query: {'revision': '${list.revision}'},
      gone: says.listAlreadyGone,
      done: (page, _) {
        page
          ..endEdit()
          ..clearDraft()
          ..selected = null;
        return page.says.listDeleted(
          list.name,
          restorable: list.kind == 'added',
        );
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
      listName.text = switch (original) {
        final list? => nameOf(list),
        null => '',
      };
      onlyMe = true;
    });
  }

  void saveName() {
    final name = listName.text.trim();
    if (name.isEmpty || name.runes.length > 80) {
      setState(() => notice = says.enterListName);
      return;
    }
    final row = original;
    // Saved as shown. A first list keeps its stored name behind the German one.
    if (row != null && name == nameOf(row)) {
      setState(() {
        notice = null;
        endEdit();
      });
      return;
    }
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
      gone: says.listAlreadyGone,
    );
  }

  void addMany() {
    final tasks = pastedTasks(label.text);
    if (tasks.isEmpty || pastedRefusal(says, tasks) != null) return;
    write(
      'shopping/batch',
      {'labels': tasks, 'list_id': ?selected},
      add: true,
      gone: says.nothingAdded,
    );
  }

  void add() {
    final text = label.text.trim();
    final assignee = mine ? widget.ctx.session.accountId : this.assignee;
    final date = due?.toIso8601String().substring(0, 10);
    if (text.isEmpty || weekly && (assignee == null || date == null)) {
      setState(() => notice = says.enterTask(weekly: weekly, who: !mine));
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

  // A date and its picker follow the device: its region, or its language on an English page.
  Widget inDeviceLocale(Widget child) => Builder(
    builder: (context) {
      final device = View.of(context).platformDispatcher.locale;
      final page = StubeTranslated.languageOf(this.context);
      final follows =
          page == StubeLanguage.english ||
          device.languageCode == page.locale.languageCode;
      return Localizations.override(
        context: context,
        locale:
            follows && GlobalMaterialLocalizations.delegate.isSupported(device)
            ? device
            : page.locale,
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
      currentDate: now,
      firstDate: current != null && current.isBefore(first) ? current : first,
      lastDate: current != null && current.isAfter(last) ? current : last,
      barrierLabel: StubeTranslated.materialOf(context)
          .modalBarrierDismissLabel,
      builder: (_, child) => inDeviceLocale(child!),
    );
    if (picked != null && mounted) setState(() => use(picked));
  }

  bool get wide => StubeScaffold.isWide(context);

  /// [button] as wide as the page on a phone, and as its words beside the rail.
  Widget ownWidth(Widget button) => wide
      ? Align(alignment: AlignmentDirectional.centerStart, child: button)
      : button;

  Widget dateButton(
    DateTime? value,
    VoidCallback? onPressed, {
    bool first = false,
  }) => inDeviceLocale(
    ownWidth(
      Builder(
        builder: (context) => OutlinedButton(
          onPressed: onPressed,
          child: Text(
            says.dueDate(
              value == null
                  ? null
                  : MaterialLocalizations.of(context).formatFullDate(value),
              first: first,
            ),
          ),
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
          hint: Text(says.assignedTo),
          isExpanded: true,
          items: [
            for (final m in helpers.entries)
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
        DropdownMenuItem(value: row.id, child: Text(nameOf(row)));
    DropdownMenuItem<String> heading(String text) => DropdownMenuItem(
      enabled: false,
      child: Semantics(
        header: true,
        child: Text(text, style: Theme.of(context).textTheme.labelMedium),
      ),
    );
    final own = lists.where(isOwn);
    final chosen = lists.where(isChosen);
    final shared = lists.where((row) => !isOwn(row) && !isChosen(row));
    final groups = own.isNotEmpty || chosen.isNotEmpty;
    return [
      if (own.isNotEmpty) heading(says.onlyYou),
      ...own.map(choice),
      if (chosen.isNotEmpty) heading(share.someLists),
      ...chosen.map(choice),
      if (groups && shared.isNotEmpty) heading(says.sharedLists),
      ...shared.map(choice),
    ];
  }

  /// Who sees the open list, in a few words that open the sentence, and the button to share it.
  Widget audience(StubeTokens tokens, _ListInfo? chosen) {
    // An older server makes a new list for the household, whatever list is open.
    final making = editing == _Edit.create;
    final only = mine && !making;
    final list = making ? null : openList;
    final all = list == null || !isChosen(list);
    // What a person has to know about a list of somebody else stays in sight.
    final foreign = list != null && (ownerless(list) || ofOther(list));
    final short = !wide && !foreign && !making;
    final large = stubeLargeText(context);
    final theme = Theme.of(context);
    final quiet = theme.colorScheme.onSurfaceVariant;
    final words = theme.textTheme.bodyMedium!.copyWith(color: quiet);
    final icon = StubeIcon(
      only
          ? 'lock'
          : all
          ? 'household'
          : 'people',
      color: quiet,
    );
    final sentence = list != null && ownerless(list)
        ? share.ownerLeft(change: list.canChange, take: list.canTakeOver)
        : list != null && ofOther(list)
        ? share.sharedBy(names[list.owner], change: list.canChange, all: all)
        : list != null && !only && list.kind == 'added'
        ? share.sharedWith(all ? null : peopleOf(list))
        : says.audience(onlyYou: only);
    final open = short && told == list?.id;
    final button = editing != null || chosen == null
        ? null
        : canShare(chosen)
        ? TextButton(
            onPressed: idle ? () => unawaited(shareList(chosen)) : null,
            child: Text(share.share),
          )
        : chosen.canTakeOver
        ? TextButton(
            onPressed: idle ? () => unawaited(takeOver(chosen)) : null,
            child: Text(share.takeOver),
          )
        : null;
    return Padding(
      // The name of the field moves up over its edge.
      padding: EdgeInsets.only(top: tokens.space2, bottom: tokens.space3),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: short
                    ? Semantics(
                        button: true,
                        expanded: open,
                        hint: open ? null : sentence,
                        child: InkWell(
                          onTap: () =>
                              setState(() => told = open ? null : list?.id),
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(
                              minHeight: kMinInteractiveDimension,
                            ),
                            child: Row(
                              children: [
                                icon,
                                SizedBox(width: tokens.space2),
                                Flexible(
                                  child: Text(
                                    only
                                        ? says.onlyYou
                                        : all
                                        ? says.sharedLists
                                        : share.someLists,
                                    style: words,
                                  ),
                                ),
                                StubeIcon(
                                  open ? 'chevron-up' : 'chevron-down',
                                  color: quiet,
                                ),
                              ],
                            ),
                          ),
                        ),
                      )
                    : Row(
                        children: [
                          icon,
                          SizedBox(width: tokens.space2),
                          Expanded(child: Text(sentence, style: words)),
                        ],
                      ),
              ),
              if (!large) ?button,
            ],
          ),
          if (open) Text(sentence, style: words),
          if (large) ?button,
        ],
      ),
    );
  }

  /// What is about the whole list and is used now and then.
  Widget moreButton(_ListInfo? list) {
    final danger = Theme.of(context).colorScheme.error;
    PopupMenuItem<VoidCallback> entry(
      String label,
      VoidCallback run, {
      bool Function()? can,
      Color? color,
    }) => PopupMenuItem(
      // The menu can still be open when a change starts or the page is gone.
      value: () {
        if (mounted && (can?.call() ?? idle)) run();
      },
      enabled: can?.call() ?? idle,
      child: Text(label, style: TextStyle(color: color)),
    );
    return PopupMenuButton<VoidCallback>(
      icon: const StubeIcon('more'),
      tooltip: StubeTexts.ofScreen(context).moreActions,
      onSelected: (run) => run(),
      itemBuilder: (_) => [
        // A guest makes no list for the household.
        if (lists.any((list) => !isFixed(list) && list.kind != 'added'))
          entry(says.newList, () => beginEdit(_Edit.create)),
        if (list == null || canName(list))
          entry(editListWord, () => beginEdit(_Edit.rename)),
        entry(says.refresh, () => unawaited(refresh()), can: () => !busy),
        if (corrections && !looks)
          entry(says.recentlyDeleted, () => unawaited(restoreRecent())),
        if (deleted.isNotEmpty)
          entry(says.deletedLists, () => unawaited(restoreList())),
        entry(says.connectPhone, () => unawaited(connectPhone())),
        if (list != null)
          if (shares[objectOf(list)] case final id?) ...[
            const PopupMenuDivider(),
            entry(
              share.leave,
              () => unawaited(leaveList(list, id)),
              color: danger,
            ),
          ],
      ],
    );
  }

  Widget whoSeesIt(StubeTokens tokens, bool enabled) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SizedBox(height: tokens.space4),
      Semantics(
        header: true,
        child: Text(
          says.whoSeesIt,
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
              title: Text(says.onlyYou),
            ),
            RadioListTile<bool>(
              value: false,
              enabled: enabled,
              title: Text(says.everyone),
              subtitle: Text(says.everyoneMeaning),
            ),
          ],
        ),
      ),
    ],
  );

  /// The field for a new task, or for several pasted ones. What else a task can have shows while
  /// somebody uses it.
  Widget addForm(
    StubeTokens tokens,
    bool enabled,
    List<String> lines,
    String? refusal,
  ) {
    final large = stubeLargeText(context);
    final used = adding || weekly || label.text.trim().isNotEmpty;
    final field = TextField(
      key: labelField,
      controller: label,
      focusNode: labelFocus,
      enabled: enabled,
      minLines: many ? 4 : 1,
      maxLines: many ? 8 : null,
      // Several lines are allowed for pasting. Enter adds a single task.
      keyboardType: many ? TextInputType.multiline : TextInputType.text,
      textInputAction: many ? TextInputAction.newline : TextInputAction.done,
      inputFormatters: [
        if (!many && !originalApi) const PastedTasksFormatter(),
      ],
      decoration: InputDecoration(
        labelText: says.task(many: many),
        errorText: refusal,
        errorMaxLines: 3,
      ),
      onChanged: (text) => setState(() {
        if (many || text.contains('\n')) {
          many = true;
          weekly = false;
        }
      }),
      onEditingComplete: many ? null : () {},
      onSubmitted: many || !idle ? null : (_) => add(),
    );
    final button = FilledButton(
      onPressed: idle && label.text.trim().isNotEmpty ? add : null,
      child: Text(says.add()),
    );
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (focused) => setState(() => adding = focused),
      // A tap on what belongs to the field does not take it the focus.
      child: TextFieldTapRegion(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: tokens.space2,
          children: [
            if (many || large)
              field
            else
              Row(
                spacing: tokens.space2,
                children: [
                  Expanded(child: field),
                  button,
                ],
              ),
            if (!many && used && large)
              // A chip cuts off the second line of words that fit it only without its padding.
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                controlAffinity: ListTileControlAffinity.leading,
                title: Text(says.repeatWeekly),
                value: weekly,
                enabled: enabled,
                onChanged: (value) => setState(() => weekly = value!),
              )
            else if (!many && used)
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: ChoiceChip(
                  label: ChipLabel(says.repeatWeekly),
                  selected: weekly,
                  onSelected: enabled
                      ? (value) => setState(() => weekly = value)
                      : null,
                ),
              ),
            if (weekly && !many) ...[
              dateButton(
                due,
                enabled
                    ? () => unawaited(pickDue(due, (day) => due = day))
                    : null,
                first: true,
              ),
              if (!mine)
                assigneePicker(
                  assignee,
                  enabled ? (value) => setState(() => assignee = value) : null,
                ),
            ],
            if (many)
              Wrap(
                spacing: tokens.space2,
                alignment: WrapAlignment.end,
                children: [
                  TextButton(
                    onPressed: enabled ? () => setState(clearDraft) : null,
                    child: Text(says.cancel),
                  ),
                  FilledButton(
                    onPressed: idle && lines.isNotEmpty && refusal == null
                        ? addMany
                        : null,
                    child: Text(says.add(lines.length)),
                  ),
                ],
              )
            else if (large && used)
              button,
            const SizedBox(),
          ],
        ),
      ),
    );
  }

  Widget conflictNote() => Semantics(liveRegion: true, child: Text(changed!));

  /// Only the phone can change the name and date of a week that differs.
  bool get heldByPhone => switch (task) {
    WeeklyChore(:final repeatsOnPhone) => repeatsOnPhone == true,
    _ => false,
  };

  Widget taskForm(bool enabled) => Column(
    key: ValueKey('edit-${idOf(task!)}'),
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (changed != null) conflictNote(),
      TextField(
        controller: taskName,
        enabled: enabled && !heldByPhone,
        autofocus: true,
        decoration: InputDecoration(labelText: says.name),
      ),
      if (task is WeeklyChore) ...[
        dateButton(
          taskDue,
          enabled && !heldByPhone
              ? () => unawaited(pickDue(taskDue, (day) => taskDue = day))
              : null,
        ),
        if (heldByPhone) Text(says.editOnPhone),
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
            child: Text(says.delete),
          ),
          if (canMove)
            TextButton(
              onPressed: enabled ? () => unawaited(moveTask(task!)) : null,
              child: Text(says.moveTo),
            ),
          TextButton(
            // Retry would still send what a closed form showed.
            onPressed: enabled
                ? () => setState(() {
                    endTask();
                    notice = null;
                  })
                : null,
            child: Text(says.cancel),
          ),
          FilledButton(
            onPressed: enabled ? saveTask : null,
            child: Text(says.save),
          ),
        ],
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    reportPage();
    if (denied) {
      return ModuleStatusPage(
        title: says.unavailable,
        description: says.unavailableMeaning,
        actions: [
          ModuleTryAgain(
            label: says.tryAgain,
            onPressed: () => unawaited(refresh()),
          ),
        ],
      );
    }
    final items = shopping;
    if (items == null && busy) {
      return StubeLoading(label: says.loading);
    }
    final enabled = !busy && retry == null && !ticks.moving;
    final idle = this.idle;
    final undoable = undo?.list == selected ? undo : null;
    // Said once no more ticks are on their way, as it moves the rows.
    final refused = ticks.moving ? const <Never>[] : ticks.refused.values;
    final chosen = lists.where((row) => row.id == selected).firstOrNull;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final lines = many ? pastedTasks(label.text) : const <String>[];
    final refusal = pastedRefusal(says, lines);
    Widget more(Object row, String name) => IconButton(
      icon: const StubeIcon('more'),
      tooltip: says.edit(name),
      onPressed: idle ? () => beginTask(row) : null,
    );
    bool open(String id) => task != null && idOf(task!) == id;
    bool completed(ShoppingItem item) =>
        open(item.id) ? taskDone : item.checked;
    List<Widget> inset(List<Widget> children) => [
      for (final child in children)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: _TaskRow.reach),
          child: child,
        ),
    ];
    Widget rowOf(Object row) {
      final id = idOf(row);
      if (open(id)) return inset([taskForm(enabled)]).single;
      final item = row is ShoppingItem ? row : null;
      final chore = row is WeeklyChore ? row : null;
      final name = nameOfTask(row);
      final done = item?.checked ?? false;
      final onPhone = (item?.repeatsOnPhone ?? chore?.repeatsOnPhone) == true;
      final takeOver = chore != null && chore.assignee == null;
      return findable(
        id,
        taskMenu(
          row,
          _TaskRow(
            name: name,
            nameKey: id == found ? foundTitle : null,
            done: done,
            details: [
              if (chore != null)
                TextSpan(
                  text: [
                    says.weekly,
                    if (!mine) names[chore.assignee] ?? says.unassigned,
                    '',
                  ].join(' · '),
                  children: [
                    dueWords(
                      chore.dueOn,
                      now: now,
                      says: says,
                      dates: MaterialLocalizations.of(context),
                      theme: Theme.of(context),
                    ),
                  ],
                ),
              if (onPhone && (item != null || !looks))
                TextSpan(text: says.onPhone(done: done))
              else if (takeOver && !looks)
                TextSpan(text: says.takes),
            ],
            box: looks
                ? null
                : Checkbox(
                    semanticLabel: says.completeNamed(name, takeOver: takeOver),
                    visualDensity: VisualDensity.standard,
                    materialTapTargetSize: MaterialTapTargetSize.padded,
                    value: ticks.shows(id) ?? done,
                    // While another change is sent, the boxes wait without turning grey.
                    onChanged:
                        onPhone || stale || waiting != null || task != null
                        ? null
                        : (_) => tick(row),
                  ),
            more: corrections && !looks ? more(row, name) : null,
          ),
        ),
      );
    }

    Widget list(double gutter) => ListView(
      scrollCacheExtent: arriving
          ? const ScrollCacheExtent.pixels(100000)
          : null,
      // A row's box and button reach out of the column, so that what they draw ends with it.
      padding: EdgeInsets.symmetric(
        horizontal: gutter - _TaskRow.reach,
        vertical: tokens.space4,
      ),
      children: [
        if (items != null && !originalApi && editing == null)
          Padding(
            // Its button is above those of the tasks.
            padding: const EdgeInsetsDirectional.only(start: _TaskRow.reach),
            child: Row(
              children: [
                Expanded(
                  child: listMenu(
                    chosen,
                    readableChoice(
                      DropdownButton<String>(
                        icon: const StubeIcon('chevron-down'),
                        value: selected,
                        itemHeight: null,
                        isExpanded: true,
                        items: listChoices(),
                        onChanged: free
                            ? (id) {
                                if (id == null || id == selected) return;
                                selected = id;
                                clearDraft();
                                ticks.turn();
                                unawaited(refresh(now: true));
                              }
                            : null,
                      ),
                    ),
                  ),
                ),
                moreButton(chosen),
              ],
            ),
          ),
        ...inset([
          if (items == null || originalApi)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                onPressed: busy ? null : refresh,
                child: Text(says.refresh),
              ),
            ),
          // The form of a new list asks who sees it.
          if (items != null &&
              (lists.any(isOwn) || lists.any(isChosen)) &&
              !(adds && editing == _Edit.create))
            audience(tokens, chosen)
          else if (items != null && !originalApi && editing == null && !looks)
            // The name of the field moves up over its edge.
            SizedBox(height: tokens.space3),
          if (items != null && editing != null) ...[
            if (changed != null) conflictNote(),
            Padding(
              padding: EdgeInsets.symmetric(vertical: tokens.space2),
              child: TextField(
                controller: listName,
                enabled: enabled,
                autofocus: true,
                decoration: InputDecoration(labelText: says.listNameLabel),
                onSubmitted: enabled ? (_) => saveName() : null,
              ),
            ),
            if (adds && editing == _Edit.create) whoSeesIt(tokens, enabled),
            Wrap(
              children: [
                if (editing == _Edit.rename && chosen?.deletable == true)
                  TextButton(
                    onPressed: enabled ? () => removeList(chosen!) : null,
                    child: Text(says.deleteList),
                  ),
                TextButton(
                  onPressed: enabled
                      ? () => setState(() {
                          endEdit();
                          notice = null;
                        })
                      : null,
                  child: Text(says.cancel),
                ),
                FilledButton(
                  onPressed: enabled ? saveName : null,
                  child: Text(
                    editing == _Edit.create ? says.create : says.save,
                  ),
                ),
              ],
            ),
          ] else if (items != null) ...[
            if (!looks) addForm(tokens, enabled, lines, refusal),
          ],
        ]),
        if (items != null && editing == null) ...[
          for (final item in items)
            if (!completed(item)) rowOf(item),
          for (final chore in chores) rowOf(chore),
          if (items.any(completed)) ...[
            Padding(
              padding: EdgeInsets.fromLTRB(
                _TaskRow.reach,
                tokens.space4,
                _TaskRow.reach,
                tokens.space2,
              ),
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Semantics(
                    header: true,
                    child: Text(
                      says.completed,
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                  ),
                  if (corrections && !looks)
                    TextButton(
                      onPressed: idle ? clearCompleted : null,
                      child: Text(says.clearCompleted),
                    ),
                ],
              ),
            ),
            for (final item in items)
              if (completed(item)) rowOf(item),
          ],
        ],
      ],
    );
    // Status sits outside the scroll view, so it shows at any scroll position.
    final page = LayoutBuilder(
      builder: (context, bounds) {
        final gutter = StubeReadable.gutter(
          context,
          bounds.maxWidth,
          least: tokens.space4,
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              height: tokens.space1,
              child: busy || ticks.moving
                  ? LinearProgressIndicator(semanticsLabel: says.updating)
                  : null,
            ),
            if (stale ||
                notice != null ||
                retry != null ||
                undoable != null ||
                refused.isNotEmpty)
              Padding(
                padding: EdgeInsets.symmetric(horizontal: gutter),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (stale)
                      Semantics(
                        liveRegion: true,
                        child: StubeMessageBlock.error(message: says.stale),
                      ),
                    if (notice != null)
                      Semantics(liveRegion: true, child: Text(notice!)),
                    for (final (:row, :why) in refused)
                      Semantics(
                        liveRegion: true,
                        child: Text(says.tickRefused(nameOfTask(row), why)),
                      ),
                    if (ticks.lost case final lost?)
                      Semantics(
                        liveRegion: true,
                        child: Text(
                          says.tickLost(nameOfTask(lost.row), ticks.waiting),
                        ),
                      ),
                    if (undoable != null)
                      Wrap(
                        crossAxisAlignment: WrapCrossAlignment.center,
                        spacing: tokens.space2,
                        children: [
                          Semantics(
                            liveRegion: true,
                            child: Text(undoable.text),
                          ),
                          TextButton(
                            onPressed: idle
                                ? () => write(
                                    'deletions/${undoable.deletion}/restore',
                                    null,
                                    gone: says.undoGone,
                                  )
                                : null,
                            child: Text(undoable.label),
                          ),
                        ],
                      ),
                    if (stale || retry != null)
                      FilledButton(
                        onPressed: retry ?? (busy ? null : refresh),
                        child: Text(says.retry),
                      ),
                  ],
                ),
              ),
            Expanded(child: list(gutter)),
          ],
        );
      },
    );
    return Listener(
      onPointerDown: (_) => unmark(),
      child: Focus(
        canRequestFocus: false,
        onKeyEvent: (_, event) {
          // The key that opened the page may still be let go here.
          if (event is! KeyUpEvent) unmark();
          return KeyEventResult.ignored;
        },
        child: page,
      ),
    );
  }
}

/// A task: its box, its name on the line of the box with the details below, and its button.
class _TaskRow extends StatelessWidget {
  const _TaskRow({
    required this.name,
    required this.done,
    required this.details,
    this.nameKey,
    this.box,
    this.more,
  });

  /// How far the touch area of a box goes beyond what it draws.
  static const reach = (kMinInteractiveDimension - Checkbox.width) / 2;

  final String name;
  final Key? nameKey;
  final bool done;
  final List<TextSpan> details;
  final Widget? box;
  final Widget? more;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final quiet = theme.colorScheme.onSurfaceVariant;
    final style = theme.textTheme.bodyLarge!;
    final line = MediaQuery.textScalerOf(context)
        .scale(style.fontSize! * style.height!);
    // The name stands beside the box, however large it is.
    final above = max(0.0, (kMinInteractiveDimension - line) / 2);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        // Apart from the name, which has the actions of the menu.
        if (box != null)
          Semantics(container: true, child: box)
        else
          const SizedBox(width: reach),
        Expanded(
          child: Padding(
            padding: EdgeInsets.only(top: above, bottom: tokens.space2),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  name,
                  key: nameKey,
                  style: done
                      ? style.copyWith(
                          color: quiet,
                          decoration: TextDecoration.lineThrough,
                        )
                      : style,
                ),
                for (final detail in details)
                  Text.rich(
                    detail,
                    style: theme.textTheme.bodySmall!.copyWith(color: quiet),
                  ),
              ],
            ),
          ),
        ),
        ?more,
      ],
    );
  }
}

/// A row whose actions move below its words at large text sizes, where they
/// would leave the words no room.
class _ActionTile extends StatelessWidget {
  const _ActionTile({
    required this.title,
    required this.actions,
    this.subtitle,
  });

  final Widget title;
  final Widget? subtitle;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    if (MediaQuery.textScalerOf(context).scale(1) >= 1.5) {
      return ListTile(
        title: title,
        subtitle: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ?subtitle,
            Wrap(children: actions),
          ],
        ),
      );
    }
    return ListTile(
      title: title,
      subtitle: subtitle,
      trailing: Row(mainAxisSize: MainAxisSize.min, children: actions),
    );
  }
}

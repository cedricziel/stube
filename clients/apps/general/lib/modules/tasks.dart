import 'dart:async';
import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import 'module_status_page.dart';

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
      _Tasks(key: ObjectKey(ctx), api: ctx.api);
}

class _Tasks extends StatefulWidget {
  const _Tasks({required this.api, super.key});
  final host.StubeClient api;
  @override
  State<_Tasks> createState() => _TasksState();
}

typedef _ListInfo = ({String id, String name, int revision});

enum _Edit { create, rename }

class _TasksState extends State<_Tasks> {
  final listName = TextEditingController();
  List<_ListInfo> lists = [];
  bool originalApi = false;
  String? selected;
  _Edit? editing;
  _ListInfo? original;
  final label = TextEditingController();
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

  @override
  void initState() {
    super.initState();
    lifecycle = AppLifecycleListener(
      onResume: () {
        if (visible) unawaited(refresh());
      },
    );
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
    listName.dispose();
    label.dispose();
    super.dispose();
  }

  void clearDraft() {
    weekly = false;
    label.clear();
    due = null;
    assignee = null;
  }

  Future<void> discoverLists() async {
    if (originalApi) return;
    final available = <_ListInfo>[];
    try {
      await widget.api
          .pages(
            '/api/tasks/v1/lists',
            item: (value) {
              final row = value as Map<String, dynamic>;
              return (
                id: row['id'] as String,
                name: row['name'] as String,
                revision: row['revision'] as int,
              );
            },
          )
          .forEach(available.add);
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
    final id = selected ?? available.first.id;
    final current = available.singleWhere((row) => row.id == id);
    lists = available;
    selected = id;
    if (original != null && current.revision != original!.revision) {
      endEdit();
      retry = null;
      notice = 'The list changed. Check it again.';
    }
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
      if (loaded != selected) {
        shopping = null;
        chores = [];
        stale = false;
      }
      notice = message;
    });
    try {
      await discoverLists();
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
      final roster = await widget.api.get<HouseholdMembers>(
        '/api/v1/household/members',
        decode: (json) =>
            HouseholdMembers.fromJson(json as Map<String, dynamic>),
      );
      if (!mounted) return;
      final editors = roster.items.where(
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
      shopping = items;
      loaded = selected;
      stale = false;
      // A member can leave between the chore and roster reads.
      chores = [
        for (final row in weeklyRows)
          if (names.containsKey(row.assignee))
            row
          else
            WeeklyChore(
              id: row.id,
              title: row.title,
              dueOn: row.dueOn,
              assignee: null,
            ),
      ];
    } catch (e) {
      if (!mounted) return;
      if (deny(e)) return;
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

  bool deny(Object error) {
    if (error is! StubeProblem ||
        !const {401, 403, 404}.contains(error.status)) {
      return false;
    }
    denied = true;
    lists = [];
    selected = null;
    endEdit();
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
    Map<String, Object> body, {
    bool add = false,
    _Edit? edit,
    ShoppingItem? item,
    WeeklyChore? chore,
  }) {
    if (busy || retry != null || shopping == null) return;
    final random = Random.secure();
    final key = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    final started = DateTime.now();
    final send = item != null || edit == _Edit.rename
        ? widget.api.put<Object?>
        : widget.api.post<Object?>;
    Future<void> save() async {
      if (busy || denied) return;
      setState(() {
        busy = true;
        retry = null;
        notice = null;
      });
      if (DateTime.now().difference(started) >= const Duration(hours: 24)) {
        busy = false;
        clearDraft();
        endEdit();
        await refresh(
          message: 'Retry expired. Check the list before trying again.',
        );
        return;
      }
      String? message;
      try {
        final result = await send(
          '/api/tasks/v1/$path',
          body: body,
          idempotencyKey: key,
        );
        if (!mounted) return;
        if (edit != null) {
          selected = (result as Map<String, dynamic>)['id'] as String;
          if (edit == _Edit.create) clearDraft();
          endEdit();
        }
        if (add) clearDraft();
      } catch (e) {
        if (!mounted) return;
        if (deny(e)) {
          setState(() => busy = false);
          return;
        }
        if (e is StubeProblem && e.status == 400) {
          message = 'Check the details and try again.';
        } else {
          retry = save;
          message = 'Change unconfirmed.';
        }
      }
      busy = false;
      await refresh(message: message);
      // A 409 can also mean the first write still holds the key.
      if (!mounted || retry == null || shopping == null) return;
      if (item != null &&
              shopping!.any(
                (row) => row.id == item.id && row.revision != item.revision,
              ) ||
          chore != null &&
              chores.any(
                (row) =>
                    row.id == chore.id &&
                    (row.dueOn != chore.dueOn ||
                        row.assignee != chore.assignee),
              )) {
        setState(() {
          retry = null;
          notice = 'The list changed. Check it again.';
        });
      }
    }

    unawaited(save());
  }

  void endEdit() {
    original = null;
    editing = null;
    listName.clear();
  }

  void beginEdit(_Edit mode) {
    setState(() {
      editing = mode;
      notice = null;
      original = mode == _Edit.rename
          ? lists.singleWhere((row) => row.id == selected)
          : null;
      listName.text = original?.name ?? '';
    });
  }

  void saveName() {
    final name = listName.text.trim();
    if (name.isEmpty || name.runes.length > 80) {
      setState(() => notice = 'Enter a list name of 1–80 characters.');
      return;
    }
    final row = original;
    write(row == null ? 'lists' : 'lists/${row.id}', {
      'name': name,
      if (row != null) 'revision': row.revision,
    }, edit: editing);
  }

  void add() {
    final text = label.text.trim();
    final date = due?.toIso8601String().substring(0, 10);
    if (text.isEmpty || weekly && (assignee == null || date == null)) {
      setState(
        () => notice = weekly
            ? 'Enter a task, date and assignee.'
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

  Future<void> pickDue() async {
    final picked = await showDatePicker(
      context: context,
      initialDate: due,
      firstDate: DateTime(2000),
      lastDate: DateTime(2100, 12, 31),
      builder: (_, child) => inDeviceLocale(child!),
    );
    if (picked != null && mounted) setState(() => due = picked);
  }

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
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    Widget itemTile(ShoppingItem item) => ListTile(
      title: Text(item.label),
      trailing: TextButton(
        onPressed: enabled
            ? () => write('shopping/${item.id}/checked', {
                'checked': !item.checked,
                'revision': item.revision,
              }, item: item)
            : null,
        child: Text(item.checked ? 'Undo' : 'Done'),
      ),
    );

    final list = ListView(
      padding: EdgeInsets.all(tokens.space4),
      children: [
        if (items != null && !originalApi && editing == null)
          DropdownButton<String>(
            icon: const StubeIcon('chevron-down'),
            value: selected,
            itemHeight: null,
            isExpanded: true,
            items: [
              for (final row in lists)
                DropdownMenuItem(value: row.id, child: Text(row.name)),
            ],
            onChanged: enabled
                ? (id) {
                    if (id == null || id == selected) return;
                    selected = id;
                    clearDraft();
                    unawaited(refresh());
                  }
                : null,
          ),
        Wrap(
          alignment: WrapAlignment.spaceBetween,
          children: [
            if (items != null && !originalApi && editing == null) ...[
              TextButton(
                onPressed: enabled ? () => beginEdit(_Edit.create) : null,
                child: const Text('New list'),
              ),
              TextButton(
                onPressed: enabled ? () => beginEdit(_Edit.rename) : null,
                child: const Text('Rename'),
              ),
            ],
            TextButton(
              onPressed: busy ? null : refresh,
              child: const Text('Refresh'),
            ),
          ],
        ),
        if (items != null && editing != null) ...[
          TextField(
            controller: listName,
            enabled: enabled,
            autofocus: true,
            decoration: const InputDecoration(labelText: 'List name'),
            onSubmitted: enabled ? (_) => saveName() : null,
          ),
          Wrap(
            children: [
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
            enabled: enabled,
            decoration: const InputDecoration(labelText: 'Task'),
          ),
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
          if (weekly) ...[
            inDeviceLocale(
              Builder(
                builder: (context) => OutlinedButton(
                  onPressed: enabled ? () => unawaited(pickDue()) : null,
                  child: Text(
                    due == null
                        ? 'Choose first due date'
                        : 'First due date: '
                              '${MaterialLocalizations.of(context).formatFullDate(due!)}',
                  ),
                ),
              ),
            ),
            DropdownButton<String>(
              icon: const StubeIcon('chevron-down'),
              value: assignee,
              hint: const Text('Assigned to'),
              isExpanded: true,
              items: [
                for (final m in names.entries)
                  DropdownMenuItem(
                    value: m.key,
                    child: Text(m.value, overflow: TextOverflow.ellipsis),
                  ),
              ],
              onChanged: enabled
                  ? (value) => setState(() => assignee = value)
                  : null,
            ),
          ],
          SizedBox(height: tokens.space2),
          FilledButton(
            onPressed: enabled ? add : null,
            child: const Text('Add'),
          ),
          for (final item in items)
            if (!item.checked) itemTile(item),
          for (final chore in chores)
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                ListTile(
                  title: Text(chore.title),
                  subtitle: Text(
                    '${names[chore.assignee] ?? "Unassigned"} · ${chore.dueOn}',
                  ),
                ),
                TextButton(
                  onPressed: enabled
                      ? () => write('chores/${chore.id}/complete', {
                          'due_on': chore.dueOn,
                          'take_over': chore.assignee == null,
                        }, chore: chore)
                      : null,
                  child: Text(
                    chore.assignee != null
                        ? 'Complete'
                        : 'Complete and take over',
                  ),
                ),
              ],
            ),
          if (items.any((item) => item.checked)) ...[
            Padding(
              padding: EdgeInsets.fromLTRB(
                tokens.space4,
                tokens.space4,
                tokens.space4,
                tokens.space2,
              ),
              child: Semantics(
                header: true,
                child: Text(
                  'Completed',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
              ),
            ),
            for (final item in items)
              if (item.checked) itemTile(item),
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
        if (stale || notice != null || retry != null)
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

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

class _TasksState extends State<_Tasks> {
  final label = TextEditingController();
  final due = TextEditingController();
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
    label.dispose();
    due.dispose();
    super.dispose();
  }

  void clearDraft() {
    label.clear();
    due.clear();
    assignee = null;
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
      shopping = null;
      notice = message;
    });
    try {
      final api = TasksApi(widget.api);
      final items = await api.listShoppingAll().toList();
      if (!mounted) return;
      final weeklyRows = await api.listChoresAll().toList();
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
      if (!deny(e)) notice = 'Could not refresh tasks.';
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
    shopping = null;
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
    final send = item != null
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
        await refresh(
          message: 'Retry expired. Check the list before trying again.',
        );
        return;
      }
      String? message;
      try {
        await send('/api/tasks/v1/$path', body: body, idempotencyKey: key);
        if (!mounted) return;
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

  void add() {
    final text = label.text.trim();
    final date = due.text.trim();
    if (text.isEmpty || weekly && (assignee == null || date.isEmpty)) {
      setState(
        () => notice = weekly
            ? 'Enter a chore, date and assignee.'
            : 'Enter an item.',
      );
      return;
    }
    if (weekly) {
      write('chores', {
        'title': text,
        'due_on': date,
        'assignee': assignee!,
      }, add: true);
    } else {
      write('shopping', {'label': text}, add: true);
    }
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
    return ListView(
      padding: EdgeInsets.all(tokens.space4),
      children: [
        Wrap(
          alignment: WrapAlignment.spaceBetween,
          spacing: tokens.space2,
          children: [
            if (items != null)
              ChoiceChip(
                label: const Text('Weekly chore'),
                selected: weekly,
                onSelected: enabled
                    ? (value) => setState(() {
                        weekly = value;
                        clearDraft();
                        notice = null;
                      })
                    : null,
              ),
            TextButton(
              onPressed: busy ? null : refresh,
              child: const Text('Refresh'),
            ),
          ],
        ),
        if (notice != null) Semantics(liveRegion: true, child: Text(notice!)),
        if (retry != null)
          FilledButton(onPressed: retry, child: const Text('Retry')),
        if (items != null) ...[
          TextField(
            controller: label,
            enabled: enabled,
            decoration: InputDecoration(labelText: weekly ? 'Chore' : 'Item'),
          ),
          if (weekly) ...[
            TextField(
              controller: due,
              enabled: enabled,
              decoration: const InputDecoration(
                labelText: 'First due date (YYYY-MM-DD)',
              ),
            ),
            DropdownButton<String>(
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
            child: Text(weekly ? 'Assign weekly' : 'Add'),
          ),
          for (final item in items)
            ListTile(
              title: Text(item.label),
              subtitle: item.checked ? const Text('Bought') : null,
              trailing: TextButton(
                onPressed: enabled
                    ? () => write('shopping/${item.id}/checked', {
                        'checked': !item.checked,
                        'revision': item.revision,
                      }, item: item)
                    : null,
                child: Text(item.checked ? 'Undo' : 'Buy'),
              ),
            ),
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
        ],
      ],
    );
  }
}

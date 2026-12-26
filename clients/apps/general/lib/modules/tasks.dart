import 'dart:async';
import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import 'module_status_page.dart';

/// Household shopping in one Hub destination.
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
  bool visible = false, busy = false, denied = false;
  String? notice;
  List<ShoppingItem>? shopping;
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
    super.dispose();
  }

  void clearDraft() {
    label.clear();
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
      shopping = items;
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
    retry = null;
    clearDraft();
    return true;
  }

  void write(
    String path,
    Map<String, Object> body, {
    bool add = false,
    ShoppingItem? item,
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
    if (text.isEmpty) {
      setState(() => notice = 'Enter an item.');
      return;
    }
    write('shopping', {'label': text}, add: true);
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
        Align(
          alignment: AlignmentDirectional.centerEnd,
          child: TextButton(
            onPressed: busy ? null : refresh,
            child: const Text('Refresh'),
          ),
        ),
        if (notice != null) Semantics(liveRegion: true, child: Text(notice!)),
        if (retry != null)
          FilledButton(onPressed: retry, child: const Text('Retry')),
        if (items != null) ...[
          TextField(
            controller: label,
            enabled: enabled,
            decoration: const InputDecoration(labelText: 'Item'),
          ),
          SizedBox(height: tokens.space2),
          FilledButton(
            onPressed: enabled ? add : null,
            child: const Text('Add'),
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
        ],
      ],
    );
  }
}

import 'dart:async';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;

import 'watch_chores.dart';
import 'watch_today.dart';

/// The paired iOS bridge is absent on older Hub installations.
const watchChannel = OptionalMethodChannel('dev.stube.general/watch');

/// Answer even if the phone started without a restored session.
void watchSignedOut() {
  watchChannel.setMethodCallHandler((_) async => {'status': 'signedOut'});
}

/// Waits for two reads at once. An error of [a] counts first, whichever came first.
Future<(A, B)> _both<A, B>(Future<A> a, Future<B> b) async {
  b.ignore();
  return (await a, await b);
}

/// Handles shared shopping requests for one lifetime of a Hub household.
final class WatchShopping {
  /// [api] must stop supplying credentials when the household stops being current.
  WatchShopping(
    this.api,
    this.household,
    this.accountId, {
    this.now = DateTime.now,
  });

  /// Account authenticated by Hub, never supplied by the Watch.
  final String accountId;

  /// Local calendar clock for weekly assignments.
  final DateTime Function() now;

  /// Hub's session-bound client.
  final StubeClient api;

  /// Expected household ID in the server manifest.
  final String household;

  /// A Watch with a sign-in of its own stores a list only if both are the same.
  Map<String, String> get _member => {
    'household': household,
    'account': accountId,
  };

  final _context = _generation();
  static String _generation() {
    final random = Random.secure();
    return List.generate(4, (_) => random.nextInt(1 << 32)).join('-');
  }

  bool _ended = false;
  int _request = 0;

  /// Also invalidates any outstanding replies, even if the same household returns.
  void end() => _ended = true;

  /// The context is an opaque generation identifier, never a server credential.
  Future<Map<String, Object>> read(
    Map<Object?, Object?> args, {
    bool tasksEnabled = true,
    bool calendarEnabled = true,
  }) async {
    final todayRequest = args['list'] == 'today';
    final discovery =
        args.isEmpty || todayRequest && !args.containsKey('context');
    if (_ended || !discovery && args['context'] != _context) {
      return {'status': 'reset'};
    }
    final request = ++_request;
    bool stale() => _ended || request != _request;
    try {
      final manifest = api.get<Map<String, dynamic>>(
        '/api/v1/ui/manifest',
        decode: (value) => value! as Map<String, dynamic>,
      );
      // A failed read must not hide that the household changed.
      Future<(Map<String, dynamic>, T)?> inHousehold<T>(Future<T> read) async {
        read.ignore();
        final home = (await manifest)['household'] as Map<String, dynamic>;
        return home['id'] == household ? (home, await read) : null;
      }

      if (todayRequest) {
        final found = await inHousehold(
          watchToday(
            api,
            accountId,
            args,
            tasksEnabled: tasksEnabled,
            calendarEnabled: calendarEnabled,
          ),
        );
        if (stale() || found == null) return {'status': 'reset'};
        final (home, summary) = found;
        return {
          'status': 'ok',
          'context': _context,
          'member': _member,
          'household': home['name'] as String,
          ...summary,
        };
      }
      final tasks = TasksApi(api);
      final found = await inHousehold(
        tasks.listTaskListsAll().where((row) => row.kind == 'shared').toList(),
      );
      if (stale() || found == null) return {'status': 'reset'};
      final (home, lists) = found;
      final today = now().toIso8601String().substring(0, 10);
      final directory = {
        'status': 'ok',
        'context': _context,
        'member': _member,
        'household': home['name'] as String,
        'lists': [
          for (final row in lists)
            {'id': row.id, 'name': row.name, 'legacy': ?row.legacy},
        ],
      };
      if (args.containsKey('chore')) {
        final source = args['source'];
        final key = args['key'];
        if (source is! String ||
            key is! String ||
            (args['list'] != 'assigned' && args['list'] != source) ||
            !lists.any((row) => row.id == source)) {
          return {'status': 'denied'};
        }
        final rows = await tasks.listChoresAll(listId: source).toList();
        if (stale()) return {'status': 'reset'};
        final chore = rows.where((row) => row.id == args['chore']).firstOrNull;
        if (chore == null || chore.assignee != accountId) {
          return {'status': 'denied'};
        }
        if (chore.dueOn != args['due'] ||
            !isDueAssignment(chore, accountId, today)) {
          return {'status': 'conflict'};
        }
        final updated =
            await TasksApi(api.forMutation(key, retryConflict: false))
                .completeChore(
                  id: chore.id,
                  body: CompleteChore(dueOn: chore.dueOn, takeOver: false),
                );
        if (stale()) return {'status': 'reset'};
        final result = await read({'context': _context, 'list': args['list']});
        if (result['status'] == 'ok') result['next'] = updated.dueOn;
        return result;
      }
      if (args['list'] == 'assigned') {
        final rows = await assignedChores(
          tasks,
          lists.map((l) => l.id),
          accountId,
          today,
          completing: true,
        );
        if (stale()) return {'status': 'reset'};
        return {
          ...directory,
          'selected': 'assigned',
          'items': <Object>[],
          'today': today,
          'chores': rows,
        };
      }
      final selected =
          args['list'] as String? ??
          lists.where((row) => row.legacy == 'shopping').firstOrNull?.id ??
          lists.firstOrNull?.id;
      if (selected != null && !lists.any((row) => row.id == selected)) {
        return {'status': 'denied'};
      }
      if (args.containsKey('label')) {
        final label = args['label'];
        final key = args['key'];
        if (selected == null ||
            args['list'] != selected ||
            args.length != 4 ||
            label is! String ||
            label.trim().isEmpty ||
            label.contains('\u0000') ||
            label.runes.length > 200 ||
            key is! String ||
            key.isEmpty) {
          return {'status': 'denied'};
        }
        final edit = TasksApi(api.forMutation(key, retryConflict: false));
        await edit.addShoppingItem(
          body: AddShoppingItem(label: label, listId: selected),
        );
        if (stale()) return {'status': 'reset'};
        return await read({'context': _context, 'list': selected});
      }
      if (args.containsKey('item')) {
        if (selected == null ||
            args['list'] != selected ||
            args['key'] is! String) {
          return {'status': 'denied'};
        }
        final items = await tasks.listShoppingAll(listId: selected).toList();
        if (stale()) return {'status': 'reset'};
        final item = items.where((row) => row.id == args['item']).firstOrNull;
        if (item == null) return {'status': 'denied'};
        if (args['revision'] != item.revision.toString() ||
            args['checked'] != (!item.checked).toString()) {
          return {'status': 'conflict'};
        }
        final edit = TasksApi(
          api.forMutation(args['key']! as String, retryConflict: false),
        );
        await edit.setShoppingChecked(
          id: item.id,
          body: SetShoppingChecked(
            checked: !item.checked,
            revision: item.revision,
          ),
        );
        if (stale()) return {'status': 'reset'};
        return await read({'context': _context, 'list': selected});
      }
      final (items, chores) = selected == null
          ? (<ShoppingItem>[], <WeeklyChore>[])
          : await _both(
              tasks.listShoppingAll(listId: selected).toList(),
              tasks.listChoresAll(listId: selected).toList(),
            );
      if (stale()) return {'status': 'reset'};
      return {
        ...directory,
        'today': today,
        'selected': ?selected,
        'items': [for (final item in items) item.toJson()],
        'chores': [
          for (final chore in chores)
            {
              'id': chore.id,
              'title': chore.title,
              'due_on': chore.dueOn,
              if (canComplete(chore, accountId, today)) 'list': selected!,
              if (chore.repeatsOnPhone == true) 'repeats_on_phone': true,
            },
        ],
      };
    } on StubeProblem catch (e) {
      if (stale()) return {'status': 'reset'};
      return {
        'status': switch (e.status) {
          401 => 'signedOut',
          403 || 404 => 'denied',
          409 || 412 => 'conflict',
          410 => 'reset',
          _ => 'unavailable',
        },
      };
    } on Object catch (e) {
      if (stale()) return {'status': 'reset'};
      return {
        'status': e is http.ClientException || e is TimeoutException
            ? 'offline'
            : 'unavailable',
      };
    }
  }
}

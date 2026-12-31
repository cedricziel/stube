import 'dart:async';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;

/// The paired iOS bridge is absent on older Hub installations.
const watchChannel = OptionalMethodChannel('dev.stube.general/watch');

/// Answer even if the phone started without a restored session.
void watchSignedOut() {
  watchChannel.setMethodCallHandler((_) async => {'status': 'signedOut'});
}

/// Handles shared shopping requests for one lifetime of a Hub household.
final class WatchShopping {
  /// [api] must stop supplying credentials when the household stops being current.
  WatchShopping(this.api, this.household);

  /// Hub's session-bound client.
  final StubeClient api;

  /// Expected household ID in the server manifest.
  final String household;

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
  Future<Map<String, Object>> read(Map<Object?, Object?> args) async {
    if (_ended || (args.isNotEmpty && args['context'] != _context)) {
      return {'status': 'reset'};
    }
    final request = ++_request;
    bool stale() => _ended || request != _request;
    try {
      final manifest = await api.get<Map<String, dynamic>>(
        '/api/v1/ui/manifest',
        decode: (value) => value! as Map<String, dynamic>,
      );
      final home = manifest['household'] as Map<String, dynamic>;
      if (stale() || home['id'] != household) return {'status': 'reset'};
      final tasks = TasksApi(api);
      final lists = await tasks
          .listTaskListsAll()
          .where((row) => row.kind == 'shared')
          .toList();
      if (stale()) return {'status': 'reset'};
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
      final items = selected == null
          ? <ShoppingItem>[]
          : await tasks.listShoppingAll(listId: selected).toList();
      if (stale()) return {'status': 'reset'};
      if (args.containsKey('item')) {
        if (selected == null ||
            args['list'] != selected ||
            args['key'] is! String) {
          return {'status': 'denied'};
        }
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
      final chores = selected == null
          ? <WeeklyChore>[]
          : await tasks.listChoresAll(listId: selected).toList();
      if (stale()) return {'status': 'reset'};
      return {
        'status': 'ok',
        'context': _context,
        'household': home['name'] as String,
        'lists': [
          for (final row in lists)
            {'id': row.id, 'name': row.name, 'legacy': ?row.legacy},
        ],
        'selected': ?selected,
        'items': [for (final item in items) item.toJson()],
        'chores': [
          for (final chore in chores)
            {'id': chore.id, 'title': chore.title, 'due_on': chore.dueOn},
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

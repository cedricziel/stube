import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

typedef _Row = Map<String, Object?>;

/// A Tasks server with one item, one chore and an empty second list.
class _Server extends NativeServer {
  _Server(super.households);

  /// Older servers send no `deletable` and offer no corrections.
  bool modern = true;

  /// Applies writes and drops their replies.
  bool lose = false;

  /// Fails writes with this status and problem type.
  int status = 200;
  String problem = 'conflict';

  final items = <_Row>[
    {'id': 'milk', 'label': 'Mlik', 'checked': false, 'revision': 1},
  ];
  final chores = <_Row>[
    {
      'id': 'bins',
      'title': 'Bins',
      'due_on': '2026-12-29',
      'assignee': 'sam',
      'revision': 1,
    },
  ];
  final lists = <_Row>[
    {'id': 'home', 'name': 'Shopping', 'legacy': 'shopping', 'revision': 1},
    {'id': 'trip', 'name': 'Trip', 'legacy': null, 'revision': 1},
  ];
  final writes = <String>[];
  final bodies = <Object?>[];
  final _deletions = <List<void Function()>>[];
  final _replies = <String, Object>{};

  Object _deletion(List<_Row> rows, bool Function(_Row) gone) {
    final restore = <void Function()>[
      for (final (i, row) in rows.indexed)
        if (gone(row)) () => rows.insert(i, row),
    ];
    rows.removeWhere(gone);
    _deletions.add(restore);
    return {'deletion_id': '${_deletions.length - 1}', 'count': restore.length};
  }

  Object? _apply(String method, List<String> path, _Row body) {
    if (path case ['deletions', final id, 'restore']) {
      final restore = _deletions[int.parse(id)];
      for (final back in restore) {
        back();
      }
      return {'restored': restore.length};
    }
    if (path case ['shopping', 'clear-completed']) {
      return _deletion(items, (row) => row['checked'] == true);
    }
    final rows = switch (path.first) {
      'lists' => lists,
      'chores' => chores,
      _ => items,
    };
    final row = rows.where((row) => row['id'] == path[1]).firstOrNull;
    if (row == null) {
      return null;
    }
    if (method == 'DELETE') {
      if (path.first != 'lists') {
        return _deletion(rows, (other) => other == row);
      }
      rows.remove(row);
      return {'id': path[1]};
    }
    return row
      ..addAll(body)
      ..['revision'] = (row['revision']! as int) + 1;
  }

  http.StreamedResponse _json(Object data, [int code = 200]) =>
      http.StreamedResponse(
        Stream.value(utf8.encode(jsonEncode(data))),
        code,
        headers: {
          'content-type': code == 200
              ? 'application/json'
              : 'application/problem+json',
        },
      );

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (path == '/api/v1/household/members') {
      return _json({
        'items': [
          for (final name in ['Sam', 'Alex'])
            {
              'id': name.toLowerCase(),
              'display_name': name,
              'username': name.toLowerCase(),
              'role': 'member',
            },
        ],
      });
    }
    if (!path.startsWith('/api/tasks/v1/')) return super.send(request);
    final parts = request.url.pathSegments.sublist(3);
    if (request.method == 'GET') {
      final home = request.url.queryParameters['list_id'] == 'home';
      return _json({
        'items': switch (parts.first) {
          'lists' => [
            for (final list in lists)
              {...list, if (modern) 'deletable': list['legacy'] == null},
          ],
          'shopping' => home ? items : <_Row>[],
          _ => home ? chores : <_Row>[],
        },
        'next_cursor': null,
      });
    }
    if (status != 200) {
      return _json({
        'type': 'urn:stube:problem:$problem',
        'status': status,
      }, status);
    }
    final key = request.headers['idempotency-key']!;
    var reply = _replies[key];
    if (reply == null) {
      final text = (request as http.Request).body;
      final body = text.isEmpty
          ? <String, Object?>{}
          : jsonDecode(text) as _Row;
      final query = request.url.query;
      writes.add(
        '${request.method} ${parts.join('/')}'
        '${query.isEmpty ? '' : '?$query'}',
      );
      bodies.add(body);
      reply = _apply(request.method, parts, body);
      if (reply == null) {
        return _json({'type': 'urn:stube:problem:not-found'}, 404);
      }
      reply = _replies[key] = jsonDecode(jsonEncode(reply)) as Object;
    }
    if (lose) throw http.ClientException('lost');
    return _json(reply);
  }
}

void main() {
  late Phone phone;
  late _Server server;
  late AccountSessions sessions;
  late AccountSession session;
  setUp(() async {
    phone = await Phone.create();
    final home = HouseholdServer();
    home.modules[homeId] = [navModule('tasks', 'Tasks', icon: 'list')];
    home.extraManifestModules.add({
      'id': 'tasks',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Tasks', 'icon': 'list'},
        'routes': ['/tasks'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': null,
      'content_reads': [],
    });
    server = _Server(home);
    final signed = await signInTo(phone, server);
    sessions = signed.sessions;
    session = signed.session;
  });
  tearDown(() => phone.dispose());

  Future<void> open(WidgetTester t) async {
    t.view.physicalSize = const Size(390, 844);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    await t.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          openInBrowser: (_) => fail('browser handoff'),
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      t,
      done: () => find.text('Tasks').evaluate().isNotEmpty,
      what: 'Tasks destination',
    );
    await t.tap(find.text('Tasks').last);
    await t.pumpAndSettle();
  }

  Future<void> press(WidgetTester t, Finder finder) async {
    await t.ensureVisible(finder);
    await t.pumpAndSettle();
    await t.tap(finder);
    await t.pumpAndSettle();
  }

  Future<void> tap(WidgetTester t, String label) => press(t, find.text(label));
  Future<void> edit(WidgetTester t, String name) =>
      press(t, find.byTooltip('Edit $name'));
  Future<void> name(WidgetTester t, String value) =>
      t.enterText(find.widgetWithText(TextField, 'Name'), value);
  Future<void> select(WidgetTester t, String list) async {
    await press(t, find.byType(DropdownButton<String>).first);
    await press(t, find.text(list).last);
  }

  testWidgets('correct an item and a chore', (t) async {
    await open(t);
    await edit(t, 'Mlik');
    await name(t, 'Milk');
    server.lose = true;
    await tap(t, 'Save');
    expect(find.text('Change unconfirmed.'), findsOneWidget);
    server.lose = false;
    await tap(t, 'Retry');
    expect(find.text('Milk'), findsOneWidget);
    expect(server.writes, ['PUT shopping/milk']);
    expect(server.bodies.single, {'label': 'Milk', 'revision': 1});

    await edit(t, 'Bins');
    await name(t, 'Recycling');
    await press(t, find.textContaining('Due date:'));
    await press(t, find.byTooltip('Switch to input'));
    await t.enterText(find.byType(TextField).last, '12/22/2026');
    await tap(t, 'OK');
    await press(t, find.byType(DropdownButton<String>).last);
    await press(t, find.text('Alex').last);
    await tap(t, 'Save');
    expect(find.text('Alex · 2026-12-22'), findsOneWidget);
    expect(server.bodies.last, {
      'title': 'Recycling',
      'due_on': '2026-12-22',
      'assignee': 'alex',
      'revision': 1,
    });

    await edit(t, 'Milk');
    server.items.single
      ..['label'] = 'Oat milk'
      ..['revision'] = 9;
    server.status = 409;
    await tap(t, 'Save');
    server.status = 200;
    expect(find.textContaining('list changed'), findsOneWidget);
    expect(find.text('Oat milk'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);

    await edit(t, 'Oat milk');
    server.items.clear();
    await tap(t, 'Save');
    expect(find.text('That task was already removed.'), findsOneWidget);
    expect(find.text('Tasks unavailable'), findsNothing);

    await edit(t, 'Recycling');
    server.status = 403;
    await tap(t, 'Save');
    expect(find.text('Tasks unavailable'), findsOneWidget);
    expect(find.text('Recycling'), findsNothing);
  });

  testWidgets('delete, undo and clear', (t) async {
    server.items.add({
      'id': 'eggs',
      'label': 'Eggs',
      'checked': true,
      'revision': 2,
    });
    await open(t);
    await edit(t, 'Mlik');
    server.lose = true;
    await tap(t, 'Delete');
    server.lose = false;
    await tap(t, 'Retry');
    expect(find.text('Deleted “Mlik”.'), findsOneWidget);
    expect(find.text('Mlik'), findsNothing);
    await tap(t, 'Undo delete');
    expect(find.text('Mlik'), findsOneWidget);
    expect(find.text('Undo delete'), findsNothing);
    expect(server.writes, [
      'DELETE shopping/milk?revision=1',
      'POST deletions/0/restore',
    ]);

    await tap(t, 'Clear completed');
    expect(find.text('Cleared 1 completed task.'), findsOneWidget);
    expect(find.text('Eggs'), findsNothing);
    expect(server.bodies.last, {'list_id': 'home'});
    await tap(t, 'Undo clear');
    expect(find.text('Eggs'), findsOneWidget);

    await edit(t, 'Bins');
    await tap(t, 'Delete');
    server
      ..status = 404
      ..problem = 'not-found';
    await tap(t, 'Undo delete');
    expect(find.text('Undo is no longer possible.'), findsOneWidget);
  });

  testWidgets('delete a list', (t) async {
    await open(t);
    await tap(t, 'Edit list');
    expect(find.text('Delete list'), findsNothing);
    await tap(t, 'Cancel');
    await select(t, 'Trip');
    await tap(t, 'Edit list');
    server
      ..status = 409
      ..problem = 'tasks:list-not-empty';
    await tap(t, 'Delete list');
    server.status = 200;
    expect(find.textContaining('still has tasks'), findsOneWidget);
    await tap(t, 'Edit list');
    await tap(t, 'Delete list');
    expect(server.writes.last, 'DELETE lists/trip?revision=1');
    expect(find.text('Deleted the list “Trip”.'), findsOneWidget);
    expect(find.text('Mlik'), findsOneWidget);
    expect(find.text('Trip'), findsNothing);
  });

  testWidgets('a list removed elsewhere gives way to another', (t) async {
    await open(t);
    await select(t, 'Trip');
    server.lists.removeLast();
    await tap(t, 'Refresh');
    expect(find.text('That list was removed.'), findsOneWidget);
    expect(find.text('Mlik'), findsOneWidget);
  });

  testWidgets('older server hides corrections', (t) async {
    server
      ..modern = false
      ..items.add({
        'id': 'eggs',
        'label': 'Eggs',
        'checked': true,
        'revision': 2,
      });
    await open(t);
    expect(find.text('Eggs'), findsOneWidget);
    expect(find.byTooltip('Edit Mlik'), findsNothing);
    expect(find.byTooltip('Edit Bins'), findsNothing);
    expect(find.text('Clear completed'), findsNothing);
    expect(find.text('Edit list'), findsNothing);
    expect(find.text('Rename'), findsOneWidget);
  });
}

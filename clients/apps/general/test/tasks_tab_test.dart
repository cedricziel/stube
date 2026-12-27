import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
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

class _Server extends NativeServer {
  _Server(super.households);
  bool bought = false, added = false, includeEggs = false;
  String? due;
  String? garden;
  String name = 'Shopping';
  int listRevision = 1;
  String addedTo = 'home', assignedTo = 'home';
  Map<String, Object?> list(String id, String title) => {
    'id': id,
    'name': title,
    'revision': listRevision,
    'legacy': id == 'home' ? 'shopping' : null,
  };
  bool denyRoster = false, left = false;
  int status = 200, discovery = 200;
  final queries = <String?>[];
  final writes = <(String?, String)>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (!path.startsWith('/api/tasks/') &&
        path != '/api/v1/household/members') {
      return super.send(request);
    }
    expect(request.headers['authorization'], 'Bearer ${accessFor(homeId)}');
    http.StreamedResponse reply(Object data) => http.StreamedResponse(
      Stream.value(utf8.encode(jsonEncode(data))),
      request.method == 'GET' ? 200 : status,
      headers: {'content-type': 'application/json'},
    );
    if (denyRoster && path.endsWith('/members')) {
      return http.StreamedResponse(const Stream.empty(), 403);
    }
    if (request.method != 'GET') {
      final body = (request as http.Request).body;
      writes.add((request.headers['idempotency-key'], body));
      if (status != 200) {
        return reply({
          'type': status == 409
              ? 'urn:stube:problem:conflict'
              : 'urn:stube:problem:forbidden',
          'status': status,
          'title': 'Failed',
        });
      }
      final input = jsonDecode(body) as Map<String, dynamic>;
      if (path.endsWith('/lists')) {
        expect(request.method, 'POST');
        expect(input, {'name': 'Garden'});
        garden = 'Garden';
        return reply(list('garden', garden!));
      }
      if (path.endsWith('/lists/garden')) {
        expect(request.method, 'PUT');
        expect(input, {'name': 'Yard', 'revision': 1});
        listRevision++;
        garden = 'Yard';
        return reply(list('garden', garden!));
      }
      if (path.endsWith('/shopping')) {
        addedTo = input.remove('list_id') as String? ?? 'home';
        expect(input, {'label': 'Rice'});
        added = true;
      } else if (path.endsWith('/milk/checked')) {
        expect(request.method, 'PUT');
        expect(jsonDecode(body), {
          'revision': bought ? 4 : 3,
          'checked': !bought,
        });
        bought = !bought;
      } else if (path.endsWith('/chores')) {
        assignedTo = input.remove('list_id') as String? ?? 'home';
        expect(input, {
          'title': 'Bins',
          'due_on': '2026-12-29',
          'assignee': 'sam',
        });
        due = '2026-12-29';
      } else {
        expect(path, endsWith('/bins/complete'));
        expect(jsonDecode(body), {'due_on': due, 'take_over': false});
        due = '2027-01-05';
      }
      return reply({});
    }
    final selection = request.url.queryParameters['list_id'];
    final id = selection ?? 'home';
    if (path.endsWith('/lists')) {
      if (discovery != 200) {
        final problem = discovery == 404 ? 'not-found' : 'forbidden';
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(jsonEncode({'type': 'urn:stube:problem:$problem'})),
          ),
          discovery,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      final next = request.url.queryParameters['cursor'] == 'next';
      return reply({
        'items': [
          if (!next)
            list('home', name)
          else if (garden != null)
            list('garden', garden!),
        ],
        'next_cursor': next ? null : 'next',
      });
    }
    if (path.startsWith('/api/tasks/')) queries.add(selection);
    return reply({
      'items': switch (path) {
        '/api/tasks/v1/shopping' => [
          if (id == 'home')
            {
              'id': 'milk',
              'label': 'Milk',
              'checked': bought,
              'revision': bought ? 4 : 3,
            },
          if (includeEggs && id == 'home')
            {'id': 'eggs', 'label': 'Eggs', 'checked': true, 'revision': 2},
          if (added && addedTo == id)
            {'id': 'rice', 'label': 'Rice', 'checked': false, 'revision': 1},
        ],
        '/api/tasks/v1/chores' => [
          if (due != null && assignedTo == id)
            {'id': 'bins', 'title': 'Bins', 'due_on': due, 'assignee': 'sam'},
        ],
        '/api/v1/household/members' => [
          for (final role in [if (!left) 'member', 'guest'])
            {
              'id': role == 'member' ? 'sam' : 'guest',
              'display_name': role == 'member' ? 'Sam' : 'Guest',
              'username': role,
              'role': role,
            },
        ],
        _ => fail(path),
      },
      'next_cursor': null,
    });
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
    expect(generalOAuthApp.modules, contains('tasks'));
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
    if (server.discovery != 403) expect(find.text('Milk'), findsOneWidget);
  }

  Future<void> tap(WidgetTester t, String label) async {
    await t.ensureVisible(find.text(label));
    await t.tap(find.text(label));
    await t.pumpAndSettle();
  }

  Future<void> assign(WidgetTester t) async {
    await tap(t, 'Repeat weekly');
    await t.enterText(find.byType(TextField).first, 'Bins');
    await t.enterText(find.byType(TextField).last, '2026-12-29');
    await t.tap(find.byType(DropdownButton<String>).last);
    await t.pumpAndSettle();
    expect(find.text('Guest'), findsNothing);
    await tap(t, 'Sam');
    await tap(t, 'Add');
  }

  Future<void> newList(WidgetTester t) async {
    await tap(t, 'New list');
    await t.enterText(find.byType(TextField), 'Garden');
    await tap(t, 'Create');
  }

  Future<void> select(WidgetTester t, String name) async {
    await t.tap(find.byType(DropdownButton<String>).first);
    await t.pumpAndSettle();
    await t.tap(find.text(name).last);
    await t.pumpAndSettle();
  }

  testWidgets('original Tasks server', (t) async {
    server.discovery = 404;
    await open(t);
    expect(find.text('New list'), findsNothing);
    expect(find.text('Rename'), findsNothing);
    await assign(t);
    expect(find.text('Bins'), findsOneWidget);
    await t.enterText(find.byType(TextField), 'Rice');
    await tap(t, 'Add');
    expect(find.text('Rice'), findsOneWidget);
    expect(server.queries, everyElement(isNull));
    for (final write in server.writes) {
      expect(jsonDecode(write.$2), isNot(contains('list_id')));
    }
  });
  testWidgets('forbidden discovery', (t) async {
    server.discovery = 403;
    await open(t);
    expect(find.text('Tasks unavailable'), findsOneWidget);
    expect(server.queries, isEmpty);
  });
  testWidgets('missing selected list', (t) async {
    await open(t);
    server.discovery = 404;
    await tap(t, 'Refresh');
    expect(find.text('Tasks unavailable'), findsOneWidget);
    expect(server.queries, ['home', 'home']);
  });
  testWidgets('mixed named lists', (t) async {
    await open(t);
    await tap(t, 'Repeat weekly');
    await newList(t);
    expect(find.text('Completed'), findsNothing);
    expect(find.text('Milk'), findsNothing);
    expect(find.byType(TextField), findsOneWidget);
    await assign(t);
    expect(find.byType(TextField), findsOneWidget);
    await t.enterText(find.byType(TextField), 'Rice');
    await tap(t, 'Add');
    await tap(t, 'Rename');
    await t.enterText(find.byType(TextField), 'Yard');
    await tap(t, 'Save');
    await select(t, 'Shopping');
    expect(find.text('Milk'), findsOneWidget);
    expect(find.text('Rice'), findsNothing);
    expect(find.text('Bins'), findsNothing);
    await select(t, 'Yard');
    expect(find.text('Bins'), findsOneWidget);
    expect(find.text('Rice'), findsOneWidget);
  });
  testWidgets('stale rename', (t) async {
    await open(t);
    await tap(t, 'Rename');
    await t.enterText(find.byType(TextField), 'Food');
    server.name = 'Pantry';
    server.listRevision++;
    server.status = 409;
    await tap(t, 'Save');
    expect(jsonDecode(server.writes.first.$2), {'name': 'Food', 'revision': 1});
    expect(find.text('Pantry'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
  });
  testWidgets('denied list retry', (t) async {
    await open(t);
    server.status = 503;
    await newList(t);
    server.status = 403;
    await tap(t, 'Retry');
    expect(server.writes.last, server.writes.first);
    expect(find.text('Shopping'), findsNothing);
    expect(find.text('Garden'), findsNothing);
    expect(find.text('Tasks unavailable'), findsOneWidget);
  });
  testWidgets('completed section keeps server order', (t) async {
    server.added = true;
    server.includeEggs = true;
    server.due = '2026-12-29';
    await open(t);
    double top(String label) => t.getTopLeft(find.text(label)).dy;
    expect(top('Milk'), lessThan(top('Rice')));
    await t.tap(find.text('Done').first);
    await t.pumpAndSettle();
    expect(top('Rice'), lessThan(top('Bins')));
    expect(top('Bins'), lessThan(top('Completed')));
    expect(top('Completed'), lessThan(top('Milk')));
    expect(top('Milk'), lessThan(top('Eggs')));
    expect(find.text('Undo'), findsNWidgets(2));
    await t.tap(find.text('Undo').first);
    await t.pumpAndSettle();
    expect(top('Milk'), lessThan(top('Rice')));
    expect(top('Rice'), lessThan(top('Bins')));
    expect(top('Bins'), lessThan(top('Completed')));
    expect(top('Completed'), lessThan(top('Eggs')));
    expect(find.text('Undo'), findsOneWidget);
  });

  testWidgets('completed only and undo', (t) async {
    await open(t);
    await tap(t, 'Done');
    expect(find.text('Completed'), findsOneWidget);
    expect(find.text('Done'), findsNothing);
    await tap(t, 'Undo');
    expect(find.text('Completed'), findsNothing);
    expect(find.text('Done'), findsOneWidget);
  });

  testWidgets('native household tasks', (t) async {
    await open(t);
    await tap(t, 'Done');
    expect(find.text('Undo'), findsOneWidget);
    await assign(t);
    await tap(t, 'Complete');
    expect(find.text('Sam · 2027-01-05'), findsOneWidget);
    expect(find.text('Undo'), findsOneWidget);
  });
  testWidgets('weekly retry keeps the draft until confirmed', (t) async {
    await open(t);
    server.status = 503;
    await assign(t);
    expect(find.text('Bins'), findsOneWidget);
    expect(find.text('2026-12-29'), findsOneWidget);
    expect(find.text('Sam'), findsOneWidget);
    server.status = 200;
    await tap(t, 'Retry');
    expect(server.writes.last, server.writes.first);
    expect(find.text('Sam · 2026-12-29'), findsOneWidget);
    expect(find.byType(TextField), findsOneWidget);
  });
  testWidgets('in-flight add preserves key', (t) async {
    await open(t);
    await t.enterText(find.byType(TextField), 'Rice');
    server.status = 503;
    await tap(t, 'Add');
    server.status = 409;
    await tap(t, 'Retry');
    server.status = 200;
    await tap(t, 'Retry');
    expect(server.writes.toSet(), hasLength(1));
    expect(find.text('Rice'), findsOneWidget);
  });
  testWidgets('stale purchase reloads the household list', (t) async {
    await open(t);
    server.bought = true;
    server.status = 409;
    await tap(t, 'Done');
    expect(find.text('Undo'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.textContaining('list changed'), findsOneWidget);
  });
  testWidgets('returning assignee ends takeover retry', (t) async {
    server.due = '2026-12-29';
    server.left = true;
    await open(t);
    server.left = false;
    server.status = 409;
    await tap(t, 'Complete and take over');
    expect(jsonDecode(server.writes.first.$2), {
      'due_on': '2026-12-29',
      'take_over': true,
    });
    expect(find.text('Sam · 2026-12-29'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Complete'), findsOneWidget);
  });
  testWidgets('roster denial clears draft', (t) async {
    server.due = '2026-12-29';
    await open(t);
    await tap(t, 'Repeat weekly');
    await t.enterText(find.byType(TextField).first, 'Laundry');
    server.denyRoster = true;
    await tap(t, 'Refresh');
    expect(find.text('Tasks unavailable'), findsOneWidget);
    expect(find.textContaining('Sam'), findsNothing);
    expect(find.text('Laundry'), findsNothing);
    expect(find.text('Milk'), findsNothing);
  });
  testWidgets('denied retry clears tasks', (t) async {
    server.due = '2026-12-29';
    await open(t);
    server.status = 503;
    await tap(t, 'Complete');
    server.status = 403;
    await tap(t, 'Retry');
    expect(server.writes.first.$1, isNotEmpty);
    expect(server.writes.last, server.writes.first);
    expect(find.text('Milk'), findsNothing);
    expect(find.textContaining('Sam'), findsNothing);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Tasks unavailable'), findsOneWidget);
  });
}

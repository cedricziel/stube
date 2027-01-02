import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/services.dart'
    show LogicalKeyboardKey, MethodCall, MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/main.dart';
import 'package:general/modules/held_form.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/task_box.dart';
import 'support/task_list_menu.dart';
import 'support/tasks_at.dart';

class _Server extends NativeServer {
  _Server(super.households);
  bool bought = false, added = false, includeEggs = false;
  String? due;
  String? garden;
  String name = 'Shopping';
  int listRevision = 1;
  String addedTo = 'home', assignedTo = 'home';

  /// Whether the server knows private lists, and whether the person is a guest.
  bool kinds = false, guest = false;

  /// Lists that the person deleted, on a server that keeps them.
  List<Map<String, Object?>>? deleted;
  Map<String, Object?> list(String id, String title) => {
    if (kinds) 'kind': id == 'own' ? 'private' : 'shared',
    if (kinds) 'deletable': false,
    'id': id,
    'name': title,
    'revision': listRevision,
    'legacy': id == 'home' ? 'shopping' : null,
  };
  Map<String, Object?> get milk => {
    'id': 'milk',
    'label': 'Milk',
    'checked': bought,
    'revision': bought ? 4 : 3,
  };
  Map<String, Object?> bins(String list) => {
    'id': 'bins',
    'title': 'Bins',
    'due_on': due,
    'assignee': list == 'own' ? sessionAccount : 'sam',
    'revision': 1,
  };
  bool denyRoster = false, left = false, offline = false;
  int many = 0;
  Completer<void>? gate;

  /// What was added at once.
  List<String> batch = [];
  int status = 200, discovery = 200;

  /// The access token the requests must carry.
  String token = accessFor(homeId);
  final queries = <String?>[];
  final writes = <(String?, String)>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (!path.startsWith('/api/tasks/') &&
        path != '/api/v1/household/members') {
      return super.send(request);
    }
    expectSync(request.headers['authorization'], 'Bearer $token');
    if (request.method == 'GET') await gate?.future;
    if (offline) throw http.ClientException('offline');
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
      if (path.endsWith('/lists/home')) {
        expect(request.method, 'PUT');
        expect(input['revision'], listRevision);
        listRevision++;
        name = input['name'] as String;
        return reply(list('home', name));
      }
      if (path.endsWith('/lists/garden')) {
        expect(request.method, 'PUT');
        expect(input, {'name': 'Yard', 'revision': 1});
        listRevision++;
        garden = 'Yard';
        return reply(list('garden', garden!));
      }
      if (path.endsWith('/shopping/batch')) {
        expect(input.remove('list_id'), 'home');
        batch = [...(input['labels'] as List).cast<String>()];
        expect(input, {'labels': batch});
      } else if (path.endsWith('/shopping')) {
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
        return reply(milk);
      } else if (path.endsWith('/chores')) {
        assignedTo = input.remove('list_id') as String? ?? 'home';
        expect(input, {
          'title': 'Bins',
          'due_on': '2026-12-29',
          'assignee': assignedTo == 'own' ? sessionAccount : 'sam',
        });
        due = '2026-12-29';
      } else {
        expect(path, endsWith('/bins/complete'));
        expect(jsonDecode(body), {'due_on': due, 'take_over': false});
        due = '2027-01-05';
        return reply(bins('home'));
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
      final gone = deleted;
      if (gone != null && request.url.queryParameters['deleted'] == 'true') {
        return reply({'items': gone, 'next_cursor': null});
      }
      final next = request.url.queryParameters['cursor'] == 'next';
      return reply({
        'items': [
          if (!next && !guest)
            list('home', name)
          else if (garden != null)
            list('garden', garden!),
          if (kinds && next) list('own', 'Private'),
        ],
        'next_cursor': next ? null : 'next',
      });
    }
    // Home asks for what is due on its own.
    if (path.startsWith('/api/tasks/') && !path.endsWith('/chores/due')) {
      queries.add(selection);
    }
    return reply({
      'items': switch (path) {
        '/api/tasks/v1/shopping' => [
          if (id == 'home') milk,
          if (includeEggs && id == 'home')
            {'id': 'eggs', 'label': 'Eggs', 'checked': true, 'revision': 2},
          if (id == 'home')
            for (var i = 0; i < many; i++)
              {
                'id': 'n$i',
                'label': 'Item $i',
                'checked': false,
                'revision': 1,
              },
          if (id == 'home')
            for (final (i, label) in batch.indexed)
              {'id': 'b$i', 'label': label, 'checked': false, 'revision': 1},
          if (added && addedTo == id)
            {'id': 'rice', 'label': 'Rice', 'checked': false, 'revision': 1},
        ],
        '/api/tasks/v1/chores' => [
          if (due != null && assignedTo == id) bins(id),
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

/// [server] behind a sign-in that it can refuse, which has not ended unless [ended].
class _Refusing extends http.BaseClient {
  _Refusing(this.server);

  final _Server server;
  bool refuses = false, ended = false;

  /// The idempotency key and body of each change that was refused.
  final refused = <(String?, String)>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    http.StreamedResponse reply(int status, Object body, String type) =>
        http.StreamedResponse(
          Stream.value(utf8.encode(jsonEncode(body))),
          status,
          headers: {'content-type': type},
        );
    if (request.url.path == '/oauth/token' &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      return ended
          ? reply(400, {'error': 'invalid_grant'}, 'application/json')
          : reply(200, {
              'access_token': server.token,
              'refresh_token': 'refresh-again',
              'expires_in': 3600,
            }, 'application/json');
    }
    // Like a real server: a restored sign-in has to renew its token first.
    final anonymous = !request.headers.containsKey('authorization');
    if ((refuses || anonymous) && request.url.path.startsWith('/api/')) {
      if (request is http.Request && request.method != 'GET') {
        refused.add((request.headers['idempotency-key'], request.body));
      }
      return reply(401, {
        'type': 'urn:stube:problem:unauthenticated',
        'title': 'Unauthenticated',
        'status': 401,
      }, 'application/problem+json');
    }
    return server.send(request);
  }
}

const _screen = ValueKey('screen');
const picked = 'Tuesday, December 29, 2026';
const stale = 'Could not refresh. These tasks may be out of date.';

void main() {
  late Phone phone;
  late _Server server;
  late AccountSessions sessions;
  late AccountSession session;
  final offers = <Uri?>[];
  setUp(() async {
    phone = await Phone.create();
    final home = HouseholdServer();
    home.modules[homeId] = [
      navModule('tasks', 'Tasks', icon: 'list', routes: ['/tasks/lists/{id}']),
    ];
    offers.clear();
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
  Future<void> open(
    WidgetTester t, {
    bool enterTasks = true,
    ThemeData? theme,
  }) async {
    expect(generalOAuthApp.modules, contains('tasks'));
    t.view.physicalSize = const Size(390, 844);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    await t.pumpWidget(
      RepaintBoundary(
        key: _screen,
        child: MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: theme ?? StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server,
            nativeModules: tasksAt(() => DateTime(2026, 12, 27, 12)),
            webSession: WebSessionCleanup(FakeCookieStore()),
            openInBrowser: (_) => fail('browser handoff'),
            offerPage: (page) async => offers.add(page),
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
          ),
        ),
      ),
    );
    await settleOrFail(
      t,
      done: () => find.text('Tasks').evaluate().isNotEmpty,
      what: 'Tasks destination',
    );
    if (!enterTasks) return;
    await t.tap(find.text('Tasks').last);
    await t.pumpAndSettle();
    if (server.discovery != 403 && !server.guest) {
      expect(find.text('Milk'), findsOneWidget);
    }
  }

  Future<void> tap(WidgetTester t, String label) async {
    await reveal(t, label);
    await t.ensureVisible(find.text(label));
    await t.tap(find.text(label));
    await t.pumpAndSettle();
  }

  Future<void> tick(
    WidgetTester t,
    String name, {
    bool takeOver = false,
  }) async {
    await t.ensureVisible(taskBox(name, takeOver: takeOver));
    await t.tap(taskBox(name, takeOver: takeOver));
    await t.pumpAndSettle();
  }

  Future<void> pickDate(WidgetTester t, String typed) async {
    await t.ensureVisible(find.textContaining('first due date'));
    await t.tap(find.textContaining('first due date'));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Switch to input'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField).last, typed);
    await tap(t, 'OK');
  }

  Future<void> assign(WidgetTester t) async {
    await tap(t, 'Repeat weekly');
    await t.enterText(find.byType(TextField).first, 'Bins');
    await pickDate(t, '12/29/2026');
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

  group('a refused sign-in', () {
    late _Refusing refusing;
    late FakeBrowser browser;

    Future<void> until(WidgetTester t, Finder finder, String what) =>
        settleOrFail(t, done: () => finder.evaluate().isNotEmpty, what: what);

    /// Starts the whole app, as only it can sign in again, and opens Tasks.
    Future<void> start(WidgetTester t) async {
      t.view.physicalSize = const Size(390, 844);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      browser = FakeBrowser();
      server.households
        ..key = JsonWebKey.generate('RS256', keyBitLength: 2048)
        ..browser = browser;
      refusing = _Refusing(server);
      await t.pumpWidget(
        StubeApp(
          httpClient: refusing,
          openStorage: phone.open,
          secrets: phone.secrets,
          browser: browser,
          webviewCookies: FakeCookieStore(),
          debugServers: false,
          themeMode: ThemeMode.light,
        ),
      );
      await until(t, find.text('Tasks'), 'Tasks destination');
      await t.tap(find.text('Tasks').last);
      await until(t, find.text('Milk'), 'the list');
    }

    /// Reads again while the server refuses the sign-in.
    Future<void> refuseAndRefresh(WidgetTester t) async {
      refusing.refuses = true;
      // A form that is open has no menu. Coming back to the app reads again too.
      t.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await until(t, find.byType(MaterialBanner), 'the offer to sign in');
      await until(t, find.text(stale), 'what the page says about it');
    }

    Future<void> signInAgain(WidgetTester t, {String account = subject}) async {
      await t.tap(find.widgetWithText(TextButton, 'Sign in again'));
      final button = find.widgetWithText(FilledButton, 'Sign in');
      await until(t, button, 'the sign-in page');
      refusing.refuses = false;
      server
        ..households.freshAccount = account
        ..token = accessFor(homeId, account: account, fresh: true);
      await t.tap(button);
      await until(t, find.text('Tasks'), 'the signed-in shell');
      await t.pumpAndSettle();
      await t.tap(find.text('Tasks').last);
      await until(t, find.byType(TextField), 'Tasks again');
      await t.pumpAndSettle();
    }

    testWidgets('keeps the lists, the open form and what was typed', (t) async {
      server.due = '2026-12-29';
      await start(t);
      await t.enterText(find.byType(TextField).first, 'Butter');

      await refuseAndRefresh(t);

      expect(find.text('Shopping'), findsOneWidget);
      expect(find.text('Milk'), findsOneWidget);
      expect(find.text('Bins'), findsOneWidget);
      expect(find.textContaining('Sam'), findsWidgets);
      expect(find.text('Butter'), findsOneWidget);
      expect(find.text('Tasks unavailable'), findsNothing);
    });

    testWidgets('takes the lists away once it has ended', (t) async {
      await start(t);
      refusing
        ..refuses = true
        ..ended = true;
      await reveal(t, 'Refresh');
      await t.tap(find.text('Refresh'));
      await until(
        t,
        find.widgetWithText(FilledButton, 'Sign in'),
        'the sign-in page',
      );
      expect(find.text('Milk'), findsNothing);
    });

    testWidgets('sends a waiting change once after signing in again', (
      t,
    ) async {
      server.due = '2026-12-29';
      await start(t);
      refusing.refuses = true;
      await t.tap(taskBox('Bins'));
      await until(t, find.byType(MaterialBanner), 'the offer to sign in');
      expect(find.text('Milk'), findsOneWidget);
      expect(find.text('Retry'), findsOneWidget);

      await signInAgain(t);
      expect(server.writes, isEmpty, reason: 'nothing is sent by itself');
      await tap(t, 'Retry');

      // The client asked twice under one key before it gave up; neither was taken.
      expect(refusing.refused.toSet(), hasLength(1));
      expect(server.writes, [refusing.refused.first]);
      expect(find.text('Retry'), findsNothing);
    });

    testWidgets('sends no waiting change under another account', (t) async {
      server.due = '2026-12-29';
      await start(t);
      refusing.refuses = true;
      await t.tap(taskBox('Bins'));
      await until(t, find.byType(MaterialBanner), 'the offer to sign in');

      await signInAgain(t, account: 'stube:identity:account:other');

      expect(find.text('Retry'), findsNothing);
      expect(server.writes, isEmpty);
    });

    /// Goes from a refused read to Tasks under a new sign-in.
    Future<void> refuseAndSignInAgain(
      WidgetTester t, {
      String account = subject,
    }) async {
      await refuseAndRefresh(t);
      await signInAgain(t, account: account);
    }

    testWidgets('keeps a typed task across signing in again', (t) async {
      await start(t);
      await t.enterText(find.byType(TextField).first, 'Butter');

      await refuseAndSignInAgain(t);

      expect(find.text('Butter'), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      expect(server.writes, isEmpty, reason: 'nothing is sent by itself');
    });

    testWidgets('keeps an open task edit across signing in again', (t) async {
      server.kinds = true;
      await start(t);
      await t.ensureVisible(find.byTooltip('Edit Milk'));
      await t.tap(find.byTooltip('Edit Milk'));
      await t.pumpAndSettle();
      await t.enterText(find.widgetWithText(TextField, 'Milk'), 'Oat milk');

      await refuseAndSignInAgain(t);

      expect(find.text('Oat milk'), findsOneWidget);
      expect(find.text('Save'), findsOneWidget);
      expect(server.writes, isEmpty);
    });

    testWidgets('keeps a typed list name across signing in again', (t) async {
      await start(t);
      await tap(t, 'Rename');
      await t.enterText(
        find.widgetWithText(TextField, 'Shopping'),
        'Weekend shop',
      );

      await refuseAndSignInAgain(t);

      expect(find.text('Weekend shop'), findsOneWidget);
      expect(server.writes, isEmpty);
    });

    testWidgets('shows typed text to no other account', (t) async {
      await start(t);
      await t.enterText(find.byType(TextField).first, 'Butter');

      await refuseAndSignInAgain(t, account: 'stube:identity:account:other');

      expect(find.text('Butter'), findsNothing);
    });
  });

  test('what was left is handed out once, to its account and household', () {
    const left = 'draft';
    HeldForm kept() => HeldForm()
      ..watch('me', 'home', () => left)
      ..keep();

    final mine = kept();
    expect(mine.take('me', 'home'), left);
    expect(mine.take('me', 'home'), isNull);

    final otherAccount = kept()..signedIn('other');
    expect(otherAccount.take('me', 'home'), isNull);
    expect(kept().take('other', 'home'), isNull);

    final otherHousehold = kept();
    expect(otherHousehold.take('me', 'cabin'), isNull);
    expect(otherHousehold.take('me', 'home'), isNull);
  });

  for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
    testWidgets('has the background of Hub, ${theme.brightness.name}', (
      t,
    ) async {
      await open(t, theme: theme);
      expect(
        Material.of(t.element(find.text('Milk'))).color,
        theme.scaffoldBackgroundColor,
      );
    });
  }

  testWidgets('the list name box stands clear of the buttons', (t) async {
    await open(t);
    await tap(t, 'New list');
    final field = t.getRect(find.byType(TextField));
    Rect button(String label) => t.getRect(
      find.ancestor(
        of: find.text(label),
        matching: find.bySubtype<ButtonStyleButton>(),
      ),
    );
    final space = StubeTheme.light().extension<StubeTokens>()!.space2;
    expect(button('Create').top - field.bottom, greaterThanOrEqualTo(space));
  });

  testWidgets(
    'paired Watch refreshes without mounting Tasks and clears on logout',
    (t) async {
      platform(TargetPlatform.iOS);
      server.kinds = true;
      const channel = MethodChannel('dev.stube.general/watch');
      final messenger = t.binding.defaultBinaryMessenger;
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return null;
      });
      await open(t, enterTasks: false);
      Future<Map<Object?, Object?>> read(Map<String, Object?> args) async {
        final reply = await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(MethodCall('shopping', args)),
          null,
        );
        return channel.codec.decodeEnvelope(reply!) as Map<Object?, Object?>;
      }

      server.garden = 'Chores';
      server.assignedTo = 'garden';
      server.due = '2027-01-03';
      final first = await read({});
      expect(first['lists'], [
        {'id': 'home', 'name': 'Shopping', 'legacy': 'shopping'},
        {'id': 'garden', 'name': 'Chores'},
      ]);
      expect(first['items'], hasLength(1));
      expect(first['chores'], isEmpty);
      final selection = {'context': first['context'], 'list': 'garden'};
      final weekly = await read(selection);
      expect(weekly['items'], isEmpty);
      expect(weekly['chores'], [
        {'id': 'bins', 'title': 'Bins', 'due_on': '2027-01-03'},
      ]);
      server.due = '2027-01-10';
      server.includeEggs = true;
      final refresh = await read({'context': first['context'], 'list': 'home'});
      expect(refresh['items'], hasLength(2));
      expect((await read(selection))['chores'], [
        {'id': 'bins', 'title': 'Bins', 'due_on': '2027-01-10'},
      ]);
      await t.pumpWidget(const SizedBox.shrink());
      expect(calls, contains('invalidate'));
      expect(await read({}), {'status': 'signedOut'});
    },
  );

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
  group('private list', () {
    const everyone =
        'Everyone in this household except guests can see and edit this list.';
    const onlyYou = 'Only you can see and edit the tasks in this list.';
    setUp(() {
      server.kinds = true;
      server.sessionAccount = session.record.accountId;
    });

    testWidgets('groups lists by who sees them', (t) async {
      await open(t);
      await t.tap(find.byType(DropdownButton<String>).first);
      await t.pumpAndSettle();
      final tops = [
        for (final text in [
          'Only you',
          'Private',
          'Shared with the household',
          'Shopping',
        ])
          t.getTopLeft(find.text(text).last).dy,
      ];
      expect(tops, [...tops]..sort());
      // The chosen list stays readable on its background.
      final chosen = t.widget<Ink>(
        find
            .ancestor(
              of: find.text('Shopping').last,
              matching: find.byType(Ink),
            )
            .first,
      );
      expect(
        chosen.decoration,
        BoxDecoration(color: StubeTheme.light().colorScheme.primaryContainer),
      );
      // A heading is no choice.
      await t.tap(find.text('Only you').last);
      await t.pumpAndSettle();
      await t.tap(find.text('Private').last);
      await t.pumpAndSettle();
      expect(find.text('Milk'), findsNothing);
      expect(server.queries.last, 'own');
    });

    // Opt-in, for docs/household-tasks.md. The guide has the command.
    final shots = Platform.environment['GUIDE_SHOTS'];
    Future<void> save(WidgetTester t, String name) async {
      final screen = t.renderObject<RenderRepaintBoundary>(find.byKey(_screen));
      await t.runAsync(() async {
        final image = await screen.toImage(pixelRatio: 2);
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        await File('$shots/tasks/$name')
            .writeAsBytes(png!.buffer.asUint8List());
        image.dispose();
      });
    }

    testWidgets('household-tasks.md: the lists in Hub', (t) async {
      await t.runAsync(loadBundledFont);
      await open(t);
      t.view.physicalSize = const Size(390, 560);
      await t.pumpAndSettle();
      await t.tap(find.byType(DropdownButton<String>).first);
      await t.pumpAndSettle();
      await save(t, 'hub-lists.png');
    }, skip: shots == null);

    testWidgets('household-tasks.md: moving a task in Hub', (t) async {
      await t.runAsync(loadBundledFont);
      await open(t);
      t.view.physicalSize = const Size(390, 560);
      await t.pumpAndSettle();
      await t.ensureVisible(find.byTooltip('Edit Milk'));
      await t.tap(find.byTooltip('Edit Milk'));
      await t.pumpAndSettle();
      await tap(t, 'Move to …');
      await t.tap(find.widgetWithText(ListTile, 'Private'));
      await t.pumpAndSettle();
      await save(t, 'hub-move.png');
    }, skip: shots == null);

    testWidgets('household-tasks.md: deleted lists in Hub', (t) async {
      await t.runAsync(loadBundledFont);
      server.deleted = [
        {
          ...server.list('house', 'Move house'),
          'tasks': 5,
          'restorable_until': '2027-01-28T10:00:00Z',
        },
      ];
      await open(t);
      t.view.physicalSize = const Size(390, 560);
      await t.pumpAndSettle();
      await tap(t, 'Deleted lists');
      await save(t, 'hub-deleted.png');
    }, skip: shots == null);

    testWidgets('household-tasks.md: a pasted list in Hub', (t) async {
      await t.runAsync(loadBundledFont);
      await open(t);
      t.view.physicalSize = const Size(390, 560);
      await t.pumpAndSettle();
      await t.enterText(
        find.byType(TextField),
        '- Bread\n- Apples\n- Coffee\n- Washing powder',
      );
      await t.pumpAndSettle();
      await t.ensureVisible(find.text('Add 4 tasks'));
      await t.pumpAndSettle();
      await save(t, 'hub-paste.png');
    }, skip: shots == null);

    testWidgets('says who sees a new task', (t) async {
      final semantics = t.ensureSemantics();
      await open(t);
      expect(whoSees(everyone), findsOneWidget);
      await select(t, 'Private');
      expect(whoSees(onlyYou), findsOneWidget);
      expect(whoSees(everyone), findsNothing);
      expect(await taskListActions(t), isNot(contains('Edit list')));
      await expectLater(t, meetsGuideline(labeledTapTargetGuideline));
      await expectLater(t, meetsGuideline(textContrastGuideline));
      // A new list is for the household, whatever list is open.
      await tap(t, 'New list');
      expect(whoSees(everyone), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('leaves out the person for a weekly task in Private', (
      t,
    ) async {
      await open(t);
      await select(t, 'Private');
      await t.enterText(find.byType(TextField).first, 'Bins');
      await tap(t, 'Repeat weekly');
      expect(find.text('Assigned to'), findsNothing);
      await tap(t, 'Add');
      expect(find.text('Enter a task and date.'), findsOneWidget);
      await pickDate(t, '12/29/2026');
      await tap(t, 'Add');
      expect(server.assignedTo, 'own');
      expect(find.text('Weekly · Dec 29'), findsOneWidget);
      expect(taskBox('Bins'), findsOneWidget);
      await t.tap(find.byTooltip('Edit Bins'));
      await t.pumpAndSettle();
      expect(find.text('Assigned to'), findsNothing);
      expect(find.byType(DropdownButton<String>), findsOneWidget);
    });

    testWidgets('a guest finds only their own list', (t) async {
      server
        ..guest = true
        ..denyRoster = true;
      await open(t);
      expect(whoSees(onlyYou), findsOneWidget);
      expect(await taskListActions(t), [
        'Refresh',
        'Recently deleted',
        'Connect a phone',
      ]);
      expect(find.text('Tasks unavailable'), findsNothing);
    });
  });
  testWidgets('server without kinds shows one group', (t) async {
    await open(t);
    expect(find.textContaining('except guests'), findsNothing);
    await t.tap(find.byType(DropdownButton<String>).first);
    await t.pumpAndSettle();
    expect(find.text('Only you'), findsNothing);
    expect(find.text('Shared with the household'), findsNothing);
  });
  testWidgets('the field stands clear of the list without kinds', (t) async {
    await open(t);
    final list = t.getRect(find.byType(DropdownButton<String>).first);
    final field = t.getRect(find.byType(TextField));
    final space = StubeTheme.light().extension<StubeTokens>()!.space3;
    expect(field.top - list.bottom, greaterThanOrEqualTo(space));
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
    expect(
      find.text('Someone else changed this list. It is now “Pantry”.'),
      findsOneWidget,
    );
    expect(find.widgetWithText(TextField, 'Food'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    server.status = 200;
    await tap(t, 'Save');
    expect(jsonDecode(server.writes.last.$2), {'name': 'Food', 'revision': 2});
    expect(find.widgetWithText(TextField, 'Food'), findsNothing);
    expect(find.text('Food'), findsOneWidget);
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
    await t.tap(taskBox('Milk'));
    await t.pumpAndSettle();
    expect(top('Rice'), lessThan(top('Bins')));
    expect(top('Bins'), lessThan(top('Completed')));
    expect(top('Completed'), lessThan(top('Milk')));
    expect(top('Milk'), lessThan(top('Eggs')));
    expect(taskBoxes(done: true), findsNWidgets(2));
    await t.tap(taskBox('Milk'));
    await t.pumpAndSettle();
    expect(top('Milk'), lessThan(top('Rice')));
    expect(top('Rice'), lessThan(top('Bins')));
    expect(top('Bins'), lessThan(top('Completed')));
    expect(top('Completed'), lessThan(top('Eggs')));
    expect(taskBoxes(done: true), findsOneWidget);
  });

  testWidgets('completed only and undo', (t) async {
    await open(t);
    await tick(t, 'Milk');
    expect(find.text('Completed'), findsOneWidget);
    expect(taskBoxes(done: false), findsNothing);
    await tick(t, 'Milk');
    expect(find.text('Completed'), findsNothing);
    expect(taskBoxes(done: false), findsOneWidget);
  });

  group('many at once', () {
    TextField field(WidgetTester t) =>
        t.widget<TextField>(find.byType(TextField));

    /// Pastes behind what the field holds, as the system does.
    Future<void> paste(WidgetTester t, String text) async {
      final typed = field(t).controller!.text;
      await t.enterText(find.byType(TextField), '$typed$text');
      await t.pumpAndSettle();
    }

    testWidgets('adds each pasted line', (t) async {
      await open(t);
      await t.enterText(find.byType(TextField), 'Butter');
      await paste(t, 'Rice\r\nBread\nTwo eggs');
      expect(field(t).controller!.text, 'Butter\nRice\nBread\nTwo eggs');
      expect(find.text('Repeat weekly'), findsNothing);
      await tap(t, 'Add 4 tasks');
      expect(server.batch, ['Butter', 'Rice', 'Bread', 'Two eggs']);
      expect(find.text('Two eggs'), findsOneWidget);
      expect(field(t).controller!.text, '');
      expect(find.text('Repeat weekly'), findsOneWidget);
    });

    testWidgets('leaves out marks and empty lines', (t) async {
      await open(t);
      await paste(
        t,
        '- Rice\n\n* Bread\n•\tEggs\n[ ] Salt\n- [x] Tea - green\n   \n-\n2 lemons',
      );
      await tap(t, 'Add 6 tasks');
      expect(server.batch, [
        'Rice',
        'Bread',
        'Eggs',
        'Salt',
        'Tea - green',
        '2 lemons',
      ]);
    });

    testWidgets('leaves one pasted line to the field', (t) async {
      await open(t);
      await paste(t, 'Rice\n');
      expect(field(t).controller!.text, 'Rice');
      expect(find.text('Add'), findsOneWidget);
    });

    testWidgets('keeps the field ready after Enter', (t) async {
      await open(t);
      await t.showKeyboard(find.byType(TextField));
      await t.enterText(find.byType(TextField), 'Rice');
      await t.testTextInput.receiveAction(TextInputAction.done);
      await t.pumpAndSettle();
      expect(server.added, isTrue);
      expect(field(t).controller!.text, '');
      expect(field(t).focusNode!.hasFocus, isTrue);
    });

    testWidgets('names the line that is too long', (t) async {
      await open(t);
      await paste(t, 'Rice\n${'x' * 201}\nBread');
      expect(
        find.text('Task 2 has more than 200 characters: “${'x' * 40}…”'),
        findsOneWidget,
      );
      await tap(t, 'Add 3 tasks');
      expect(server.writes, isEmpty);
      await t.enterText(find.byType(TextField), 'Rice\n' * 101);
      await t.pumpAndSettle();
      expect(
        find.text('Add at most 100 tasks at once. These are 101.'),
        findsOneWidget,
      );
      await tap(t, 'Cancel');
      expect(find.text('Add'), findsOneWidget);
    });

    testWidgets('an older server adds nothing and keeps the lines', (t) async {
      await open(t);
      server.status = 405;
      await paste(t, 'Rice\nBread');
      await tap(t, 'Add 2 tasks');
      expect(
        find.textContaining('this server needs an update'),
        findsOneWidget,
      );
      expect(field(t).controller!.text, 'Rice\nBread');
    });
  });

  testWidgets('native household tasks', (t) async {
    await open(t);
    await tick(t, 'Milk');
    expect(taskBoxes(done: true), findsOneWidget);
    await assign(t);
    await tick(t, 'Bins');
    expect(find.text('Weekly · Sam · Jan 5'), findsOneWidget);
    expect(taskBoxes(done: true), findsOneWidget);
  });
  testWidgets('weekly retry keeps the draft until confirmed', (t) async {
    await open(t);
    server.status = 503;
    await assign(t);
    expect(find.text('Bins'), findsOneWidget);
    expect(find.text('First due date: $picked'), findsOneWidget);
    expect(find.text('Sam'), findsOneWidget);
    server.status = 200;
    await tap(t, 'Retry');
    expect(server.writes.last, server.writes.first);
    expect(find.text('Weekly · Sam · Dec 29'), findsOneWidget);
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
    await tick(t, 'Milk');
    expect(taskBoxes(done: true), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.textContaining('list changed'), findsOneWidget);
  });
  testWidgets('returning assignee ends takeover retry', (t) async {
    server.due = '2026-12-29';
    server.left = true;
    await open(t);
    server.left = false;
    server.status = 409;
    await tick(t, 'Bins', takeOver: true);
    expect(jsonDecode(server.writes.first.$2), {
      'due_on': '2026-12-29',
      'take_over': true,
    });
    expect(find.text('Weekly · Sam · Dec 29'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(taskBox('Bins'), findsOneWidget);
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
    await tick(t, 'Bins');
    server.status = 403;
    await tap(t, 'Retry');
    expect(server.writes.first.$1, isNotEmpty);
    expect(server.writes.last, server.writes.first);
    expect(find.text('Milk'), findsNothing);
    expect(find.textContaining('Sam'), findsNothing);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Tasks unavailable'), findsOneWidget);
  });

  double offset(WidgetTester t) => t
      .state<ScrollableState>(
        find
            .descendant(
              of: find.byType(ListView),
              matching: find.byType(Scrollable),
            )
            .first,
      )
      .position
      .pixels;

  void resume(WidgetTester t) {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      t.binding.handleAppLifecycleStateChanged(state);
    }
  }

  testWidgets('rows and scroll stay during a change and a refresh', (t) async {
    server.many = 30;
    await open(t);
    await t.drag(find.byType(ListView), const Offset(0, -600));
    await t.pumpAndSettle();
    final before = offset(t);
    expect(before, greaterThan(0));
    for (final act in [
      () => resume(t),
      () => t.widget<Checkbox>(taskBoxes(done: false).first).onChanged!(true),
    ]) {
      server.gate = Completer<void>();
      act();
      await t.pump();
      await t.pump();
      expect(find.text('Loading tasks…'), findsNothing);
      expect(find.text('Item 10'), findsOneWidget);
      expect(offset(t), before);
      server.gate!.complete();
      server.gate = null;
      await t.pumpAndSettle();
      expect(offset(t), before);
    }
  });

  testWidgets('failed refresh keeps rows marked stale', (t) async {
    await open(t);
    server.offline = true;
    await tap(t, 'Refresh');
    expect(find.text('Milk'), findsOneWidget);
    expect(find.text(stale), findsOneWidget);
    server.offline = false;
    await tap(t, 'Retry');
    expect(find.text('Milk'), findsOneWidget);
    expect(find.text(stale), findsNothing);
    expect(find.text('Retry'), findsNothing);
  });

  testWidgets('denial removes stale rows', (t) async {
    server.due = '2026-12-29';
    await open(t);
    server.offline = true;
    await tap(t, 'Refresh');
    server.offline = false;
    server.denyRoster = true;
    await tap(t, 'Retry');
    expect(find.text('Milk'), findsNothing);
    expect(find.textContaining('Sam'), findsNothing);
    expect(find.text(stale), findsNothing);
    expect(find.text('Tasks unavailable'), findsOneWidget);
  });

  group('after a refusal', () {
    Future<void> refused(WidgetTester t) async {
      server.discovery = 403;
      await open(t);
      expect(find.text('Tasks unavailable'), findsOneWidget);
    }

    void isBack() {
      expect(find.text('Milk'), findsOneWidget);
      expect(find.text('Tasks unavailable'), findsNothing);
    }

    testWidgets('Try again shows the tasks once access is back', (t) async {
      await refused(t);
      await tap(t, 'Try again');
      expect(find.text('Tasks unavailable'), findsOneWidget);
      server.discovery = 200;
      await tap(t, 'Try again');
      isBack();
    });

    testWidgets('Try again without a connection offers Refresh', (t) async {
      await refused(t);
      server
        ..discovery = 200
        ..offline = true;
      await tap(t, 'Try again');
      expect(find.text('Tasks unavailable'), findsNothing);
      server.offline = false;
      await tap(t, 'Refresh');
      isBack();
    });

    testWidgets('the tasks load when the app comes back', (t) async {
      await refused(t);
      server.discovery = 200;
      resume(t);
      await t.pumpAndSettle();
      isBack();
    });

    testWidgets('the tasks load when the page is opened again', (t) async {
      await refused(t);
      await t.tap(find.text('Settings').last);
      await t.pumpAndSettle();
      server.discovery = 200;
      await t.tap(find.text('Tasks').last);
      await t.pumpAndSettle();
      isBack();
    });
  });

  testWidgets('lost change offline keeps one Retry', (t) async {
    await open(t);
    server.offline = true;
    await tick(t, 'Milk');
    expect(find.text('Milk'), findsOneWidget);
    expect(find.text('Couldn’t confirm the change to “Milk”.'), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    server.offline = false;
    await tap(t, 'Retry');
    expect(taskBoxes(done: true), findsOneWidget);
    expect(find.text(stale), findsNothing);
  });

  testWidgets('tasks_offers_the_open_list', (t) async {
    await open(t);
    const lists = '/app/tasks/lists/stube:tasks:list:';
    expect(offers.last!.path, '${lists}home');
    await newList(t);
    await select(t, 'Shopping');
    expect(offers.last!.path, '${lists}home');
    server.queries.clear();
    await select(t, 'Garden');
    expect(offers.last!.path, '${lists}garden');
    expect(server.queries.toSet(), hasLength(1), reason: 'only the new list');
  });

  testWidgets('another list never shows the previous rows', (t) async {
    await open(t);
    await newList(t);
    await select(t, 'Shopping');
    server.offline = true;
    await select(t, 'Garden');
    expect(find.text('Milk'), findsNothing);
  });

  testWidgets('household switch drops stale rows', (t) async {
    await open(t);
    server.offline = true;
    await tap(t, 'Refresh');
    server.offline = false;
    await t.tap(find.text('Settings').last);
    await t.pumpAndSettle();
    await tap(t, 'Household');
    await t.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
    );
    await settleOrFail(
      t,
      done: () => find.text('Music').evaluate().isNotEmpty,
      what: 'the Cabin household',
    );
    expect(find.text('Milk', skipOffstage: false), findsNothing);
    expect(find.text(stale, skipOffstage: false), findsNothing);
  });

  testWidgets('first due date picker: locale, keyboard, large text', (t) async {
    t.platformDispatcher.localeTestValue = const Locale('de', 'DE');
    t.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(t.platformDispatcher.clearAllTestValues);
    final semantics = t.ensureSemantics();
    await open(t);
    await tap(t, 'Repeat weekly');
    final button = find.widgetWithText(OutlinedButton, 'Choose first due date');
    await t.ensureVisible(button);
    expect(
      t.getSemantics(button),
      isSemantics(label: 'Choose first due date', isButton: true),
    );
    Focus.of(t.element(find.text('Choose first due date'))).requestFocus();
    await t.pump();
    await t.sendKeyEvent(LogicalKeyboardKey.enter);
    await t.pumpAndSettle();
    expect(find.byType(DatePickerDialog), findsOneWidget);
    expect(t.takeException(), isNull);
    await t.tap(find.byTooltip('Zur Texteingabe wechseln'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField).last, '29.12.2026');
    await t.tap(find.text('OK'));
    await t.pumpAndSettle();
    expect(
      find.text('First due date: Dienstag, 29. Dezember 2026'),
      findsOneWidget,
    );
    semantics.dispose();
  });
}

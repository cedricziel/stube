import 'dart:async';
import 'dart:convert';

import 'package:flutter/gestures.dart' show PointerDeviceKind, kSecondaryButton;
import 'package:flutter/semantics.dart' show CustomSemanticsAction;
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/device_zone.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/refusing_client.dart';
import 'support/task_box.dart';
import 'support/task_list_menu.dart';
import 'support/tasks_at.dart';

typedef _Row = Map<String, Object?>;

/// A Tasks server with one item, one chore and an empty second list.
class _Server extends NativeServer {
  _Server(super.households);

  /// Older servers send no `deletable` and offer no corrections.
  bool modern = true;

  /// Whether the lists say who sees them, with a private one among them.
  bool kinds = false;

  /// Whether a person can add lists of their own, and those they deleted.
  bool adds = false;
  final deleted = <_Row>[];

  /// What was deleted from the first list. Older servers cannot say.
  List<_Row>? recent = [];

  /// What the server says about a refused field.
  String? why;

  /// The field it is about.
  String whyAt = '/name';

  /// Applies writes and drops their replies.
  bool lose = false;

  /// How often the tasks of a list were read.
  int reads = 0;

  /// Holds the replies to writes until it completes.
  Completer<void>? gate;

  /// Fails writes with this status and problem type.
  int status = 200;
  String problem = 'conflict';

  /// Answers writes that [gate] held with this status.
  int lateStatus = 200;

  /// Who can edit the household.
  var members = ['Sam', 'Alex'];

  /// The account of Sam, where it matters that it is the person's own.
  String me = 'sam';

  /// Item reads fail.
  bool broken = false;

  /// What household search answers.
  var hits = <_Row>[];

  /// Task reads are refused, as after the member lost access.
  bool forbidden = false;

  /// Whether discovery says that a phone can sync Tasks.
  bool forPhones = false;

  /// The shares of lists, and the changes to them.
  final shares = <_Row>[];
  final shareWrites = <String>[];
  int shareStatus = 200;

  /// Which list holds the tasks.
  String filled = 'home';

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
    if (path case ['lists']) {
      final made = {...body, 'id': body['name'], 'legacy': null, 'revision': 0};
      lists.add(made);
      return made;
    }
    if (path case ['lists', final id, 'take-over']) {
      return lists.singleWhere((list) => list['id'] == id)
        ..remove('can_take_over')
        ..addAll({'owner': me, 'can_change': true});
    }
    if (path case ['lists', final id, 'restore']) {
      final back = deleted.singleWhere((row) => row['id'] == id);
      deleted.remove(back);
      lists.add({...back}..remove('restorable_until'));
      return back;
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
    if (path.last == 'move') {
      rows.remove(row);
      return {...row, 'id': 'new'};
    }
    if (method == 'DELETE') {
      if (path.first != 'lists') {
        return _deletion(rows, (other) => other == row);
      }
      rows.remove(row);
      if (row['kind'] == 'added') {
        deleted.add({...row, 'restorable_until': '2027-01-28T10:00:00Z'});
      }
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

  /// The core's shares, with one page that is about an object or names the account.
  http.StreamedResponse _share(http.BaseRequest request) {
    if (request.method == 'GET') {
      final object = request.url.queryParameters['object'];
      return _json({
        'items': [
          for (final share in shares)
            if (object == null
                ? share['subject'] == me
                : (share['object']! as _Row)['id'] == object)
              share,
        ],
        'next_cursor': null,
      });
    }
    final text = (request as http.Request).body;
    final body = text.isEmpty ? <String, Object?>{} : jsonDecode(text) as _Row;
    shareWrites.add(
      '${request.method} ${body['subject'] ?? ''} ${body['role'] ?? ''}',
    );
    if (shareStatus != 200) {
      return _json({
        'type': 'urn:stube:problem:conflict',
        'status': shareStatus,
      }, shareStatus);
    }
    final id = request.url.pathSegments.last;
    if (request.method == 'DELETE') {
      shares.removeWhere((share) => share['id'] == id);
      return _json(<String, Object?>{});
    }
    if (request.method == 'PATCH') {
      return _json(
        shares.singleWhere((share) => share['id'] == id)..addAll(body),
      );
    }
    shares.add(
      _sharedWith(
        body['subject']! as String,
        role: body['role']! as String,
        object: body['object']! as String,
      ),
    );
    return _json(shares.last);
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    if (path == '/api/v1/household/members') {
      return _json({
        'items': [
          for (final name in members)
            {
              'id': name == 'Sam' ? me : name.toLowerCase(),
              'display_name': name,
              'username': name.toLowerCase(),
              'role': 'member',
            },
        ],
      });
    }
    if (path.startsWith('/api/v1/shares')) return _share(request);
    if (path == '/api/v1/search') {
      return _json({'facets': <Object>[], 'facets_exact': true, 'items': hits});
    }
    if (forPhones && path == '/.well-known/stube') {
      return households.client.send(request);
    }
    if (!path.startsWith('/api/tasks/v1/')) return super.send(request);
    final parts = request.url.pathSegments.sublist(3);
    if (forbidden) {
      return _json({
        'type': 'urn:stube:problem:forbidden',
        'title': 'Forbidden',
        'status': 403,
      }, 403);
    }
    if (request.method == 'GET') {
      if (broken && parts.first == 'shopping') {
        return _json({'title': 'Broken', 'status': 500}, 500);
      }
      if (parts case ['lists', _, 'deletions']) {
        final rows = recent;
        if (rows == null) {
          return _json({'type': 'urn:stube:problem:not-found'}, 404);
        }
        return _json({'items': rows, 'next_cursor': null});
      }
      if (parts.first == 'shopping') reads++;
      final here = request.url.queryParameters['list_id'] == filled;
      return _json({
        'items': switch (parts.first) {
          'lists'
              when adds && request.url.queryParameters['deleted'] == 'true' =>
            deleted,
          'lists' => [
            for (final list in lists)
              {
                ...list,
                if (modern)
                  'deletable':
                      list['legacy'] == null && list['kind'] != 'private',
                if (kinds) 'kind': list['kind'] ?? 'shared',
              },
            if (kinds)
              {
                'id': 'own',
                'name': 'Private',
                'legacy': null,
                'revision': 1,
                'deletable': false,
                'kind': 'private',
              },
          ],
          'shopping' => here ? items : <_Row>[],
          _ => here ? chores : <_Row>[],
        },
        'next_cursor': null,
      });
    }
    if (status != 200) {
      return _json({
        'type': 'urn:stube:problem:$problem',
        'status': status,
        if (why != null)
          'errors': [
            {'pointer': whyAt, 'detail': why},
          ],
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
    await gate?.future;
    if (lose) throw http.ClientException('lost');
    if (lateStatus != 200) {
      return _json({
        'type': 'urn:stube:problem:$problem',
        'status': lateStatus,
      }, lateStatus);
    }
    return _json(reply);
  }
}

/// A share of the list "Move house".
_Row _sharedWith(
  String subject, {
  String role = 'viewer',
  String object = 'stube:tasks:added:house',
}) => {
  'id': 'share-$subject',
  'subject': subject,
  'role': role,
  'etag': '"1"',
  'expires_at': null,
  'audience': null,
  'created_at': '2026-01-01T00:00:00Z',
  'created_by': 'sam',
  'object': {
    'id': object,
    'type': 'tasks/added',
    'title': 'Move house',
    'icon': 'list',
    'deep_link': '/tasks',
    'updated_at': '2026-01-01T00:00:00Z',
  },
};

_Row _hit(String type, String title, String link) => {
  'id': 'stube:tasks:$type:$title',
  'title': title,
  'type': 'tasks/$type',
  'deep_link': link,
  'icon': 'list',
  'score': 1.0,
  'snippet': '',
  'updated_at': '2026-01-01T00:00:00Z',
};

const _trip = '/tasks/lists/stube:tasks:list:trip';

void main() {
  late Phone phone;
  late _Server server;
  late AccountSessions sessions;
  late AccountSession session;
  late RefusingClient refusing;
  late DateTime now;
  var signedOut = 0;

  /// The language of the running app, which a test can change under an open page.
  final spoken = ValueNotifier(StubeLanguage.english);
  final scale = ValueNotifier(1.0);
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
    refusing = RefusingClient(server);
    now = DateTime(2026, 12, 27, 12);
    signedOut = 0;
    final signed = await signInTo(phone, refusing);
    sessions = signed.sessions;
    session = signed.session;
  });
  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester t, {
    bool visit = true,
    StubeLanguage language = StubeLanguage.english,
    double textScale = 1,
  }) async {
    t.view.physicalSize = const Size(390, 844);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    spoken.value = language;
    scale.value = textScale;
    await t.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => ValueListenableBuilder(
          valueListenable: scale,
          builder: (context, scale, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(scale)),
            child: child!,
          ),
          child: ValueListenableBuilder(
            valueListenable: spoken,
            child: child,
            builder: (_, language, child) =>
                StubeLanguageScope(language: language, child: child!),
          ),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: refusing,
          nativeModules: tasksAt(() => now),
          webSession: WebSessionCleanup(FakeCookieStore()),
          openInBrowser: (_) => fail('browser handoff'),
          onSignInAgain: () {},
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    await settleOrFail(
      t,
      done: () => find.text('Tasks').evaluate().isNotEmpty,
      what: 'Tasks destination',
    );
    if (!visit) {
      await t.pumpAndSettle();
      return;
    }
    await t.tap(find.text('Tasks').last);
    await t.pumpAndSettle();
  }

  Future<void> press(WidgetTester t, Finder finder) async {
    await t.ensureVisible(finder);
    await t.pumpAndSettle();
    await t.tap(finder);
    await t.pumpAndSettle();
  }

  Future<void> tap(WidgetTester t, String label) async {
    await reveal(t, label);
    await press(t, find.text(label));
  }

  Future<void> edit(WidgetTester t, String name) =>
      press(t, find.byTooltip('Edit $name'));
  Future<void> name(WidgetTester t, String value) =>
      t.enterText(find.widgetWithText(TextField, 'Name'), value);
  Future<void> select(WidgetTester t, String list) async {
    await press(t, find.byType(DropdownButton<String>).first);
    await press(t, find.text(list).last);
  }

  Future<void> rightClick(WidgetTester t, Finder finder) async {
    await t.ensureVisible(finder);
    await t.pumpAndSettle();
    await t.tap(finder, buttons: kSecondaryButton);
    await t.pumpAndSettle();
  }

  List<String> offered(WidgetTester t) => [
    for (final text in t.widgetList<Text>(
      find.descendant(
        of: find.byType(PopupMenuItem<VoidCallback>),
        matching: find.byType(Text),
      ),
    ))
      text.data!,
  ];
  Future<void> choose(WidgetTester t, String label) => press(
    t,
    find.descendant(
      of: find.byType(PopupMenuItem<VoidCallback>),
      matching: find.text(label),
    ),
  );

  group('recently deleted', () {
    const until = '2027-01-29T10:00:00Z';
    void delete() {
      server.recent = [
        for (final (id, gone) in [
          server._deletion(server.items, (_) => true),
          server._deletion(server.chores, (_) => true),
        ].indexed)
          {
            'id': (gone as _Row)['deletion_id'],
            'names': id == 0 ? ['Mlik'] : ['Bread', 'Eggs', 'Rice'],
            'count': id == 0 ? 1 : 12,
            'restorable_until': until,
          },
      ];
    }

    testWidgets('restores what a phone deleted', (t) async {
      delete();
      final semantics = t.ensureSemantics();
      await open(t);
      expect(find.text('Mlik'), findsNothing);
      await tap(t, 'Recently deleted');
      expect(find.text('Can be restored until Jan 29, 2027'), findsOneWidget);
      expect(find.text('12 completed tasks'), findsOneWidget);
      expect(
        find.text('Bread, Eggs, Rice and 9 more, until Jan 29, 2027'),
        findsOneWidget,
      );
      expect(
        find.bySemanticsLabel('Restore 12 completed tasks'),
        findsOneWidget,
      );
      await expectLater(t, meetsGuideline(labeledTapTargetGuideline));
      await press(t, find.text('Restore').first);
      expect(find.text('Restored “Mlik”.'), findsOneWidget);
      expect(find.text('Mlik'), findsOneWidget);
      expect(server.writes, ['POST deletions/0/restore']);
      semantics.dispose();
    });

    testWidgets('says when it is too late', (t) async {
      delete();
      await open(t);
      await tap(t, 'Recently deleted');
      server
        ..status = 404
        ..problem = 'not-found'
        ..recent = [];
      await press(t, find.text('Restore').first);
      expect(find.text('“Mlik” cannot be restored any more.'), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      await tap(t, 'Recently deleted');
      expect(
        find.text('Nothing was deleted from this list in the last 30 days.'),
        findsOneWidget,
      );
    });

    testWidgets('answers in view of a person at the end of a long list', (
      t,
    ) async {
      server.items.addAll([
        for (var i = 1; i <= 30; i++)
          {'id': 'n$i', 'label': 'Task $i', 'checked': false, 'revision': 1},
      ]);
      await open(t);
      await t.scrollUntilVisible(
        taskBox('Task 30'),
        300,
        scrollable: find.byType(Scrollable).first,
      );
      await t.pumpAndSettle();
      expect(taskListMenu.hitTestable(), findsNothing);
      server
        ..status = 404
        ..problem = 'not-found';
      await press(t, taskBox('Task 30'));
      final late = find.text('“Task 30”: That task was already removed.');
      expect(late.hitTestable(), findsOneWidget);
      expect(taskListMenu.hitTestable(), findsNothing);
      expect(
        t
            .widget<Semantics>(
              find.ancestor(of: late, matching: find.byType(Semantics)).first,
            )
            .properties
            .liveRegion,
        isTrue,
      );
    });

    testWidgets('says when the server cannot tell', (t) async {
      server.recent = null;
      await open(t);
      await tap(t, 'Recently deleted');
      expect(
        find.text('This server needs an update to show deleted tasks.'),
        findsOneWidget,
      );
      // The list itself is gone.
      await select(t, 'Trip');
      server.lists.removeLast();
      await tap(t, 'Recently deleted');
      expect(find.text('That list was removed.'), findsOneWidget);
    });

    testWidgets('closes with lost access', (t) async {
      delete();
      await open(t);
      server.forbidden = true;
      await tap(t, 'Recently deleted');
      expect(find.byType(BottomSheet), findsNothing);
      expect(find.text('Mlik'), findsNothing);
      expect(find.text('Recently deleted'), findsNothing);
    });

    for (final (language, scale) in [
      (StubeLanguage.german, 1.0),
      (StubeLanguage.germanFormal, 2.0),
    ]) {
      testWidgets('is in $language', (t) async {
        delete();
        await open(t, language: language, textScale: scale);
        await tap(t, 'Zuletzt gelöscht');
        expect(
          find.textContaining('Bread, Eggs, Rice und 9 weitere, bis '),
          findsOneWidget,
        );
        await press(t, find.text('Wiederherstellen').first);
        expect(find.text('„Mlik“ wurde wiederhergestellt.'), findsOneWidget);
      });
    }
  });

  testWidgets('a right click on a task offers what its row and form do', (
    t,
  ) async {
    await open(t);
    await rightClick(t, find.text('Mlik'));
    expect(find.bySemanticsLabel('Actions for Mlik'), findsOneWidget);
    expect(offered(t), ['Done', 'Edit', 'Delete']);
    await choose(t, 'Delete');
    expect(find.text('Deleted “Mlik”.'), findsOneWidget);
    expect(server.writes, ['DELETE shopping/milk?revision=1']);
    await tap(t, 'Undo delete');

    await rightClick(t, find.text('Mlik'));
    await choose(t, 'Done');
    expect(server.bodies.last, {'checked': true, 'revision': 1});
    await rightClick(t, find.text('Mlik'));
    expect(offered(t).first, 'Undo');
    await choose(t, 'Edit');
    expect(find.widgetWithText(TextField, 'Mlik'), findsOneWidget);
  });

  testWidgets('press and hold opens the menu of a weekly task', (t) async {
    server.chores.single['assignee'] = null;
    await open(t);
    await t.ensureVisible(find.text('Bins'));
    await t.longPress(find.text('Bins'));
    await t.pumpAndSettle();
    expect(offered(t), ['Complete and take over', 'Edit', 'Delete']);
    await choose(t, 'Complete and take over');
    expect(server.writes, ['POST chores/bins/complete']);
    expect(server.bodies.single, {'due_on': '2026-12-29', 'take_over': true});
  });

  testWidgets('Shift+F10 opens the menu and Escape gives the focus back', (
    t,
  ) async {
    await open(t);
    FocusNode focus() => FocusManager.instance.primaryFocus!;
    bool onBox() =>
        focus().context?.findAncestorWidgetOfExactType<Checkbox>() ==
        t.widget(taskBox('Mlik'));
    for (var presses = 0; presses < 20 && !onBox(); presses++) {
      await t.sendKeyEvent(LogicalKeyboardKey.tab);
      await t.pump();
    }
    expect(onBox(), isTrue);
    await t.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await t.sendKeyEvent(LogicalKeyboardKey.f10);
    await t.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await t.pumpAndSettle();
    expect(offered(t), ['Done', 'Edit', 'Delete']);
    await t.sendKeyEvent(LogicalKeyboardKey.escape);
    await t.pumpAndSettle();
    expect(offered(t), isEmpty);
    expect(onBox(), isTrue);
  });

  testWidgets('a screen reader finds the buttons of a task and its actions', (
    t,
  ) async {
    final semantics = t.ensureSemantics();
    await open(t);
    expect(
      t.getSemantics(find.text('Mlik')),
      isSemantics(
        label: 'Mlik',
        customActions: const [
          CustomSemanticsAction(label: 'Done'),
          CustomSemanticsAction(label: 'Edit'),
          CustomSemanticsAction(label: 'Delete'),
        ],
      ),
    );
    expect(
      t.getSemantics(taskBox('Mlik')),
      isSemantics(
        label: 'Complete Mlik',
        hasCheckedState: true,
        isChecked: false,
        hasTapAction: true,
      ),
    );
    semantics.dispose();
  });

  testWidgets('a single and a weekly task have the same row', (t) async {
    server.chores.single['assignee'] = null;
    for (final scale in [1.0, 2.0]) {
      await open(t, textScale: scale);
      final field = t.getRect(find.byType(TextField).first);
      for (final (name, box) in [
        ('Mlik', taskBox('Mlik')),
        ('Bins', taskBox('Bins', takeOver: true)),
      ]) {
        await t.ensureVisible(box);
        await t.pumpAndSettle();
        final touch = t.getRect(box);
        expect(touch.size, const Size.square(kMinInteractiveDimension));
        expect(touch.center.dx - Checkbox.width / 2, field.left);
        final words = t.getRect(find.text(name));
        expect(words.top, lessThan(touch.center.dy));
        expect(words.left, touch.right);
      }
      expect(find.text('Whoever completes it takes it over.'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a new task has one row until somebody uses it', (t) async {
    final add = find.widgetWithText(FilledButton, 'Add');
    final weekly = find.text('Repeat weekly');
    bool enabled() => t.widget<FilledButton>(add).enabled;
    await open(t);
    final field = find.byType(TextField);
    expect(t.getCenter(add).dy, t.getCenter(field).dy);
    expect(t.getTopLeft(add).dx, greaterThan(t.getTopRight(field).dx));
    expect(enabled(), isFalse);
    expect(weekly, findsNothing);

    await press(t, field);
    await press(t, weekly);
    expect(find.text('Choose first due date'), findsOneWidget);
    await press(t, weekly);
    expect(weekly, findsOneWidget, reason: 'its field still has the focus');
    await t.enterText(field, 'Rice');
    await t.pump();
    expect(enabled(), isTrue);
    FocusManager.instance.primaryFocus!.unfocus();
    await t.pumpAndSettle();
    expect(weekly, findsOneWidget, reason: 'something was typed');
    await t.enterText(field, ' ');
    FocusManager.instance.primaryFocus!.unfocus();
    await t.pumpAndSettle();
    expect(enabled(), isFalse);
    expect(weekly, findsNothing);

    // The rows move up under the pointer as it leaves the empty field.
    await press(t, field);
    final pointer = await t.startGesture(
      t.getCenter(taskBox('Mlik')),
      kind: PointerDeviceKind.mouse,
    );
    FocusManager.instance.primaryFocus!.unfocus();
    await t.pump();
    expect(weekly, findsNothing);
    await pointer.up();
    await t.pumpAndSettle();
    expect(server.writes, ['PUT shopping/milk/checked']);
    await t.pumpWidget(const SizedBox());

    // Large text leaves the field no room beside the button.
    await open(t, textScale: 2);
    expect(add, findsNothing);
    await press(t, field);
    expect(t.getTopLeft(add).dy, greaterThan(t.getBottomLeft(weekly).dy));
  });

  testWidgets('a few words on a phone open who sees the list', (t) async {
    final semantics = t.ensureSemantics();
    server.kinds = true;
    await open(t);
    final sentence = find.textContaining('can see and edit this list.');
    final words = find.text('Shared with the household');
    Matcher said(bool open) => isSemantics(
      isButton: true,
      hasExpandedState: true,
      isExpanded: open,
      hasTapAction: true,
    );
    expect(sentence, findsNothing);
    expect(whoSees('can see and edit this list.'), findsOneWidget);
    expect(t.getSemantics(words), said(false));
    await press(t, words);
    expect(sentence, findsOneWidget);
    expect(t.getSemantics(words), said(true));
    // Another list starts with the few words again.
    await select(t, 'Private');
    expect(find.text('Only you'), findsOneWidget);
    expect(find.textContaining('can see and edit'), findsNothing);
    semantics.dispose();
  });

  testWidgets('the field takes more words without a tap as its form changes', (
    t,
  ) async {
    await open(t);
    await press(t, find.byType(TextField));
    Future<void> type(String text) async {
      expect(t.testTextInput.hasAnyClients, isTrue, reason: text);
      t.testTextInput.enterText(text);
      await t.pumpAndSettle();
      expect(
        t.widget<TextField>(find.byType(TextField)).controller!.text,
        text,
      );
    }

    await type('Rice\nBread');
    await type('Rice\nBread\nEggs');
    await press(t, find.text('Cancel'));
    await type('Salt');
    await type('Salt\nTea');
    await press(t, find.text('Add 2 tasks'));
    await type('Oil');
    for (final size in [2.0, 1.0]) {
      scale.value = size;
      await t.pumpAndSettle();
      await type('Oil $size');
    }
  });

  testWidgets('a weekly task says when it is due', (t) async {
    for (final (day, english, german) in [
      (27, 'Dec 29', '29. Dez.'),
      (28, 'Tomorrow', 'Morgen'),
      (29, 'Today', 'Heute'),
      (30, 'Overdue · Dec 29', 'Überfällig · 29. Dez.'),
    ]) {
      now = DateTime(2026, 12, day, 23, 30);
      await open(t);
      expect(find.text('Weekly · Sam · $english'), findsOneWidget);
      await expectLater(t, meetsGuideline(textContrastGuideline));
      spoken.value = StubeLanguage.german;
      await t.pumpAndSettle();
      expect(find.text('Jede Woche · Sam · $german'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a weekly task is due by the day of the phone', (t) async {
    // Dart can keep the zone that Hub started in.
    now = DateTime(2026, 12, 28, 23, 30);
    Duration? ahead = const Duration(hours: 9);
    final messages = t.binding.defaultBinaryMessenger
      ..setMockMethodCallHandler(
        deviceZoneChannel,
        (_) async => switch (ahead) {
          final ahead? => {
            'name': 'Asia/Tokyo',
            'offset': (now.timeZoneOffset + ahead).inSeconds,
          },
          null => null,
        },
      );
    addTearDown(
      () => messages.setMockMethodCallHandler(deviceZoneChannel, null),
    );
    Future<void> comeBack() async {
      t.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpAndSettle();
    }

    await open(t);
    expect(find.text('Weekly · Sam · Today'), findsOneWidget);
    await edit(t, 'Bins');
    await press(t, find.textContaining('Due date:'));
    expect(
      t.widget<CalendarDatePicker>(find.byType(CalendarDatePicker)).currentDate,
      DateTime(2026, 12, 29),
    );
    await press(t, find.text('Cancel').last);
    await press(t, find.text('Cancel'));

    // The day is right without the server too.
    server.broken = true;
    ahead = const Duration(hours: 33);
    await comeBack();
    expect(find.text('Weekly · Sam · Overdue · Dec 29'), findsOneWidget);
    ahead = null;
    await comeBack();
    expect(find.text('Weekly · Sam · Tomorrow'), findsOneWidget);
  });

  testWidgets('a page left open follows the day', (t) async {
    now = DateTime(2026, 12, 28, 23, 59);
    final messages = t.binding.defaultBinaryMessenger
      ..setMockMethodCallHandler(deviceZoneChannel, (_) async => null);
    addTearDown(
      () => messages.setMockMethodCallHandler(deviceZoneChannel, null),
    );
    await open(t);
    expect(find.text('Weekly · Sam · Tomorrow'), findsOneWidget);
    now = DateTime(2026, 12, 29);
    await t.pump(const Duration(minutes: 1));
    await t.pump();
    expect(find.text('Weekly · Sam · Today'), findsOneWidget);
  });

  group('several ticks', () {
    setUp(() {
      server.items.addAll([
        for (final name in ['Eggs', 'Rice', 'Salt'])
          {
            'id': name.toLowerCase(),
            'label': name,
            'checked': false,
            'revision': 1,
          },
      ]);
    });

    /// Ticks them without waiting, and holds the first answer.
    Future<void> tickAll(WidgetTester t, List<String> names) async {
      server.gate = Completer<void>();
      for (final name in names) {
        await t.tap(taskBox(name));
        await t.pump();
      }
    }

    void answer() {
      server.gate!.complete();
      server.gate = null;
    }

    bool? ticked(WidgetTester t, String name) =>
        t.widget<Checkbox>(taskBox(name)).value;

    testWidgets('are all taken and sent one after another', (t) async {
      await open(t);
      final reads = server.reads;
      final places = [
        for (final name in ['Mlik', 'Eggs', 'Rice', 'Salt', 'Bins'])
          t.getTopLeft(taskBox(name)),
      ];
      await tickAll(t, ['Mlik', 'Bins', 'Eggs', 'Rice']);
      expect(taskBoxes(done: true), findsNWidgets(4));
      expect(server.writes, ['PUT shopping/milk/checked']);

      answer();
      await t.pump(const Duration(milliseconds: 600));
      expect(server.writes, [
        'PUT shopping/milk/checked',
        'POST chores/bins/complete',
        'PUT shopping/eggs/checked',
        'PUT shopping/rice/checked',
      ]);
      expect(server.reads, reads);
      expect([
        for (final name in ['Mlik', 'Eggs', 'Rice', 'Salt', 'Bins'])
          t.getTopLeft(taskBox(name)),
      ], places);

      await t.pumpAndSettle();
      expect(server.reads, reads + 1);
      expect(find.text('Completed'), findsOneWidget);
      // The weekly one starts again.
      expect(ticked(t, 'Bins'), isFalse);
    });

    testWidgets('one that waits is taken back unsent', (t) async {
      await open(t);
      await tickAll(t, ['Mlik', 'Eggs', 'Eggs', 'Mlik']);
      expect(ticked(t, 'Eggs'), isFalse);
      expect(ticked(t, 'Mlik'), isTrue, reason: 'it is on its way');
      answer();
      await t.pump();
      await t.pump();
      // Its answer is there, and the list was not read yet.
      await t.tap(taskBox('Mlik'));
      await t.pumpAndSettle();
      expect(server.writes, [
        'PUT shopping/milk/checked',
        'PUT shopping/milk/checked',
      ]);
      expect(server.bodies.last, {'checked': false, 'revision': 2});
      expect(taskBoxes(done: true), findsNothing);
    });

    testWidgets('a refused one goes back alone and is named', (t) async {
      await open(t);
      server.items.removeWhere((row) => row['id'] == 'eggs');
      await tickAll(t, ['Mlik', 'Eggs', 'Rice']);
      answer();
      await t.pumpAndSettle();
      expect(server.writes, hasLength(3));
      expect(
        find.text('“Eggs”: That task was already removed.'),
        findsOneWidget,
      );
      expect(taskBoxes(done: true), findsNWidgets(2));
      expect(find.text('Retry'), findsNothing);
    });

    testWidgets('the others wait while an answer is lost', (t) async {
      await open(t);
      await tickAll(t, ['Mlik', 'Eggs', 'Rice']);
      server.lose = true;
      answer();
      await t.pumpAndSettle();
      expect(server.writes, ['PUT shopping/milk/checked']);
      expect(
        find.text(
          'Couldn’t confirm the change to “Mlik”. 2 more changes wait.',
        ),
        findsOneWidget,
      );
      expect(ticked(t, 'Mlik'), isFalse);
      await t.tap(taskBox('Salt'));
      await t.pumpAndSettle();
      expect(ticked(t, 'Salt'), isFalse);

      server.lose = false;
      // The second tap comes before the button is gone.
      await t.tap(find.text('Retry'));
      await t.tap(find.text('Retry'));
      await t.pumpAndSettle();
      // The server knew the key of the first one.
      expect(server.writes, [
        'PUT shopping/milk/checked',
        'PUT shopping/eggs/checked',
        'PUT shopping/rice/checked',
      ]);
      expect(taskBoxes(done: true), findsNWidgets(3));
    });

    testWidgets('another list opens while they are sent', (t) async {
      await open(t);
      await tickAll(t, ['Mlik', 'Eggs']);
      // The bar above runs, so nothing settles.
      await t.tap(find.byType(DropdownButton<String>).first);
      await t.pump(const Duration(seconds: 1));
      await t.tap(find.text('Trip').last);
      await t.pump(const Duration(seconds: 1));
      await t.pump();
      expect(find.text('Mlik'), findsNothing);
      expect(server.writes, hasLength(1));
      answer();
      await t.pumpAndSettle();
      expect(server.writes, hasLength(2));
      expect(find.text('Mlik'), findsNothing);
    });

    for (final leaving in ['signing out', 'switching the household']) {
      final switching = leaving != 'signing out';
      for (final refused in [false, true]) {
        final answered = refused ? 'refused' : 'made';
        testWidgets('say nothing after $leaving, $answered late', (t) async {
          await open(t);
          await tickAll(t, ['Mlik', 'Eggs']);
          expect(server.writes, hasLength(1));
          if (switching) {
            await t.tap(find.text('Home').last);
            await t.pump(const Duration(seconds: 1));
            refusing.household = cabinId;
            await settleOrFail(
              t,
              done: () =>
                  find.byTooltip('Switch household').evaluate().isNotEmpty,
              what: 'the household chooser',
            );
            await t.tap(find.byTooltip('Switch household'));
            await t.pump();
            await t.pump(const Duration(seconds: 1));
            await t.tap(find.text('Cabin').last);
          } else {
            final settings = t.widget<StubeScaffold>(
              find.byType(StubeScaffold),
            );
            settings.onSelected(settings.destinations.length - 1);
            await t.pump(const Duration(seconds: 1));
            await t.ensureVisible(find.text('Sign out'));
            await t.tap(find.text('Sign out'));
            await t.pump(const Duration(seconds: 1));
            await t.tap(find.widgetWithText(FilledButton, 'Sign out'));
          }
          await settleOrFail(
            t,
            done: () => switching
                ? session.tokens.household == cabinId
                : signedOut == 1,
            what: leaving,
          );
          if (refused) server.lateStatus = 409;
          answer();
          for (var i = 0; i < 10; i++) {
            await t.pump(const Duration(milliseconds: 100));
            expect(find.textContaining('Mlik'), findsNothing);
            expect(find.textContaining('Eggs'), findsNothing);
          }
          expect(server.writes, hasLength(1));
        });
      }
    }

    testWidgets('end with the access', (t) async {
      await open(t);
      await tickAll(t, ['Mlik', 'Eggs']);
      answer();
      server
        ..status = 403
        ..problem = 'forbidden';
      await t.pumpAndSettle();
      expect(server.writes, hasLength(1));
      expect(find.text('Tasks unavailable'), findsOneWidget);
    });
  });

  testWidgets('the menu of a list leaves out what the list does not allow', (
    t,
  ) async {
    server.lists.add({
      'id': 'own',
      'name': 'Private',
      'legacy': null,
      'revision': 1,
      'kind': 'private',
    });
    await open(t);
    final picker = find.byType(DropdownButton<String>).first;
    await rightClick(t, picker);
    expect(offered(t), ['Edit list']);
    await choose(t, 'Edit list');
    expect(find.widgetWithText(TextField, 'Shopping'), findsOneWidget);
    await tap(t, 'Cancel');

    await select(t, 'Private');
    await rightClick(t, picker);
    expect(offered(t), isEmpty);

    await select(t, 'Trip');
    await rightClick(t, picker);
    expect(offered(t), ['Edit list', 'Delete list']);
    await choose(t, 'Delete list');
    expect(find.text('Deleted the list “Trip”.'), findsOneWidget);
    expect(server.writes, ['DELETE lists/trip?revision=1']);
  });

  testWidgets('an older server offers no change that it does not know', (
    t,
  ) async {
    server.modern = false;
    await open(t);
    await rightClick(t, find.text('Mlik'));
    expect(offered(t), ['Done']);
  });

  testWidgets('a_first_list_has_its_german_name_and_is_not_renamed_by_it', (
    t,
  ) async {
    await open(t, language: StubeLanguage.german);
    expect(find.text('Shopping'), findsNothing);
    expect(find.text('Einkaufen'), findsWidgets);
    await tap(t, 'Liste bearbeiten');
    final field = find.widgetWithText(TextField, 'Einkaufen');
    expect(field, findsOneWidget);
    await tap(t, 'Speichern');
    expect(find.text('Speichern'), findsNothing);
    expect(server.writes, isEmpty);
  });

  testWidgets('the_weekly_choice_is_whole_with_large_text', (t) async {
    for (final (width, scale) in [(320.0, 2.0), (360.0, 2.0), (320.0, 1.4)]) {
      await open(t, language: StubeLanguage.german, textScale: scale);
      t.view.physicalSize = Size(width, 844);
      await t.pumpAndSettle();
      await reveal(t, 'Jede Woche wiederholen');
      final words = t.renderObject<RenderBox>(
        find.text('Jede Woche wiederholen'),
      );
      expect(
        words.size.height,
        greaterThanOrEqualTo(words.getMaxIntrinsicHeight(words.size.width)),
      );
      expect(t.takeException(), isNull);
      await t.pumpWidget(const SizedBox());
    }
  });

  for (final (language, textScale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('the_tasks_are_in_${language.name}', (t) async {
      final formal = language == StubeLanguage.germanFormal;
      final you = formal ? 'Sie' : 'du';
      void german() {
        expect(t.takeException(), isNull);
        // The household's app keeps the name that this server gives it.
        expectGerman(t, formal: formal, names: {'Tasks'});
      }

      Future<void> go(Finder finder) async {
        await press(t, finder);
        german();
      }

      Future<void> say(String label) async {
        await reveal(t, label);
        german();
        await go(find.text(label).last);
      }

      Finder button(String label) => find.widgetWithText(FilledButton, label);

      server
        ..kinds = true
        ..adds = true
        ..deleted.add({
          'id': 'old',
          'name': 'Alt',
          'legacy': null,
          'revision': 1,
          'kind': 'added',
          'tasks': 5,
          'restorable_until': '2027-01-28T10:00:00Z',
        });
      await open(t, language: language, textScale: textScale);
      // Tall, so that the list builds all of its rows.
      t.view.physicalSize = const Size(390, 3000);
      await t.pumpAndSettle();
      german();

      await select(t, 'Einkaufen');
      german();
      expect(find.text('Jede Woche · Sam · 29. Dez.'), findsOneWidget);
      expect(whoSees('Alle in diesem Haushalt außer Gästen'), findsOneWidget);

      await go(find.byTooltip('Bins bearbeiten'));
      expect(find.textContaining('Termin: '), findsOneWidget);
      await say('Verschieben …');
      expect(find.text('Privat'), findsWidgets);
      await say('Privat');
      expect(
        find.text('„Bins“ in die Liste „Privat“ verschieben?'),
        findsOneWidget,
      );
      expect(
        find.textContaining(formal ? 'Ihre Aufgabe' : 'deine Aufgabe'),
        findsOneWidget,
      );
      await say('Abbrechen');
      await say('Abbrechen');

      await go(find.byTooltip('Mlik bearbeiten'));
      await go(find.widgetWithText(TextButton, 'Löschen'));
      expect(find.text('„Mlik“ wurde gelöscht.'), findsOneWidget);
      await say('Löschen rückgängig machen');

      await t.enterText(find.byType(TextField).first, 'Blumen');
      await say('Jede Woche wiederholen');
      await go(button('Hinzufügen'));
      expect(
        find.textContaining('eine Aufgabe, ein Datum und eine Person ein.'),
        findsOneWidget,
      );
      await say('Ersten Termin wählen');
      await say('Abbrechen');

      await say('Gelöschte Listen');
      expect(find.textContaining('5 Aufgaben · wird am 28.'), findsOneWidget);
      await say('Wiederherstellen');
      expect(
        find.text('Die Liste „Alt“ wurde wiederhergestellt.'),
        findsOneWidget,
      );
      await say('Liste bearbeiten');
      await say('Liste löschen');
      expect(find.text('„Alt“ löschen?'), findsOneWidget);
      await say('Abbrechen');
      await say('Abbrechen');

      await say('Neue Liste');
      expect(find.text('Nur $you'), findsOneWidget);
      server
        ..status = 400
        ..problem = 'validation'
        ..why = 'Private and Household say who sees a list. Choose another.';
      await t.enterText(find.byType(TextField), 'Haushalt');
      await go(button('Erstellen'));
      expect(
        find.textContaining('nimmt diesen Namen nicht an'),
        findsOneWidget,
      );
    });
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
    expect(find.text('Weekly · Alex · Overdue · Dec 22'), findsOneWidget);
    expect(server.bodies.last, {
      'title': 'Recycling',
      'due_on': '2026-12-22',
      'assignee': 'alex',
      'revision': 1,
    });

    // Someone else changes and completes it: the typing and the form stay.
    await edit(t, 'Milk');
    await name(t, 'Cream');
    server.items.single
      ..['label'] = 'Oat milk'
      ..['checked'] = true
      ..['revision'] = 9;
    server.status = 409;
    await tap(t, 'Save');
    server.status = 200;
    expect(
      find.text(
        'Someone else changed this task. It is now “Oat milk”, completed.',
      ),
      findsOneWidget,
    );
    expect(find.widgetWithText(TextField, 'Cream'), findsOneWidget);
    expect(find.text('Completed'), findsNothing);
    expect(find.text('Retry'), findsNothing);
    await tap(t, 'Save');
    expect(server.bodies.last, {'label': 'Cream', 'revision': 9});
    expect(find.text('Completed'), findsOneWidget);

    await edit(t, 'Cream');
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

  group('move', () {
    setUp(() => server.kinds = true);
    const lost = 'Only you will see it. It disappears for the others.';
    Future<void> moveTo(WidgetTester t, String task, String list) async {
      await edit(t, task);
      await tap(t, 'Move to …');
      await press(t, find.widgetWithText(ListTile, list));
    }

    testWidgets('asks when others gain or lose sight', (t) async {
      await open(t);
      await moveTo(t, 'Mlik', 'Private');
      expect(find.text('Move “Mlik” to Private?'), findsOneWidget);
      expect(find.text(lost), findsOneWidget);
      await press(t, find.widgetWithText(TextButton, 'Cancel').last);
      expect(server.writes, isEmpty);
      await tap(t, 'Move to …');
      await press(t, find.widgetWithText(ListTile, 'Private'));
      await tap(t, 'Move to Private');
      expect(find.text('Moved “Mlik” to Private.'), findsOneWidget);
      expect(find.text('Mlik'), findsNothing);
      expect(server.writes, ['POST shopping/milk/move']);
      expect(server.bodies.single, {'list_id': 'own', 'revision': 1});
    });

    testWidgets('asks nothing between household lists', (t) async {
      await open(t);
      await moveTo(t, 'Bins', 'Trip');
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.text('Moved “Bins” to Trip.'), findsOneWidget);
      expect(server.writes, ['POST chores/bins/move']);
    });

    testWidgets('says that a weekly task becomes mine', (t) async {
      await open(t);
      await moveTo(t, 'Bins', 'Private');
      expect(find.text('$lost It becomes your task.'), findsOneWidget);
      await press(t, find.widgetWithText(TextButton, 'Cancel').last);
      await tap(t, 'Cancel');
      // Nobody has it, so it goes to the one who moves it in any list.
      server.members = ['Alex'];
      await tap(t, 'Refresh');
      await moveTo(t, 'Bins', 'Trip');
      expect(find.text('It becomes your task.'), findsOneWidget);
    });

    testWidgets('says that notes from the phone go along', (t) async {
      const notes =
          'What you added on your phone, such as notes, goes with it.';
      for (final row in [...server.items, ...server.chores]) {
        row['has_phone_notes'] = true;
      }
      await open(t);
      await moveTo(t, 'Mlik', 'Private');
      expect(find.text(lost), findsOneWidget);
      await press(t, find.widgetWithText(TextButton, 'Cancel').last);
      await tap(t, 'Cancel');
      server.filled = 'own';
      await select(t, 'Private');
      for (final task in ['Mlik', 'Bins']) {
        await moveTo(t, task, 'Trip');
        expect(find.textContaining(notes), findsOneWidget);
        await press(t, find.widgetWithText(TextButton, 'Cancel').last);
        await tap(t, 'Cancel');
      }
    });

    testWidgets('says why another repeat cannot be ticked off', (t) async {
      server.items.single['repeats_on_phone'] = true;
      await open(t);
      expect(
        find.text('Tick it off in your reminders or calendar app.'),
        findsOneWidget,
      );
      expect(t.widget<Checkbox>(taskBox('Mlik')).onChanged, isNull);
      await rightClick(t, find.text('Mlik'));
      expect(offered(t), ['Edit', 'Move to …', 'Delete']);
    });

    for (final (language, tick, change) in [
      (
        StubeLanguage.english,
        'Tick it off in your reminders or calendar app.',
        'Change its name and date in your reminders or calendar app.',
      ),
      (
        StubeLanguage.german,
        'In der Erinnerungs- oder Kalender-App abhaken.',
        'Name und Datum in der Erinnerungs- oder Kalender-App ändern.',
      ),
      (
        StubeLanguage.germanFormal,
        'In der Erinnerungs- oder Kalender-App abhaken.',
        'Name und Datum in der Erinnerungs- oder Kalender-App ändern.',
      ),
    ]) {
      testWidgets('keeps a weekly task that the phone goes on with: $tick', (
        t,
      ) async {
        server.chores.single['repeats_on_phone'] = true;
        await open(t, language: language);
        expect(find.textContaining('Sam'), findsOneWidget);
        expect(find.textContaining(tick), findsOneWidget);
        final english = language == StubeLanguage.english;
        final held = find.byWidgetPredicate(
          (w) => w is Checkbox && w.onChanged == null,
        );
        expect(held, findsOneWidget);
        await rightClick(t, find.text('Bins'));
        expect(offered(t), hasLength(3));
        await choose(t, english ? 'Edit' : 'Bearbeiten');
        expect(find.text(change), findsOneWidget);
        expect(
          t
              .widgetList<TextField>(find.byType(TextField))
              .where((f) => f.controller?.text == 'Bins')
              .single
              .enabled,
          isFalse,
        );
        final person = find.byWidgetPredicate(
          (w) => w is DropdownButton<String> && w.value == 'sam',
        );
        expect(t.widget<DropdownButton<String>>(person).onChanged, isNotNull);
      });
    }

    for (final (language, told) in [
      (StubeLanguage.english, 'Reopen it in your reminders or calendar app.'),
      (
        StubeLanguage.german,
        'In der Erinnerungs- oder Kalender-App wieder öffnen.',
      ),
      (
        StubeLanguage.germanFormal,
        'In der Erinnerungs- oder Kalender-App wieder öffnen.',
      ),
    ]) {
      testWidgets('says where a done repeat is reopened: $told', (t) async {
        server.items.single['repeats_on_phone'] = true;
        server.items.single['checked'] = true;
        await open(t, language: language);
        expect(find.text(told), findsOneWidget);
      });
    }

    testWidgets('moves a task from its menu', (t) async {
      await open(t);
      await rightClick(t, find.text('Mlik'));
      expect(offered(t), ['Done', 'Edit', 'Move to …', 'Delete']);
      await choose(t, 'Move to …');
      await press(t, find.widgetWithText(ListTile, 'Trip'));
      expect(find.text('Moved “Mlik” to Trip.'), findsOneWidget);
      expect(server.writes, ['POST shopping/milk/move']);
    });

    testWidgets('retries the same move', (t) async {
      await open(t);
      server.lose = true;
      await moveTo(t, 'Mlik', 'Trip');
      server.lose = false;
      await tap(t, 'Retry');
      expect(find.text('Moved “Mlik” to Trip.'), findsOneWidget);
      expect(server.writes, ['POST shopping/milk/move']);
    });

    testWidgets('moves only what is saved', (t) async {
      await open(t);
      await edit(t, 'Mlik');
      await name(t, 'Milk');
      await tap(t, 'Move to …');
      expect(
        find.text('Save your changes before you move it.'),
        findsOneWidget,
      );
      expect(find.byType(StubeSheet), findsNothing);
    });

    testWidgets('older server moves nothing', (t) async {
      server.kinds = false;
      await open(t);
      await edit(t, 'Mlik');
      expect(find.text('Move to …'), findsNothing);
    });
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

  testWidgets('an assignee who left is cleared from the open form', (t) async {
    await open(t);
    await edit(t, 'Bins');
    await name(t, 'Recycling');
    server.members = ['Alex'];
    await tap(t, 'Refresh');
    expect(t.takeException(), isNull);
    expect(find.text('Assigned to'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Recycling'), findsOneWidget);
    await tap(t, 'Save');
    expect(find.text('Enter a task, date and assignee.'), findsOneWidget);
    expect(server.writes, isEmpty);
  });

  testWidgets('cleared counts come from the server', (t) async {
    final eggs = {'id': 'eggs', 'label': 'Eggs', 'checked': true};
    server.items.add({...eggs, 'revision': 1});
    await open(t);
    server.items.add({...eggs, 'id': 'jam', 'label': 'Jam', 'revision': 1});
    await tap(t, 'Clear completed');
    expect(find.text('Cleared 2 completed tasks.'), findsOneWidget);
    await tap(t, 'Undo clear');
    for (final item in server.items) {
      item['checked'] = false;
    }
    await tap(t, 'Clear completed');
    expect(find.text('There was nothing left to clear.'), findsOneWidget);
    expect(find.text('Undo clear'), findsNothing);
  });

  testWidgets('cancel waits for an unconfirmed change', (t) async {
    await open(t);
    await edit(t, 'Mlik');
    await name(t, 'Milk');
    server.lose = true;
    await tap(t, 'Save');
    final cancel = find.widgetWithText(TextButton, 'Cancel');
    expect(t.widget<TextButton>(cancel).onPressed, isNull);
  });

  testWidgets('a lost delete reply tells one story', (t) async {
    await open(t);
    await edit(t, 'Mlik');
    server.lose = true;
    await tap(t, 'Delete');
    expect(find.text('Change unconfirmed.'), findsOneWidget);
    expect(find.text('That task was already removed.'), findsNothing);
    server.lose = false;
    await tap(t, 'Retry');
    expect(find.text('Deleted “Mlik”.'), findsOneWidget);
  });

  testWidgets('rows of a deleted list never show under another', (t) async {
    await open(t);
    server.lists.removeAt(0);
    server.broken = true;
    await tap(t, 'Refresh');
    expect(find.text('Mlik'), findsNothing);
    expect(find.text('Bins'), findsNothing);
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

  group('sharing', () {
    late _Row house;
    setUp(() {
      house = {
        'id': 'house',
        'name': 'Move house',
        'legacy': null,
        'revision': 1,
        'kind': 'added',
        'owner': session.record.accountId,
        'seen_by': 'you',
        'can_change': true,
        'tasks': 12,
      };
      server
        ..me = session.record.accountId
        ..members = ['Sam', 'Alex', 'Kim']
        ..kinds = true
        ..adds = true
        ..filled = 'house';
      server.lists.add(house);
    });

    Finder icon(String name) =>
        find.byWidgetPredicate((w) => w is StubeIcon && w.name == name);

    Future<void> go(WidgetTester t, {bool tall = true}) async {
      await open(t);
      if (tall) t.view.physicalSize = const Size(390, 1800);
      await t.pumpAndSettle();
      await select(t, 'Move house');
    }

    /// The same list, added by Alex.
    void ofAlex({required bool change}) {
      house.addAll({
        'owner': 'alex',
        'seen_by': 'people',
        'can_change': change,
        if (change) 'people': ['alex', 'kim'],
      });
      server.shares.add(
        _sharedWith(server.me, role: change ? 'editor' : 'viewer'),
      );
    }

    for (final (language, you, check, choose) in [
      (StubeLanguage.german, 'du', 'Prüfe die Liste.', 'wähle noch einmal'),
      (
        StubeLanguage.germanFormal,
        'Sie',
        'Prüfen Sie die Liste.',
        'wählen Sie noch einmal',
      ),
    ]) {
      group('a change to German with $you under an open page', () {
        Future<void> german(WidgetTester t) async {
          spoken.value = language;
          await t.pumpAndSettle();
        }

        Future<void> shareWithEveryone(WidgetTester t) async {
          await go(t);
          await tap(t, 'Share');
          await tap(t, 'Everyone in the household');
        }

        testWidgets('says the success in German', (t) async {
          await shareWithEveryone(t);
          await tap(t, 'Can see');
          await tap(t, 'Share');
          expect(
            find.text('Shared with everyone in the household.'),
            findsOneWidget,
          );
          await german(t);
          expect(
            find.text('Die Liste ist jetzt mit allen im Haushalt geteilt.'),
            findsOneWidget,
          );
          expect(
            find.text('Shared with everyone in the household.'),
            findsNothing,
          );
        });

        for (final (status, words) in [(500, check), (412, choose)]) {
          testWidgets('says the failure $status in German', (t) async {
            server.shareStatus = status;
            await shareWithEveryone(t);
            await tap(t, 'Can see');
            await tap(t, 'Share');
            await german(t);
            expect(find.textContaining(words), findsOneWidget);
          });
        }

        testWidgets('says in German that nothing was read', (t) async {
          await go(t);
          refusing.forbids = (path) => path == '/api/v1/household/members';
          await tap(t, 'Share');
          await german(t);
          expect(
            find.text('Es konnte nicht geladen werden, wer diese Liste sieht.'),
            findsOneWidget,
          );
        });

        testWidgets('turns the open choices into German', (t) async {
          await shareWithEveryone(t);
          await german(t);
          expect(find.text('Ansehen'), findsOneWidget);
          expect(find.text('Ändern'), findsOneWidget);
          // The page behind has the name in its row; the sheet has it as title.
          expect(find.text('Everyone in the household'), findsNothing);
          expect(find.text('Alle im Haushalt'), findsNWidgets(2));
        });

        testWidgets('turns the open question into German', (t) async {
          await shareWithEveryone(t);
          await tap(t, 'Can see');
          await german(t);
          expect(
            find.textContaining('Alle im Haushalt außer Gästen'),
            findsOneWidget,
          );
          expect(find.text('Abbrechen'), findsOneWidget);
          expect(find.text('Teilen'), findsWidgets);
          expect(find.text('Cancel'), findsNothing);
          expect(find.textContaining('Everyone in'), findsNothing);
        });
      });
    }

    group('refused', () {
      final stale = find.text('Couldn’t refresh. This may be out of date.');
      final alex = find.byKey(const ValueKey('alex'));
      bool members(String path) => path == '/api/v1/household/members';

      Future<void> shown(WidgetTester t, Finder finder) => settleOrFail(
        t,
        done: () => finder.evaluate().isNotEmpty,
        what: 'the expected widget',
      );

      Future<void> retry(WidgetTester t) async {
        await t.ensureVisible(find.text('Retry'));
        await t.tap(find.text('Retry'));
        await t.pump();
      }

      /// Shares the list, and has the page's next read of the members refused.
      Future<void> refused(WidgetTester t) async {
        await go(t);
        await tap(t, 'Share');
        refusing.refuses = members;
        await tap(t, 'Everyone in the household');
        await tap(t, 'Can see');
        // The refused read renews the token over real files: nothing settles at once.
        await t.tap(find.text('Share'));
        await t.pump();
        await shown(t, stale);
        await t.pumpAndSettle();
      }

      testWidgets('keeps who sees the list, and changes nothing', (t) async {
        await refused(t);
        expect(alex, findsOneWidget);
        expect(find.text('Nobody yet'), findsOneWidget);
        expect(t.widget<ListTile>(alex).onTap, isNull);

        refusing.refuses = (_) => false;
        await retry(t);
        await settleOrFail(
          t,
          done: () => stale.evaluate().isEmpty,
          what: 'the fresh read',
        );
        expect(find.text('Nobody yet'), findsNothing);
        expect(t.widget<ListTile>(alex).onTap, isNotNull);
      });

      for (final status in [403, 404]) {
        testWidgets('goes at once on $status', (t) async {
          await refused(t);
          refusing.refuses = (_) => false;
          status == 403
              ? refusing.forbids = members
              : refusing.misses = members;
          await retry(t);
          await settleOrFail(
            t,
            done: () => alex.evaluate().isEmpty,
            what: 'the list of people to go',
          );
          expect(stale, findsNothing);
        });
      }

      testWidgets('goes when the sign-in has ended', (t) async {
        await refused(t);
        refusing
          ..ended = true
          ..refuses = (path) => path.startsWith('/api/');
        await retry(t);
        await settleOrFail(t, done: () => signedOut > 0, what: 'sign-out');
        await t.pump(const Duration(seconds: 1));
        expect(alex, findsNothing);
      });
    });

    testWidgets('names_who_gains_sight_and_how_many', (t) async {
      final semantics = t.ensureSemantics();
      await go(t);
      expect(
        whoSees('Only you can see and edit the tasks in this list.'),
        findsOneWidget,
      );
      await tap(t, 'Share');
      expect(find.text('Nobody yet'), findsOneWidget);
      await expectLater(t, meetsGuideline(labeledTapTargetGuideline));
      await tap(t, 'Everyone in the household');
      await tap(t, 'Can see');
      expect(
        find.text(
          'Everyone in your household except guests will see all 12 tasks '
          'in “Move house”. That includes people who join later.',
        ),
        findsOneWidget,
      );
      await tap(t, 'Cancel');
      expect(server.shareWrites, isEmpty);
      await tap(t, 'Alex');
      await tap(t, 'Can change');
      expect(
        find.text('Alex will see and can change all 12 tasks in “Move house”.'),
        findsOneWidget,
      );
      await tap(t, 'Share');
      expect(server.shareWrites, ['POST alex editor']);
      expect(find.text('Shared with Alex.'), findsOneWidget);
      house.addAll({
        'seen_by': 'people',
        'people': ['alex'],
      });
      await t.pageBack();
      await t.pumpAndSettle();
      expect(whoSees('Shared with Alex.'), findsOneWidget);
      semantics.dispose();
    });

    testWidgets('changes_and_ends_a_share', (t) async {
      house.addAll({'seen_by': 'household'});
      server.shares.addAll([
        _sharedWith('alex', role: 'editor'),
        _sharedWith(homeId),
      ]);
      await go(t);
      expect(
        whoSees('Shared with everyone in this household except guests.'),
        findsOneWidget,
      );
      await tap(t, 'Share');
      // Everybody who has the list can be tapped, as those who can still get it.
      for (final name in ['Alex', 'Everyone in the household', 'Kim']) {
        expect(
          find.descendant(
            of: find.widgetWithText(ListTile, name),
            matching: icon('chevron-right'),
          ),
          findsOneWidget,
          reason: name,
        );
      }
      // Less access takes no question.
      await tap(t, 'Alex');
      // The row behind the sheet says the same.
      await press(t, find.text('Can see').last);
      expect(server.shareWrites, ['PATCH  viewer']);
      await tap(t, 'Alex');
      await tap(t, 'Stop sharing');
      expect(
        find.text(
          'Alex can still see the list through “Everyone in the household”.',
        ),
        findsOneWidget,
      );
      await press(t, find.widgetWithText(FilledButton, 'Stop sharing'));
      expect(server.shareWrites.last, 'DELETE  ');
      expect(find.text('No longer shared with Alex.'), findsOneWidget);
    });

    testWidgets('says_when_somebody_else_was_faster', (t) async {
      server.shares.add(_sharedWith('alex', role: 'editor'));
      await go(t);
      await tap(t, 'Share');
      server.shareStatus = 412;
      await tap(t, 'Alex');
      await tap(t, 'Can see');
      expect(
        find.text('This was changed meanwhile. Check it and choose again.'),
        findsOneWidget,
      );
    });

    testWidgets('opens_without_save_when_i_can_only_see_it', (t) async {
      ofAlex(change: false);
      await go(t);
      expect(
        find.text('Alex shares this list with you. You can only look at it.'),
        findsOneWidget,
      );
      expect(find.text('Mlik'), findsOneWidget);
      expect(find.text('Bins'), findsOneWidget);
      for (final word in ['Add', 'Share']) {
        expect(find.text(word), findsNothing, reason: word);
      }
      expect(await taskListActions(t), [
        'New list',
        'Refresh',
        'Connect a phone',
        'Leave list',
      ]);
      expect(find.byType(Checkbox), findsNothing);
      expect(find.byTooltip('Edit Mlik'), findsNothing);
      await rightClick(t, find.text('Mlik'));
      expect(offered(t), isEmpty);
    });

    testWidgets('changes_tasks_of_others_but_not_their_list', (t) async {
      ofAlex(change: true);
      await go(t);
      expect(
        find.text('Alex shares this list with you. You can change the tasks.'),
        findsOneWidget,
      );
      expect(await taskListActions(t), isNot(contains('Edit list')));
      expect(find.text('Share'), findsNothing);
      await press(t, taskBox('Mlik'));
      expect(server.writes, ['PUT shopping/milk/checked']);
      // Moved to the private list, it is gone for the others.
      await edit(t, 'Mlik');
      await tap(t, 'Move to …');
      await tap(t, 'Private');
      expect(
        find.text('Only you will see it. It disappears for the others.'),
        findsOneWidget,
      );
    });

    testWidgets('leaves_a_list_of_somebody_else', (t) async {
      ofAlex(change: false);
      await go(t);
      expect(icon('people'), findsOneWidget);
      await tap(t, 'Leave list');
      expect(
        find.textContaining('Only Alex can share it with you again.'),
        findsOneWidget,
      );
      server.lists.remove(house);
      await press(t, find.widgetWithText(FilledButton, 'Leave list'));
      expect(server.shareWrites, ['DELETE  ']);
      expect(find.text('Left the list “Move house”.'), findsOneWidget);
      expect(find.text('Mlik'), findsNothing);
    });

    testWidgets('takes_over_a_list_whose_owner_has_left', (t) async {
      house
        ..remove('owner')
        ..addAll({
          'seen_by': 'people',
          'can_change': false,
          'can_take_over': true,
        });
      await go(t);
      expect(
        find.text(
          'Its owner has left. You can only look at it, or take it over.',
        ),
        findsOneWidget,
      );
      expect(await taskListActions(t), isNot(contains('Edit list')));
      await tap(t, 'Take over list');
      await press(t, find.widgetWithText(FilledButton, 'Take over list'));
      expect(server.writes, ['POST lists/house/take-over']);
      expect(find.text('The list “Move house” is yours now.'), findsOneWidget);
      expect(find.text('Take over list'), findsNothing);
      expect(find.text('Share'), findsOneWidget);
      expect(await taskListActions(t), contains('Edit list'));
    });

    testWidgets('says_that_a_list_has_an_owner_by_now', (t) async {
      house
        ..remove('owner')
        ..addAll({'seen_by': 'people', 'can_take_over': true});
      await go(t);
      server
        ..status = 409
        ..problem = 'conflict';
      await tap(t, 'Take over list');
      await press(t, find.widgetWithText(FilledButton, 'Take over list'));
      expect(find.text('This list has an owner now.'), findsOneWidget);
    });

    testWidgets('goes_on_after_the_right_to_change_ended', (t) async {
      ofAlex(change: true);
      await go(t);
      server
        ..status = 403
        ..problem = 'forbidden';
      house['can_change'] = false;
      await press(t, taskBox('Mlik'));
      expect(
        find.text(
          '“Mlik”: You cannot do this any more, so nothing was changed.',
        ),
        findsOneWidget,
      );
      expect(find.text('Mlik'), findsOneWidget);
      expect(find.byType(Checkbox), findsNothing);
    });

    for (final (language, save, said) in [
      (
        StubeLanguage.english,
        'Save',
        'This person cannot change this list. Choose someone who can.',
      ),
      (
        StubeLanguage.german,
        'Speichern',
        'Diese Person kann die Liste nicht ändern. Wähle jemanden, der das kann.',
      ),
      (
        StubeLanguage.germanFormal,
        'Speichern',
        'Diese Person kann die Liste nicht ändern. Wählen Sie jemanden, der das kann.',
      ),
    ]) {
      testWidgets('says_who_cannot_do_a_task_in_${language.name}', (t) async {
        house.addAll({
          'seen_by': 'people',
          'people': ['alex'],
        });
        server.chores.single['assignee'] = 'alex';
        server.shares.add(_sharedWith('alex'));
        await open(t, language: language);
        await select(t, 'Move house');
        await press(t, find.byTooltip(RegExp('Bins')));
        server
          ..status = 400
          ..problem = 'validation'
          ..why = 'invalid'
          ..whyAt = '/assignee';
        await tap(t, save);
        expect(find.text(said), findsOneWidget);
        // The task stays open, to choose somebody else.
        expect(find.text(save), findsOneWidget);
      });
    }

    testWidgets('says_who_sees_a_task_after_a_move', (t) async {
      house.addAll({
        'seen_by': 'people',
        'people': ['alex', 'kim'],
      });
      server.filled = 'home';
      await open(t);
      await edit(t, 'Mlik');
      await tap(t, 'Move to …');
      await tap(t, 'Move house');
      expect(
        find.text('Alex and Kim will see it. It disappears for everyone else.'),
        findsOneWidget,
      );
    });

    for (final (language, textScale) in [
      (StubeLanguage.german, 1.0),
      (StubeLanguage.germanFormal, 2.0),
    ]) {
      testWidgets('sharing_is_in_${language.name}', (t) async {
        final formal = language == StubeLanguage.germanFormal;
        void german() {
          expect(t.takeException(), isNull);
          expectGerman(t, formal: formal, names: {'Tasks', 'Move house'});
        }

        house.addAll({
          'seen_by': 'people',
          'people': ['alex'],
        });
        server.shares.add(_sharedWith('alex'));
        await open(t, language: language, textScale: textScale);
        t.view.physicalSize = const Size(390, 3000);
        await t.pumpAndSettle();
        await select(t, 'Move house');
        german();
        await tap(t, 'Teilen');
        german();
        await tap(t, 'Alle im Haushalt');
        german();
        await tap(t, 'Ändern');
        german();
        await tap(t, 'Abbrechen');
        await tap(t, 'Alex');
        await tap(t, 'Nicht mehr teilen');
        german();
        await tap(t, 'Abbrechen');
        await t.tap(find.byType(BackButton));
        await t.pumpAndSettle();
        house.addAll({'owner': 'alex', 'can_change': false}..remove('people'));
        server.shares.add(_sharedWith(server.me));
        await tap(t, 'Neu laden');
        german();
        await tap(t, 'Liste verlassen');
        german();
        await tap(t, 'Abbrechen');
        house
          ..remove('owner')
          ..['can_take_over'] = true;
        await tap(t, 'Neu laden');
        german();
        await tap(t, 'Liste übernehmen');
        german();
      });
    }
  });

  group('lists of one’s own', () {
    setUp(
      () => server
        ..kinds = true
        ..adds = true,
    );
    const onlyYou = 'Only you can see and edit the tasks in this list.';
    final house = {
      'id': 'house',
      'name': 'Move house',
      'legacy': null,
      'revision': 1,
      'kind': 'added',
      'tasks': 5,
    };
    Future<void> create(WidgetTester t, String name) async {
      await t.enterText(find.widgetWithText(TextField, 'List name'), name);
      await tap(t, 'Create');
    }

    testWidgets('a new list starts with only you', (t) async {
      final semantics = t.ensureSemantics();
      await open(t);
      expect(await taskListActions(t), isNot(contains('Deleted lists')));
      await tap(t, 'New list');
      expect(find.textContaining('see and edit'), findsNothing);
      await expectLater(t, meetsGuideline(labeledTapTargetGuideline));
      await create(t, 'Garden');
      expect(whoSees(onlyYou), findsOneWidget);
      expect(server.bodies.last, {'name': 'Garden', 'kind': 'added'});
      // Its owner can rename and delete it, unlike Private.
      expect(await taskListActions(t), contains('Edit list'));
      await tap(t, 'New list');
      await tap(t, 'Everyone in your household');
      await create(t, 'Party');
      expect(server.bodies.last, {'name': 'Party', 'kind': 'shared'});
      semantics.dispose();
    });

    testWidgets('says how many tasks go, and restores a list', (t) async {
      server.lists.add({...house});
      await open(t);
      await select(t, 'Move house');
      await tap(t, 'Edit list');
      await tap(t, 'Delete list');
      expect(find.text('Delete “Move house”?'), findsOneWidget);
      expect(
        find.text(
          'This deletes the list with its 5 tasks. '
          'You can restore it for 30 days under Deleted lists.',
        ),
        findsOneWidget,
      );
      await press(t, find.widgetWithText(TextButton, 'Cancel').last);
      expect(server.writes, isEmpty);
      await tap(t, 'Delete list');
      await press(t, find.widgetWithText(FilledButton, 'Delete list'));
      expect(
        find.text(
          'Deleted the list “Move house”. '
          'You can restore it under Deleted lists.',
        ),
        findsOneWidget,
      );
      await tap(t, 'Deleted lists');
      expect(find.text('5 tasks, until Jan 28, 2027'), findsOneWidget);
      await tap(t, 'Restore');
      expect(find.text('Restored the list “Move house”.'), findsOneWidget);
      expect(whoSees(onlyYou), findsOneWidget);
      expect(await taskListActions(t), isNot(contains('Deleted lists')));
      expect(server.writes, [
        'DELETE lists/house?revision=1',
        'POST lists/house/restore',
      ]);
    });

    testWidgets('says why a list was not made', (t) async {
      await open(t);
      await tap(t, 'New list');
      server
        ..status = 400
        ..problem = 'validation'
        ..why = 'Private and Household say who sees a list. Choose another.';
      await create(t, 'Household');
      expect(find.text(server.why!), findsOneWidget);
      expect(find.widgetWithText(TextField, 'Household'), findsOneWidget);
      server
        ..status = 507
        ..why = null;
      await create(t, 'Garden');
      expect(find.textContaining('You have 20 lists'), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    });

    testWidgets('an older server makes lists for the household', (t) async {
      server.adds = false;
      await open(t);
      expect(await taskListActions(t), isNot(contains('Deleted lists')));
      await tap(t, 'New list');
      expect(find.text('Only you'), findsNothing);
      expect(find.textContaining('Everyone in this household'), findsOneWidget);
      await create(t, 'Garden');
      expect(server.bodies.last, {'name': 'Garden'});
    });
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
    final actions = await taskListActions(t);
    expect(actions, contains('Rename'));
    expect(actions, isNot(contains('Edit list')));
  });

  /// Searches the household from Settings and taps the hit called [title].
  Future<void> searchFor(WidgetTester t, String title) async {
    await press(t, find.text('Settings').last);
    await tap(t, 'Search household');
    await t.enterText(find.byType(TextField).last, 'x');
    await t.testTextInput.receiveAction(TextInputAction.search);
    await t.pumpAndSettle();
    await press(t, find.widgetWithText(StubeValueTile, title));
  }

  String? shown(WidgetTester t) => t
      .widget<DropdownButton<String>>(find.byType(DropdownButton<String>).first)
      .value;

  /// Taps the button below the tasks of a server that offers Tasks to a phone, or not.
  Future<void> connect(
    WidgetTester t, {
    bool offered = true,
    StubeLanguage language = StubeLanguage.english,
    double textScale = 1,
  }) async {
    server.forPhones = offered;
    server.households.modules[homeId]!.single['protocols'] = [
      if (offered) 'caldav',
    ];
    await open(t, language: language, textScale: textScale);
    // Tall, so that the list builds all of its rows.
    t.view.physicalSize = const Size(390, 3000);
    await t.pumpAndSettle();
    await tap(
      t,
      language == StubeLanguage.english ? 'Connect a phone' : 'Handy verbinden',
    );
    if (!offered) return;
    await settleOrFail(
      t,
      done: () => find.byType(SelectableText).evaluate().isNotEmpty,
      what: 'the phone setup',
    );
    await t.pumpAndSettle();
  }

  testWidgets('connects_a_phone_to_the_reminders', (t) async {
    await connect(t);
    expect(find.text('Connect a phone to Tasks'), findsOneWidget);
    expect(find.textContaining('/dav/tasks/'), findsOneWidget);
    await tap(t, 'iPhone');
    expect(find.textContaining('Reminders and Reminders Accounts'), findsOne);
    expect(find.textContaining('names they have in Stube'), findsOneWidget);
    await tap(t, 'Mac');
    expect(find.textContaining('Turn on Reminders'), findsOneWidget);
    await tap(t, 'Android');
    expect(find.textContaining('the apps DAVx5 and Tasks.org'), findsOneWidget);
    // Its lists have names of their own.
    expect(find.textContaining('Household'), findsNothing);

    await t.pageBack();
    await t.pumpAndSettle();
    expect(find.text('Mlik'), findsOneWidget);
  });

  testWidgets('the_setup_starts_with_every_app', (t) async {
    await connect(t);
    server.households.modules[homeId]!.addAll([
      navModule('calendar', 'calendar')..['protocols'] = ['caldav'],
      navModule('contacts', 'contacts')..['protocols'] = ['carddav'],
    ]);
    await tap(t, 'Set up this device');
    await settleOrFail(
      t,
      done: () => find.byType(CheckboxListTile).evaluate().isNotEmpty,
      what: 'the apps',
    );
    final boxes = t.widgetList<CheckboxListTile>(find.byType(CheckboxListTile));
    expect(boxes.map((box) => box.value), [true, true, true]);
    for (final app in ['Tasks', 'Calendar', 'Contacts']) {
      expect(find.widgetWithText(CheckboxListTile, app), findsOneWidget);
    }
  });

  testWidgets('an_older_server_cannot_connect_a_phone', (t) async {
    await connect(t, offered: false);
    expect(find.textContaining('This server needs an update'), findsOneWidget);
    expect(find.text('Mlik'), findsOneWidget);
  });

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('connects_a_phone_in_${language.name}', (t) async {
      await connect(t, language: language, textScale: scale);
      for (final system in ['iPhone', 'Mac', 'Android']) {
        await tap(t, system);
        expectGerman(
          t,
          formal: language == StubeLanguage.germanFormal,
          names: {'Tasks'},
        );
      }
    });
  }

  for (final (language, meaning) in [
    (
      StubeLanguage.german,
      'Prüfe deinen Zugriff im Haushalt oder melde dich neu an.',
    ),
    (
      StubeLanguage.germanFormal,
      'Prüfen Sie Ihren Zugriff im Haushalt oder melden Sie sich neu an.',
    ),
  ]) {
    testWidgets('a_refusal_can_be_tried_again_in_${language.name}', (t) async {
      server.forbidden = true;
      await open(t, language: language, textScale: 2);
      t.view.physicalSize = const Size(320, 640);
      await t.pumpAndSettle();
      expect(find.text('Aufgaben nicht verfügbar'), findsOneWidget);
      expect(find.text(meaning), findsOneWidget);
      server.forbidden = false;
      await press(t, find.text('Noch einmal versuchen'));
      expect(t.takeException(), isNull);
      expect(find.text('Aufgaben nicht verfügbar'), findsNothing);
      t.view.physicalSize = const Size(320, 1600);
      await t.pumpAndSettle();
      expect(find.text('Mlik'), findsOneWidget);
    });
  }

  testWidgets('a task result opens its list', (t) async {
    server.hits = [
      _hit('list', 'Trip', _trip),
      _hit('chore', 'Bins', '/tasks/chores'),
    ];
    // Another app is in front, so the result also builds the Tasks tab.
    server.households.modules[homeId]!.insert(
      0,
      navModule('notes', 'Notes', icon: 'file'),
    );
    await open(t, visit: false);
    await searchFor(t, 'Trip');
    expect(shown(t), 'trip');
    expect(find.text('Mlik'), findsNothing);

    // Access ends between the search and the tap.
    server.forbidden = true;
    await searchFor(t, 'Bins');
    expect(find.text('Tasks unavailable'), findsOneWidget);
    expect(find.text('Mlik'), findsNothing);
  });

  testWidgets('search_names_an_untouched_first_list_in_german', (t) async {
    // Only a first list that nobody renamed comes with its German name as its text.
    server.hits = [
      {
        ..._hit('list', 'Shopping', '/tasks/shopping'),
        'snippet': '<b>Einkaufen</b>',
      },
      _hit('list', 'Chores', _trip),
    ];
    await open(t, language: StubeLanguage.german);
    await press(t, find.text('Einstellungen').last);
    await tap(t, 'Im Haushalt suchen');
    await t.enterText(find.byType(TextField).last, 'x');
    await t.testTextInput.receiveAction(TextInputAction.search);
    await t.pumpAndSettle();
    expect(find.widgetWithText(StubeValueTile, 'Einkaufen'), findsOneWidget);
    expect(find.widgetWithText(StubeValueTile, 'Shopping'), findsNothing);
    expect(find.widgetWithText(StubeValueTile, 'Chores'), findsOneWidget);
  });

  testWidgets('a shown list is replaced by the searched one', (t) async {
    server.hits = [
      _hit('item', 'Mlik', '/tasks/shopping'),
      _hit('list', 'Trip', _trip),
      _hit('item', 'Tent', '/tasks/lists/stube:tasks:list:gone'),
    ];
    await open(t);
    await select(t, 'Trip');
    await t.enterText(find.widgetWithText(TextField, 'Task'), 'Map');
    await searchFor(t, 'Mlik');
    expect(shown(t), 'home');
    expect(find.text('Map'), findsNothing);

    await searchFor(t, 'Trip');
    expect(shown(t), 'trip');
    // The same result again, after choosing another list by hand.
    await select(t, 'Shopping');
    await searchFor(t, 'Trip');
    expect(shown(t), 'trip');

    await searchFor(t, 'Tent');
    expect(shown(t), 'trip');
    expect(find.text('That list was removed.'), findsOneWidget);

    // An unconfirmed change keeps its list in front.
    await select(t, 'Shopping');
    await edit(t, 'Mlik');
    server.lose = true;
    await tap(t, 'Save');
    await searchFor(t, 'Trip');
    expect(shown(t), 'home');
    expect(find.text('Retry the unconfirmed change first.'), findsOneWidget);
  });

  final found = find.byKey(const ValueKey('found-task'));

  /// The task whose row is marked.
  String? marked(WidgetTester t) {
    if (found.evaluate().isEmpty) return null;
    if (t.widget<Material>(found).color!.a == 0) return null;
    final words = find.descendant(of: found, matching: find.byType(Text));
    return t.widget<Text>(words.first).data;
  }

  /// Tasks enough to fill several screens, the last of them done.
  void many() => server.items.addAll([
    for (var at = 0; at < 40; at++)
      {'id': 't$at', 'label': 'Task $at', 'checked': at == 39, 'revision': 1},
  ]);

  for (final scale in [1.0, 2.0]) {
    testWidgets('a_found_task_is_in_view_and_marked at $scale', (t) async {
      final semantics = t.ensureSemantics();
      final focused = <Object?>[];
      t.binding.defaultBinaryMessenger.setMockDecodedMessageHandler<Object?>(
        SystemChannels.accessibility,
        (message) async {
          if (message case {'type': 'focus', 'nodeId': final int id}) {
            focused.add(id);
          }
          return null;
        },
      );
      many();
      server.hits = [
        {..._hit('item', 'Task 30', '/tasks/shopping'), 'id': _item('t30')},
        {..._hit('chore', 'Bins', '/tasks/shopping'), 'id': _chore('bins')},
      ];
      await open(t, textScale: scale);
      for (final title in ['Task 30', 'Bins']) {
        await searchFor(t, title);

        expect(marked(t), title);
        final row = t.getRect(found);
        final page = t.getRect(find.byType(ListView).last);
        expect(row.top, greaterThanOrEqualTo(page.top));
        expect(row.bottom, lessThanOrEqualTo(page.bottom));
        expect(focused.last, t.getSemantics(find.text(title).last).id);

        // The next touch ends it, and no row moves.
        final before = t.getRect(find.text(title).last);
        final touch = await t.startGesture(before.center);
        await touch.up();
        await t.pump();
        expect(marked(t), isNull);
        expect(t.getRect(find.text(title).last), before);
      }
      expect(t.takeException(), isNull);
      t.binding.defaultBinaryMessenger.setMockDecodedMessageHandler<Object?>(
        SystemChannels.accessibility,
        null,
      );
      semantics.dispose();
    });
  }

  testWidgets('the_keyboard_goes_on_from_the_found_task', (t) async {
    many();
    server.hits = [
      {..._hit('item', 'Task 30', '/tasks/shopping'), 'id': _item('t30')},
    ];
    await open(t);
    await t.sendKeyDownEvent(LogicalKeyboardKey.enter);
    await searchFor(t, 'Task 30');
    await t.sendKeyUpEvent(LogicalKeyboardKey.enter);
    await t.pump();
    expect(marked(t), 'Task 30');

    await t.sendKeyEvent(LogicalKeyboardKey.tab);
    await t.pumpAndSettle();

    expect(marked(t), isNull);
    final at = FocusManager.instance.primaryFocus!.context!;
    expect(
      at.findAncestorWidgetOfExactType<Checkbox>()?.semanticLabel,
      'Complete Task 30',
    );
  });

  testWidgets('a_touch_on_the_found_task_still_does_what_it_says', (t) async {
    many();
    server.hits = [
      {..._hit('item', 'Task 30', '/tasks/shopping'), 'id': _item('t30')},
    ];
    await open(t);
    await searchFor(t, 'Task 30');

    await t.tap(find.descendant(of: found, matching: taskBox('Task 30')));
    await t.pumpAndSettle();

    expect(
      server.items.singleWhere((row) => row['id'] == 't30')['checked'],
      isTrue,
    );
    expect(marked(t), isNull);
  });

  testWidgets('a_list_opens_as_usual_without_a_task_to_show', (t) async {
    many();
    server.hits = [
      {..._hit('item', 'Task 39', '/tasks/shopping'), 'id': _item('t39')},
      {..._hit('item', 'Deleted', '/tasks/shopping'), 'id': _item('gone')},
    ];
    await open(t);
    for (final title in ['Task 39', 'Deleted']) {
      await searchFor(t, title);
      expect(shown(t), 'home');
      expect(marked(t), isNull);
      expect(find.text('Mlik'), findsOneWidget);
      expect(find.byType(StubeMessageBlock), findsNothing);
    }
  });

  testWidgets('a_task_being_changed_keeps_its_place', (t) async {
    many();
    server.hits = [
      {..._hit('item', 'Task 30', '/tasks/shopping'), 'id': _item('t30')},
    ];
    await open(t);
    await edit(t, 'Mlik');
    await searchFor(t, 'Task 30');

    expect(marked(t), isNull);
    expect(find.widgetWithText(TextField, 'Mlik'), findsOneWidget);
  });
}

String _item(String id) => 'stube:tasks:item:$id';
String _chore(String id) => 'stube:tasks:chore:$id';

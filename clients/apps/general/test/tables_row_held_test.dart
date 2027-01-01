// What is typed into an open row form survives signing in again. Runs the real app, as only
// it can sign in again.
import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:general/modules/held_form.dart';
import 'package:general/modules/native_module_context.dart';
import 'package:general/modules/tables.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart' hide TableRow, TableCell;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/tables.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_module/stube_module.dart' show StubeClient;
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/page_bar.dart';
import 'tables_fixture.dart';

const _appUuid = '0190bb00-0000-7000-8000-000000000001';
const _appId = 'stube:tables:app:$_appUuid';

/// [TablesServer] with an app for one table, and answers it can be told to change.
class _Faults extends http.BaseClient {
  _Faults(this.server);
  final TablesServer server;

  /// The table the app opens.
  late String appTable;

  /// The status the app link is refused with.
  int? appStatus;

  /// Rows read or deleted are gone.
  var rowGone = false;

  /// With [rowGone], the table is gone or no longer shared from then on.
  var tableGoneWithRow = false;
  var _tableGone = false;

  /// The list of tables no longer has [appTable].
  var unlisted = false;

  /// Kinds of request that wait for [release]: `list`, `table`, `app`, `row` (reading one
  /// row), `save` and `delete`.
  final hold = <String>{};
  final waiting = <String, List<Completer<int?>>>{};

  /// Every request of a row that was changed or deleted.
  final writes = <String>[];

  /// Answers the oldest waiting [kind]: as the server would, with [status], or, for 0, not
  /// at all.
  void release(String kind, [int? status]) =>
      waiting[kind]!.removeAt(0).complete(status);

  static String? _kind(String method, List<String> tail) =>
      switch ((method, tail)) {
        ('GET', ['tables']) => 'list',
        ('GET', ['tables', _]) => 'table',
        ('GET', ['apps', _]) => 'app',
        ('GET', ['tables', _, 'rows', _]) => 'row',
        ('PATCH', ['tables', _, 'rows', _]) => 'save',
        ('DELETE', ['tables', _, 'rows', _]) => 'delete',
        _ => null,
      };

  static http.StreamedResponse _json(int status, Object body) =>
      http.StreamedResponse(
        Stream.value(utf8.encode(jsonEncode(body))),
        status,
        headers: {
          'content-type': status < 300
              ? 'application/json'
              : 'application/problem+json',
        },
      );

  static http.StreamedResponse _refused(int status) {
    final type = switch (status) {
      403 => 'forbidden',
      404 => 'not-found',
      _ => 'conflict',
    };
    return _json(status, {
      'type': 'urn:stube:problem:$type',
      'title': type,
      'status': status,
    });
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.pathSegments;
    if (path.length < 4 || path[1] != 'tables') return server.send(request);
    final tail = path.skip(3).toList();
    final kind = _kind(request.method, tail);
    if (kind == 'save' || kind == 'delete') writes.add(kind!);
    if (kind != null && hold.contains(kind)) {
      final gate = Completer<int?>();
      (waiting[kind] ??= []).add(gate);
      final status = await gate.future;
      if (status == 0) throw http.ClientException('connection lost');
      if (status != null) return _refused(status);
    }
    if (tail.first == 'apps') {
      if (tail.length == 1) return _json(200, {'items': <Object>[]});
      if (appStatus case final status?) return _refused(status);
      return _json(200, {
        'id': _appId,
        'table_id': appTable,
        'name': 'Inventory',
        'icon': 'grid',
      });
    }
    if (rowGone && tail.length == 4 && tail[2] == 'rows') {
      _tableGone = tableGoneWithRow;
      return _refused(404);
    }
    if (_tableGone && tail.length == 2) return _refused(404);
    final answer = await server.send(request);
    if (!unlisted || tail.length != 1 || request.method != 'GET') return answer;
    final body =
        jsonDecode(await answer.stream.bytesToString()) as Map<String, dynamic>;
    return _json(200, {
      'items': [
        for (final item in body['items'] as List<dynamic>)
          if (!((item as Map<String, dynamic>)['id'] as String).endsWith(
            appTable,
          ))
            item,
      ],
    });
  }
}

/// A restored sign-in has to renew its token first, as with a real server.
class _Restored extends http.BaseClient {
  _Restored(this.server);
  final TablesServer server;

  /// The server ended the sign-in: its renewal is refused.
  var ended = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.url.path == '/oauth/token' &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      if (ended) {
        return http.StreamedResponse(
          Stream.value(utf8.encode('{"error":"invalid_grant"}')),
          400,
          headers: {'content-type': 'application/json'},
        );
      }
      return http.StreamedResponse(
        Stream.value(
          utf8.encode(
            jsonEncode({
              'access_token': accessFor(
                homeId,
                account: server.households.freshAccount,
              ),
              'refresh_token': 'refresh-again',
              'expires_in': 3600,
            }),
          ),
        ),
        200,
        headers: {'content-type': 'application/json'},
      );
    }
    if (request.url.path.startsWith('/api/') &&
        !request.headers.containsKey('authorization')) {
      return http.StreamedResponse(
        Stream.value(
          '{"type":"urn:stube:problem:unauthenticated","status":401,"title":"x"}'
              .codeUnits,
        ),
        401,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    return server.send(request);
  }
}

void main() {
  late Phone phone;
  late HouseholdServer households;
  late TablesServer server;
  late TablesApi api;
  late String table;
  late String row;
  late _Faults faults;
  late _Restored restored;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.roster.add(
      rosterMember(TablesServer.memberAccount, 'sam', 'Sam Reed', 'member'),
    );
    households.modules[homeId] = [
      navModule('tables', 'Tables', icon: 'grid', german: 'Tabellen'),
    ];
    households.extraManifestModules.add({
      'id': 'tables',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Tables', 'icon': 'grid'},
        'routes': ['/tables', '/tables/table/{id}'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': null,
      'content_reads': <String>[],
    });
    server = TablesServer(households);
    await signInTo(
      phone,
      server,
      moreScopes: const ['tables:read', 'tables:write'],
    );
    api = TablesApi(
      StubeClient(
        baseUrl: Uri.parse(home),
        httpClient: server,
        bearerToken: () => accessFor(homeId),
      ),
    );
    final made = await api.createTable(
      body: const TableTitle(title: 'Inventory'),
    );
    table = made.id;
    final named = await api.addTableField(
      id: table,
      ifMatch: made.etag,
      body: const NewTableField(kind: TableFieldKind.text, name: 'Name'),
    );
    row = (await api.addTableRow(
      id: table,
      body: NewTableRow(
        cells: {named.fields.single.id: const TableCellText(value: 'Drill')},
      ),
    )).id;
    server.clearLog();
    faults = _Faults(server)..appTable = table.split(':').last;
    restored = _Restored(server);
  });
  tearDown(() => phone.dispose());

  Finder name() => find.widgetWithText(TextField, 'Name');

  Future<void> until(WidgetTester t, Finder finder, String what) =>
      settleOrFail(t, done: () => finder.evaluate().isNotEmpty, what: what);

  Future<void> press(WidgetTester t, Finder finder) async {
    await until(t, finder, 'the control to press');
    await t.ensureVisible(finder);
    await t.pump();
    await t.tap(finder);
    for (var frame = 0; frame < 4; frame++) {
      await t.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> openTables(WidgetTester t) async {
    await until(t, find.text('Tables'), 'the Tables destination');
    await press(t, find.text('Tables').last);
  }

  /// Starts the whole app and opens the table.
  Future<void> start(WidgetTester t) async {
    t.view.physicalSize = const Size(390, 844);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.reset);
    households
      ..key = JsonWebKey.generate('RS256', keyBitLength: 2048)
      ..browser = FakeBrowser();
    await t.pumpWidget(
      StubeApp(
        httpClient: restored,
        openStorage: phone.open,
        secrets: phone.secrets,
        browser: households.browser!,
        webviewCookies: FakeCookieStore(),
        debugServers: false,
        themeMode: ThemeMode.light,
      ),
    );
    await openTables(t);
    await press(t, find.text('Inventory'));
    await until(t, find.text('Drill'), 'the rows');
  }

  Future<void> editDrill(WidgetTester t) async {
    await press(t, find.text('Drill'));
    await until(t, find.textContaining('Row details'), 'the row');
    if (find.text('Edit').evaluate().isNotEmpty) {
      await press(t, find.text('Edit'));
    }
    await until(t, name(), 'the row form');
    await t.enterText(name(), 'Hammer drill');
    await t.pump();
  }

  /// Sends the form while the sign-in is refused, then signs in again. Hub opens on Start.
  Future<void> refuseAndSignInAgain(
    WidgetTester t, {
    String button = 'Save',
    String account = subject,
  }) async {
    server.tablesStatus = 401;
    await press(t, find.widgetWithText(FilledButton, button));
    await press(t, find.widgetWithText(TextButton, 'Sign in again'));
    final signIn = find.widgetWithText(FilledButton, 'Sign in');
    await until(t, signIn, 'the sign-in page');
    server.tablesStatus = null;
    households.freshAccount = account;
    await press(t, signIn);
    await until(t, find.byType(NavigationBar), 'the signed-in shell');
    await t.pumpAndSettle();
    expect(
      find.text('Hammer drill'),
      findsNothing,
      reason: 'Hub opens on Start',
    );
  }

  /// The open form shows the typed text too, so only its closing says a save went through.
  Future<void> saved(WidgetTester t) =>
      settleOrFail(t, done: () => name().evaluate().isEmpty, what: 'the save');

  Iterable<TableCall> writes() =>
      server.calls.where((call) => call.method != 'GET');

  testWidgets('a_typed_row_comes_back_with_its_table', (t) async {
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t);
    final refused = writes().first;
    server.calls.clear();

    await openTables(t);
    await until(t, name(), 'the row form');
    expect(find.text('Hammer drill'), findsOneWidget);
    expect(writes(), isEmpty, reason: 'nothing is sent by itself');

    await press(t, find.widgetWithText(FilledButton, 'Save'));
    await saved(t);
    final stored = await t.runAsync(() => api.getTableRow(id: table, row: row));
    expect(
      stored!.cells.values.whereType<TableCellText>().single.value,
      'Hammer drill',
    );
    // The revision is the one the row was read with, not one read since.
    expect(writes().single.match, refused.match);
  });

  testWidgets('a_retried_add_keeps_its_key', (t) async {
    await start(t);
    await showBarAction(t, 'New row');
    await press(t, find.text('New row'));
    await until(t, name(), 'the row form');
    await t.enterText(name(), 'Hammer drill');
    await t.pump();
    await refuseAndSignInAgain(t, button: 'Add row');
    final refused = writes().first;
    server.calls.clear();

    await openTables(t);
    await until(t, name(), 'the row form');
    await press(t, find.widgetWithText(FilledButton, 'Add row'));
    await saved(t);

    expect(writes().single.key, refused.key);
    final rows = await t.runAsync(() => api.listTableRows(id: table));
    expect(rows!.items, hasLength(2));
  });

  testWidgets('a_typed_row_is_shown_to_no_other_account', (t) async {
    server.setGrantOnServer(table, TablesServer.memberAccount, 'editor');
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t, account: TablesServer.memberAccount);

    await openTables(t);
    await until(t, find.text('Inventory'), 'the table list');
    expect(find.text('Hammer drill'), findsNothing);
    expect(name(), findsNothing);
  });

  testWidgets('a_row_deleted_meanwhile_keeps_what_was_typed', (t) async {
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t);
    await t.runAsync(() async {
      final current = await api.getTableRow(id: table, row: row);
      await api.deleteTableRow(id: table, row: row, ifMatch: current.etag);
    });
    server.calls.clear();

    await openTables(t);
    await until(t, find.text('not-found'), 'that the row is gone');

    expect(find.text('Hammer drill'), findsOneWidget);
    final save = find.widgetWithText(FilledButton, 'Save');
    expect(t.widget<FilledButton>(save).onPressed, isNull);
    expect(writes(), isEmpty);
  });

  testWidgets('a_table_gone_meanwhile_says_so', (t) async {
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t);
    server.failNextTableReadStatus = 404;

    await openTables(t);
    await until(t, find.text('not-found'), 'that the table is gone');

    expect(name(), findsNothing);
    expect(find.text('Hammer drill'), findsNothing);
  });

  Future<void> failToLoad(WidgetTester t) async {
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t);
    server.failNextTableReadTransport = true;
    await openTables(t);
    await until(t, find.text('Could not load the table.'), 'the load problem');
  }

  testWidgets('a_retried_load_still_opens_the_form', (t) async {
    await failToLoad(t);
    await press(t, find.text('Retry'));
    await until(t, find.text('Hammer drill'), 'the row form');
  });

  // Below, the module is mounted by itself, so a test can take it to any table.
  HubNativeContext context([String path = '/']) => HubNativeContext(
    path: path,
    module: const host.ModuleInfo(id: 'tables', version: '0.1.0'),
    session: const host.SessionInfo(
      kind: host.SessionKind.user,
      accountId: subject,
      householdId: homeId,
      role: 'owner',
      displayName: 'Alex',
      locale: 'en',
      timeZone: 'UTC',
      scopes: ['tables:read', 'tables:write'],
    ),
    api: StubeClient(
      baseUrl: Uri.parse(home),
      httpClient: faults,
      bearerToken: () => accessFor(homeId),
    ),
    resolve: (_) async => const [],
    showToast: (_, _) {},
    progressSink: null,
    theme: const host.ThemeState(
      scheme: host.ThemeScheme.light,
      contrast: host.ThemeContrast.normal,
      reducedMotion: false,
    ),
  );

  late HeldForm held;
  setUp(() => held = HeldForm());

  Future<HubNativeContext> mount(WidgetTester t, [String path = '/']) async {
    // A page of its own each time, as after signing in again.
    await t.pumpWidget(const SizedBox.shrink());
    final ctx = context(path);
    await t.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.english,
          chosen: StubeLanguage.english,
          child: Scaffold(
            body: Builder(
              builder: (context) =>
                  TablesModule(held: held, account: 'alex').build(context, ctx),
            ),
          ),
        ),
      ),
    );
    return ctx;
  }

  Future<void> edit(WidgetTester t, String from, String to) async {
    await press(t, find.text(from));
    await until(t, find.text('Row details'), 'the row');
    if (find.widgetWithText(FilledButton, 'Edit').evaluate().isNotEmpty) {
      await press(t, find.widgetWithText(FilledButton, 'Edit'));
    }
    await until(t, name(), 'the row form');
    await t.enterText(name(), to);
  }

  Future<String> garage(WidgetTester t) async {
    return (await t.runAsync(() async {
      final made = await api.createTable(
        body: const TableTitle(title: 'Garage'),
      );
      final named = await api.addTableField(
        id: made.id,
        ifMatch: made.etag,
        body: const NewTableField(kind: TableFieldKind.text, name: 'Name'),
      );
      await api.addTableRow(
        id: made.id,
        body: NewTableRow(
          cells: {named.fields.single.id: const TableCellText(value: 'Spade')},
        ),
      );
      return made.id.split(':').last;
    }))!;
  }

  /// Types into Inventory's row and leaves it to sign in again.
  Future<void> leave(WidgetTester t) async {
    await mount(t, '/table/${table.split(':').last}');
    await edit(t, 'Drill', 'Hammer drill');
    held.keep();
  }

  Future<void> openInventory(WidgetTester t, HubNativeContext ctx) async {
    ctx.openRoute('/');
    await t.pump();
    await until(t, find.text('Inventory'), 'the table list');
    await press(t, find.text('Inventory'));
  }

  testWidgets('a_form_waits_while_another_table_opens', (t) async {
    final other = await garage(t);
    await leave(t);

    final ctx = await mount(t, '/table/$other');
    await until(t, find.text('Spade'), 'the other table');
    expect(name(), findsNothing);
    await openInventory(t, ctx);

    await until(t, find.text('Hammer drill'), 'the row form');
  });

  testWidgets('a_form_waits_after_going_back_from_a_failed_load', (t) async {
    await leave(t);
    server.failNextTableReadTransport = true;
    final ctx = await mount(t);
    await until(t, find.text('Could not load the table.'), 'the load problem');

    await openInventory(t, ctx);

    await until(t, find.text('Hammer drill'), 'the row form');
  });

  testWidgets('a_refused_table_drops_the_waiting_form', (t) async {
    await leave(t);
    server.failNextTableReadStatus = 403;
    final ctx = await mount(t);
    await until(t, find.text('forbidden'), 'the refusal');

    await openInventory(t, ctx);

    await until(t, find.text('Drill'), 'the rows');
    expect(name(), findsNothing);
  });

  testWidgets('an_open_form_wins_over_a_waiting_one', (t) async {
    final other = await garage(t);
    await leave(t);
    await mount(t, '/table/$other');
    await edit(t, 'Spade', 'Rake');
    held.keep();

    await mount(t);

    await until(t, find.text('Rake'), 'the form that was open last');
  });

  Finder save() => find.widgetWithText(FilledButton, 'Save');

  Future<void> deleteMeanwhile(WidgetTester t) async {
    await t.runAsync(() async {
      final current = await api.getTableRow(id: table, row: row);
      await api.deleteTableRow(id: table, row: row, ifMatch: current.etag);
    });
  }

  testWidgets('saving_a_deleted_row_keeps_what_was_typed', (t) async {
    await leave(t);
    await deleteMeanwhile(t);

    await press(t, save());
    await until(t, find.text('not-found'), 'that the row is gone');

    expect(find.text('Hammer drill'), findsOneWidget);
    expect(t.widget<FilledButton>(save()).onPressed, isNull);
    expect(find.text('Delete row'), findsNothing);
  });

  testWidgets('saving_into_a_gone_table_keeps_nothing', (t) async {
    await leave(t);
    await deleteMeanwhile(t);
    server.failNextTableReadStatus = 404;

    await press(t, save());
    await until(t, find.text('Retry'), 'the problem page');

    expect(find.text('not-found'), findsOneWidget);
    expect(name(), findsNothing);
    expect(find.text('Hammer drill'), findsNothing);
  });

  testWidgets('a_deleted_row_with_no_answer_can_be_saved_again', (t) async {
    await leave(t);
    await deleteMeanwhile(t);
    server.failNextTableReadTransport = true;

    await press(t, save());
    await until(t, find.textContaining('Could not save'), 'the failure');
    expect(find.text('Hammer drill'), findsOneWidget);

    await press(t, save());
    await until(t, find.text('not-found'), 'that the row is gone');
    expect(find.text('Hammer drill'), findsOneWidget);
  });

  /// Types into Inventory's row, opened by its app link, and leaves it to sign in again.
  Future<void> leaveApp(WidgetTester t) async {
    await mount(t, '/app/$_appId');
    await edit(t, 'Drill', 'Hammer drill');
    held.keep();
  }

  /// Inventory opens without a form, and a sign-in later brings none either.
  Future<void> nothingKept(WidgetTester t, HubNativeContext ctx) async {
    await openInventory(t, ctx);
    await until(t, find.text('Drill'), 'the rows');
    expect(name(), findsNothing);
    held.keep();
    await mount(t, '/table/${table.split(':').last}');
    await until(t, find.text('Drill'), 'the rows');
    expect(name(), findsNothing);
  }

  testWidgets('a_form_left_through_an_app_link_comes_back', (t) async {
    await leaveApp(t);
    await mount(t);
    await until(t, find.text('Hammer drill'), 'the row form');
  });

  for (final status in [403, 404]) {
    testWidgets('a_refused_app_link_drops_the_form_$status', (t) async {
      await leaveApp(t);
      faults.appStatus = status;
      final ctx = await mount(t);
      await until(t, find.byType(StubeProblemView), 'the refusal');
      expect(find.text('Hammer drill'), findsNothing);
      faults.appStatus = null;

      await nothingKept(t, ctx);
    });
  }

  /// A form waits while its table fails to load, and the list of tables is read again.
  Future<HubNativeContext> waiting(WidgetTester t) async {
    await leave(t);
    server.failNextTableReadTransport = true;
    final ctx = await mount(t);
    await until(t, find.text('Could not load the table.'), 'the load problem');
    return ctx;
  }

  testWidgets('an_unshared_table_drops_the_waiting_form', (t) async {
    final ctx = await waiting(t);
    faults.unlisted = true;
    ctx.openRoute('/');
    await until(t, find.text('No tables yet'), 'the empty list');
    faults.unlisted = false;
    ctx.openRoute('/table/${table.split(':').last}');
    await until(t, find.text('Drill'), 'the rows');
    expect(name(), findsNothing);
  });

  testWidgets('a_refused_list_drops_the_waiting_form', (t) async {
    final ctx = await waiting(t);
    server.failNextTableListStatus = 403;
    ctx.openRoute('/');
    await until(t, find.byType(StubeProblemView), 'the refusal');
    ctx.openRoute('/table/${table.split(':').last}');
    await until(t, find.text('Drill'), 'the rows');
    expect(name(), findsNothing);
  });

  /// Neither the form nor the typed text is left, on screen or for later.
  Future<void> removed(WidgetTester t) async {
    await until(t, find.byType(StubeProblemView), 'the problem page');
    expect(name(), findsNothing);
    expect(find.text('Hammer drill'), findsNothing);
    faults
      ..rowGone = false
      ..tableGoneWithRow = false;
    held.keep();
    await mount(t);
    await until(t, find.text('Inventory'), 'the table list');
    expect(name(), findsNothing);
  }

  testWidgets('a_table_gone_at_the_restored_row_check_keeps_nothing', (
    t,
  ) async {
    await leave(t);
    faults
      ..rowGone = true
      ..tableGoneWithRow = true;
    await mount(t);
    await removed(t);
  });

  /// The form after somebody else saved the row first, which offers to load it again.
  Future<void> conflicted(WidgetTester t) async {
    await leave(t);
    await mount(t);
    await until(t, find.text('Hammer drill'), 'the row form');
    await t.runAsync(() async {
      final current = await api.getTableRow(id: table, row: row);
      await api.editTableRow(
        id: table,
        row: row,
        ifMatch: current.etag,
        body: TablePatch(
          cells: {current.cells.keys.single: const TableCellText(value: 'Saw')},
        ),
      );
    });
    await press(t, save());
    await until(t, find.text('Reload latest'), 'the conflict');
  }

  testWidgets('reloading_a_deleted_row_keeps_what_was_typed', (t) async {
    await conflicted(t);
    faults.rowGone = true;
    await press(t, find.text('Reload latest'));
    await until(t, find.text('not-found'), 'that the row is gone');

    expect(find.text('Hammer drill'), findsOneWidget);
    expect(t.widget<FilledButton>(save()).onPressed, isNull);
    expect(find.text('Reload latest'), findsNothing);
  });

  testWidgets('reloading_in_a_gone_table_keeps_nothing', (t) async {
    await conflicted(t);
    faults
      ..rowGone = true
      ..tableGoneWithRow = true;
    await press(t, find.text('Reload latest'));
    await removed(t);
  });

  testWidgets('deleting_a_deleted_row_keeps_what_was_typed', (t) async {
    await leave(t);
    await mount(t);
    await until(t, find.text('Hammer drill'), 'the row form');
    faults.rowGone = true;
    await press(t, find.text('Delete row'));
    await press(t, find.widgetWithText(FilledButton, 'Delete'));
    await until(t, find.text('not-found'), 'that the row is gone');

    expect(find.text('Hammer drill'), findsOneWidget);
    expect(t.widget<FilledButton>(save()).onPressed, isNull);
  });

  // The hold itself: who gets it back.
  for (final (name, account, household) in [
    ('household', 'alex', cabinId),
    ('account', 'sam', homeId),
    // An account's key is made of its server and its id.
    (
      'server',
      accountKeyFor(Uri.parse('https://elsewhere.example'), 'alex'),
      homeId,
    ),
  ]) {
    test('another_${name}_gets_nothing', () {
      final hold = HeldForm()
        ..watch('alex', homeId, () => 'typed')
        ..keep();
      expect(hold.take(account, household), isNull);
    });
  }

  test('signing_out_keeps_nothing', () {
    final hold = HeldForm()
      ..watch('alex', homeId, () => 'typed')
      ..keep()
      ..drop();
    expect(hold.take('alex', homeId), isNull);
  });

  testWidgets('a_sign_in_that_ends_keeps_nothing', (t) async {
    await start(t);
    await editDrill(t);
    await refuseAndSignInAgain(t);
    // Tables was not opened yet, so the form still waits when this sign-in ends.
    restored.ended = true;
    server.tablesStatus = 401;
    await press(t, find.text('Tables').last);
    final signIn = find.widgetWithText(FilledButton, 'Sign in');
    await until(t, signIn, 'the sign-in page');
    restored.ended = false;
    server.tablesStatus = null;
    await press(t, signIn);
    await until(t, find.byType(NavigationBar), 'the signed-in shell');
    await t.pumpAndSettle();

    await openTables(t);
    await until(t, find.text('Inventory'), 'the table list');
    expect(find.text('Hammer drill'), findsNothing);
    expect(name(), findsNothing);
  });

  /// Waits until a request of [kind] is held, then lets the page settle.
  Future<void> asked(WidgetTester t, String kind) => settleOrFail(
    t,
    done: () => faults.waiting[kind]?.isNotEmpty ?? false,
    what: 'the held $kind',
  );

  Future<void> answer(WidgetTester t, String kind, [int? status]) async {
    await asked(t, kind);
    faults.release(kind, status);
    for (var round = 0; round < 8; round++) {
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 25)),
      );
      await t.pump(const Duration(milliseconds: 100));
    }
  }

  /// No form and none of the typed text, now or after signing in again.
  void closed() {
    expect(name(), findsNothing);
    expect(find.text('Hammer drill'), findsNothing);
  }

  /// The typed text stays, the row is said to be gone and nothing can be sent.
  void gone(WidgetTester t) {
    expect(find.text('Hammer drill'), findsOneWidget);
    expect(find.text('not-found'), findsOneWidget);
    expect(t.widget<FilledButton>(save()).onPressed, isNull);
    expect(find.text('Delete row'), findsNothing);
    expect(find.widgetWithText(FilledButton, 'Delete'), findsNothing);
    expect(find.text('Reload latest'), findsNothing);
  }

  /// A new page, as after signing in again, with the held form.
  Future<HubNativeContext> back(
    WidgetTester t,
    Set<String> hold, [
    String path = '/',
  ]) async {
    faults.hold.addAll(hold);
    return mount(t, path);
  }

  Future<void> formShows(WidgetTester t) =>
      until(t, find.text('Hammer drill'), 'the row form');

  Future<void> confirmDelete(WidgetTester t) async {
    await press(t, find.text('Delete row'));
    await press(t, find.widgetWithText(FilledButton, 'Delete'));
  }

  /// Comes back to the app, which reads the open table again.
  Future<void> resume(WidgetTester t) async {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      t.binding.handleAppLifecycleStateChanged(state);
    }
    await t.pump();
  }

  // Each pair of requests that can be on their way together, answered in both orders.
  for (final tableFirst in [true, false]) {
    final order = tableFirst ? 'before' : 'after';

    testWidgets('a_table_answering_$order the_list_without_it', (t) async {
      await leave(t);
      faults.unlisted = true;
      await back(t, {'table', 'list'});
      await answer(t, tableFirst ? 'table' : 'list');
      await answer(t, tableFirst ? 'list' : 'table');
      closed();
    });

    testWidgets('a_table_answering_$order a_refused_list', (t) async {
      await leave(t);
      await back(t, {'table', 'list'});
      if (tableFirst) await answer(t, 'table');
      await answer(t, 'list', 403);
      if (!tableFirst) await answer(t, 'table');
      closed();
    });

    testWidgets('a_refused_table_answering_$order the_list', (t) async {
      await leave(t);
      await back(t, {'table', 'list'});
      if (tableFirst) await answer(t, 'table', 404);
      await answer(t, 'list');
      if (!tableFirst) await answer(t, 'table', 404);
      closed();
    });

    testWidgets('an_app_link_answering_$order the_list_without_its_table', (
      t,
    ) async {
      await leaveApp(t);
      faults.unlisted = true;
      await back(t, {'app', 'list'});
      await answer(t, tableFirst ? 'app' : 'list');
      await answer(t, tableFirst ? 'list' : 'app');
      closed();
    });

    testWidgets('a_refused_app_link_answering_$order the_list', (t) async {
      await leaveApp(t);
      await back(t, {'app', 'list'});
      if (tableFirst) await answer(t, 'app', 404);
      await answer(t, 'list');
      if (!tableFirst) await answer(t, 'app', 404);
      closed();
    });
  }

  for (final first in [true, false]) {
    final order = first ? 'before' : 'after';

    testWidgets('a_gone_row_check_answering_$order a_save_conflict', (t) async {
      await leave(t);
      await back(t, {'row', 'save'});
      await formShows(t);
      await press(t, save());
      if (first) await answer(t, 'row', 404);
      await answer(t, 'save', 412);
      if (!first) await answer(t, 'row', 404);
      gone(t);
    });

    testWidgets('a_gone_row_check_answering_$order a_failed_save', (t) async {
      await leave(t);
      await back(t, {'row', 'save'});
      await formShows(t);
      await press(t, save());
      if (first) await answer(t, 'row', 404);
      await answer(t, 'save', 503);
      if (!first) await answer(t, 'row', 404);
      gone(t);
    });

    testWidgets('a_gone_row_check_answering_$order a_save_that_went_through', (
      t,
    ) async {
      await leave(t);
      await back(t, {'row', 'save'});
      await formShows(t);
      await press(t, save());
      if (first) await answer(t, 'row', 404);
      await answer(t, 'save');
      if (!first) await answer(t, 'row', 404);
      expect(name(), findsNothing);
    });

    testWidgets('a_gone_row_check_answering_$order a_delete_conflict', (
      t,
    ) async {
      await leave(t);
      await back(t, {'row', 'delete'});
      await formShows(t);
      await confirmDelete(t);
      if (first) await answer(t, 'row', 404);
      await answer(t, 'delete', 412);
      if (!first) await answer(t, 'row', 404);
      gone(t);
    });

    testWidgets('a_gone_row_check_answering_$order a_reload', (t) async {
      await conflicted(t);
      held.keep();
      await back(t, {'row'});
      await formShows(t);
      await press(t, find.text('Reload latest'));
      // The check was asked first, the reload second.
      if (first) {
        await answer(t, 'row', 404);
        await answer(t, 'row');
        gone(t);
      } else {
        final check = faults.waiting['row']!.removeAt(0);
        await answer(t, 'row');
        check.complete(404);
        await until(t, find.text('not-found'), 'that the row is gone');
        expect(t.widget<FilledButton>(save()).onPressed, isNull);
      }
    });

    for (final (what, send) in <(String, Future<void> Function(WidgetTester))>[
      ('row', (t) async {}),
      ('save', (t) => press(t, save())),
      ('delete', confirmDelete),
    ]) {
      testWidgets('a_list_without_the_table_answering_$order the_$what', (
        t,
      ) async {
        await leave(t);
        faults.unlisted = true;
        await back(t, {'list', what});
        await formShows(t);
        await send(t);
        if (first) await answer(t, 'list');
        await answer(t, what);
        if (!first) await answer(t, 'list');
        // A save answered first has closed the form itself, and the grid shows it.
        if (what == 'save' && !first) {
          expect(name(), findsNothing);
        } else {
          closed();
        }
      });

      testWidgets('a_refused_table_refresh_answering_$order the_$what', (
        t,
      ) async {
        await leave(t);
        await back(t, {what});
        await formShows(t);
        await send(t);
        faults.hold.add('table');
        await resume(t);
        if (first) await answer(t, 'table', 404);
        await answer(t, what);
        if (!first) await answer(t, 'table', 404);
        closed();
      });
    }

    for (final (what, send) in <(String, Future<void> Function(WidgetTester))>[
      ('row', (t) async {}),
      ('save', (t) => press(t, save())),
      ('delete', confirmDelete),
    ]) {
      testWidgets('a_refused_app_link_refresh_answering_$order the_$what', (
        t,
      ) async {
        await leaveApp(t);
        await back(t, {what});
        await formShows(t);
        await send(t);
        faults.hold.add('app');
        await resume(t);
        if (first) await answer(t, 'app', 404);
        await answer(t, what);
        if (!first) await answer(t, 'app', 404);
        closed();
      });
    }
  }

  testWidgets('a_row_said_gone_stays_so_when_the_next_check_fails', (t) async {
    await leave(t);
    faults.rowGone = true;
    await mount(t);
    await until(t, find.text('not-found'), 'that the row is gone');
    held.keep();
    faults.rowGone = false;
    await back(t, {'row'});
    await formShows(t);
    if (faults.waiting['row'] case final asked? when asked.isNotEmpty) {
      await answer(t, 'row', 0);
    }
    gone(t);
  });

  testWidgets('a_delete_confirmation_closes_when_the_row_is_gone', (t) async {
    await leave(t);
    await back(t, {'row'});
    await formShows(t);
    await press(t, find.text('Delete row'));
    expect(find.widgetWithText(FilledButton, 'Delete'), findsOneWidget);
    await answer(t, 'row', 404);
    gone(t);
    expect(faults.writes, isEmpty);
  });
}

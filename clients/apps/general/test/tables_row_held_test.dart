// What is typed into an open row form survives signing in again. Runs the real app, as only
// it can sign in again.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:http/http.dart' as http;
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart' hide TableRow, TableCell;
import 'package:stube_core/tables.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/page_bar.dart';
import 'tables_fixture.dart';

/// A restored sign-in has to renew its token first, as with a real server.
class _Restored extends http.BaseClient {
  _Restored(this.server);
  final TablesServer server;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.url.path == '/oauth/token' &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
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
        httpClient: _Restored(server),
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
    await until(t, find.text('Hammer drill'), 'the saved row');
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
    await until(t, find.text('Drill'), 'the rows');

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
}

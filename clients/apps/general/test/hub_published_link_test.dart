// Household published links in Hub: resolve /app/<global id>, recheck grants and refresh.
import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/native_module_mount.dart';
import 'package:general/modules/native_module_page.dart';
import 'package:general/modules/native_modules.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/tables.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/page_bar.dart';
import 'tables_fixture.dart';

typedef _AppCall = ({
  String method,
  String path,
  String account,
  String? key,
  Map<String, dynamic>? body,
});

/// [TablesServer] plus the authenticated Tables app detail route.
class _LinkServer extends TablesServer {
  _LinkServer(super.households);

  final apps = <String, Map<String, Object?>>{};
  final appCalls = <_AppCall>[];
  final requestLog = <({String method, String path, String account})>[];
  int? failNextAppLookupStatus;
  var _seq = 0;

  String _newUuid() =>
      '0190bb00-0000-7000-8000-${(++_seq).toString().padLeft(12, '0')}';

  String? _account(http.BaseRequest request) {
    final header = request.headers['authorization'];
    for (final account in [subject, TablesServer.memberAccount]) {
      if (header == 'Bearer ${accessFor(homeId, account: account)}') {
        return account;
      }
    }
    return null;
  }

  String? _role(String tableId, String account) =>
      account == subject ? 'owner' : grantOf(tableId, account);

  http.StreamedResponse _json(int status, Object body, {String? type}) =>
      http.StreamedResponse(
        Stream.value(utf8.encode(jsonEncode(body))),
        status,
        headers: {'content-type': type ?? 'application/json'},
      );

  http.StreamedResponse _problem(int status, String type) => _json(status, {
    'type': 'urn:stube:problem:$type',
    'title': type,
    'status': status,
  }, type: 'application/problem+json');

  Map<String, Object?> _app(String local) {
    final app = apps[local]!;
    return {
      'id': app['id'] as String,
      'table_id': app['table_id'] as String,
      'name': app['name'] as String,
      'icon': app['icon'] as String,
    };
  }

  @override
  void clearLog() {
    super.clearLog();
    appCalls.clear();
    requestLog.clear();
    failNextAppLookupStatus = null;
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    final account = _account(request);
    requestLog.add((
      method: request.method,
      path: path,
      account: account ?? '',
    ));
    if (!path.startsWith('/api/tables/v1/apps')) {
      return super.send(request);
    }
    if (account == null) {
      unauthorized.add('${request.method} $path');
      return _problem(401, 'unauthenticated');
    }
    final key = request.headers['idempotency-key'];
    final bodyText = request.method == 'GET' || request.method == 'DELETE'
        ? ''
        : await request.finalize().bytesToString();
    final body = bodyText.isEmpty
        ? null
        : jsonDecode(bodyText) as Map<String, dynamic>;
    appCalls.add((
      method: request.method,
      path: path,
      account: account,
      key: key,
      body: body,
    ));
    if (request.method != 'GET' && key == null) {
      return _problem(400, 'validation');
    }
    final tail = request.url.pathSegments.skip(4).toList();

    if (tail.isEmpty) {
      if (request.method == 'GET') {
        return _json(200, {
          'items': [
            for (final local in apps.keys)
              if (_role(apps[local]!['table_id']! as String, account) != null)
                {
                  'id': apps[local]!['id'],
                  'name': apps[local]!['name'],
                  'icon': apps[local]!['icon'],
                },
          ],
        });
      }
      if (request.method != 'POST') return _problem(404, 'not-found');
      final tableId = body?['table_id'] as String?;
      final name = (body?['name'] as String?)?.trim();
      final icon = body?['icon'] as String?;
      if (tableId == null ||
          name == null ||
          name.isEmpty ||
          icon == null ||
          icon.isEmpty) {
        return _problem(400, 'validation');
      }
      final role = _role(tableId, account);
      if (role == null) return _problem(404, 'not-found');
      if (role != 'owner') return _problem(403, 'forbidden');
      if (apps.values.any((app) => app['table_id'] == tableId)) {
        return _problem(409, 'conflict');
      }
      final local = _newUuid();
      apps[local] = {
        'id': 'stube:tables:app:$local',
        'table_id': tableId,
        'name': name,
        'icon': icon,
      };
      return _json(200, _app(local));
    }

    final local = tail.single;
    if (request.method == 'GET') {
      final status = failNextAppLookupStatus;
      if (status != null) {
        failNextAppLookupStatus = null;
        return _problem(status, status == 503 ? 'unavailable' : 'not-found');
      }
    }
    final found = apps[local];
    if (found == null) return _problem(404, 'not-found');
    final role = _role(found['table_id']! as String, account);
    if (role == null) return _problem(404, 'not-found');
    if (request.method == 'GET') return _json(200, _app(local));
    return _problem(404, 'not-found');
  }
}

TablesApi _api(_LinkServer server, {String account = subject}) => TablesApi(
  StubeClient(
    baseUrl: Uri.parse(home),
    httpClient: server,
    bearerToken: () => accessFor(homeId, account: account),
  ),
);

typedef _Seed = ({String tableId, String rowId, String locationField});

Future<_Seed> _seedInventory(_LinkServer server) async {
  final api = _api(server);
  var table = await api.createTable(body: const TableTitle(title: 'Inventory'));
  final tableId = table.id;

  Future<TableField> add(String name, TableFieldKind kind) async {
    table = await api.addTableField(
      id: tableId,
      ifMatch: '"${table.revision}"',
      body: NewTableField(kind: kind, name: name),
    );
    return table.fields.last;
  }

  final name = await add('Name', TableFieldKind.text);
  final price = await add('Price', TableFieldKind.decimal);
  final purchased = await add('Purchased', TableFieldKind.date);
  final location = await add('Location', TableFieldKind.text);

  final drill = await api.addTableRow(
    id: tableId,
    body: NewTableRow(
      cells: {
        name.id: const TableCellText(value: 'Drill'),
        price.id: const TableCellDecimal(value: '12.30'),
        purchased.id: const TableCellDate(value: '2026-12-20'),
        location.id: const TableCellText(value: 'Garage'),
      },
    ),
  );
  await api.addTableRow(
    id: tableId,
    body: NewTableRow(
      cells: {
        name.id: const TableCellText(value: 'Saw'),
        price.id: const TableCellDecimal(value: '45.00'),
        purchased.id: const TableCellDate(value: '2026-01-15'),
        location.id: const TableCellText(value: 'Loft'),
      },
    ),
  );
  server.clearLog();
  return (tableId: tableId, rowId: drill.id, locationField: location.id);
}

Future<void> _share(
  _LinkServer server,
  String tableId,
  TableGrantRole role,
) async {
  await _api(server).shareTable(
    id: tableId,
    account: TablesServer.memberAccount,
    ifMatch: '"${server.revisionOf(tableId)}"',
    body: TableGrant(role: role),
  );
}

Future<HouseholdApp> _publishApi(_LinkServer server, _Seed seed) =>
    _api(server).publishTableApp(
      body: NewHouseholdApp(
        tableId: seed.tableId,
        name: 'Home Inventory',
        icon: 'grid',
      ),
    );

String _local(String globalId) => globalId.split(':').last;

int _appDetailReads(_LinkServer server, String local, {String? account}) =>
    server.appCalls
        .where(
          (call) =>
              call.method == 'GET' &&
              call.path == '/api/tables/v1/apps/$local' &&
              (account == null || call.account == account),
        )
        .length;

ModuleItem _tablesModule() => ModuleItem(
  enabled: true,
  id: 'tables',
  protocols: const <String>[],
  surface: const <String, Object?>{
    'nav': <String, Object?>{'name': 'Tables', 'icon': 'grid'},
    'dynamic_apps': true,
  },
  version: '0.1.0',
);

void main() {
  late Phone phone;
  late HouseholdServer households;
  late _LinkServer server;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.roster.add(
      rosterMember(TablesServer.memberAccount, 'sam', 'Sam Reed', 'member'),
    );
    final tablesModule = navModule(
      'tables',
      'Tables',
      icon: 'grid',
      german: 'Tabellen',
    );
    final surface = tablesModule['surface']! as Map<String, Object?>;
    surface['routes'] = ['/tables', '/tables/table/{id}'];
    surface['dynamic_apps'] = true;
    households.modules[homeId] = [tablesModule];
    households.extraManifestModules.add({
      'id': 'tables',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {
          'name': 'Tables',
          'icon': 'grid',
          'names': {'de': 'Tabellen'},
        },
        'routes': ['/tables', '/tables/table/{id}'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
        'dynamic_apps': true,
      },
      'bundle': null,
      'content_reads': <String>[],
    });
    server = _LinkServer(households);
  });

  tearDown(() => phone.dispose());

  Future<void> openLink(
    WidgetTester tester, {
    required AccountSession session,
    required String path,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final mount = NativeModuleMount(
      moduleId: 'tables',
      session: session,
      httpClient: server,
      factories: [hubNativeModules['tables']!],
      onToast: (_, _) {},
      onAuthenticationFailure: (_) async {},
    );
    addTearDown(mount.dispose);
    mount.openRoute(path);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: NativeModulePage(
          mount: mount,
          module: _tablesModule(),
          serverName: 'Home',
          serverOrigin: Uri.parse(home),
          openInBrowser: (url) =>
              fail('unexpected external browser fallback: $url'),
          onSignInAgain: () {},
        ),
      ),
    );
  }

  Future<void> backgroundAndBack(WidgetTester tester) async {
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await settle(tester);
  }

  testWidgets('hub_published_link_rechecks_grants_and_refresh', (tester) async {
    final seed = await _seedInventory(server);
    await _share(server, seed.tableId, TableGrantRole.editor);
    final app = await _publishApi(server, seed);
    final localApp = _local(app.id);
    server.clearLog();

    final signed = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    await openLink(tester, session: signed.session, path: '/app/${app.id}');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'published native grid',
    );
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(server.unauthorized, isEmpty);
    final timeline = server.requestLog.toList();
    final appAt = timeline.indexWhere(
      (r) => r.method == 'GET' && r.path == '/api/tables/v1/apps/$localApp',
    );
    final tableAt = timeline.indexWhere(
      (r) =>
          r.method == 'GET' &&
          r.path == '/api/tables/v1/tables/${seed.tableId}',
    );
    expect(appAt, greaterThanOrEqualTo(0));
    expect(tableAt, greaterThan(appAt));
    expect(timeline.every((r) => !r.path.contains('stube:tables:')), isTrue);

    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isNotEmpty,
      what: 'editor row',
    );
    await tester.enterText(find.widgetWithText(TextField, 'Location'), 'Shed');
    final beforeSave = server.calls.length;
    await tester.tap(find.text('Save'));
    await settleOrFail(
      tester,
      done: () =>
          server.calls.skip(beforeSave).any((c) => c.method == 'PATCH') &&
          find.textContaining('Location: Shed').evaluate().isNotEmpty,
      what: 'saved editor row',
    );
    final patch = server.calls
        .skip(beforeSave)
        .singleWhere((c) => c.method == 'PATCH');
    expect(patch.account, TablesServer.memberAccount);
    expect(
      patch.path,
      '/api/tables/v1/tables/${seed.tableId}/rows/${seed.rowId}',
    );
    expect(patch.key, isNotNull);

    final saved = await _api(server)
        .getTableRow(id: seed.tableId, row: seed.rowId);
    await _api(server).editTableRow(
      id: seed.tableId,
      row: seed.rowId,
      ifMatch: '"${saved.revision}"',
      body: TablePatch(
        cells: {seed.locationField: const TableCellText(value: 'Attic')},
      ),
    );
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => find.textContaining('Location: Attic').evaluate().isNotEmpty,
      what: 'refreshed link grid',
    );
    expect(server.tableReads.last.account, TablesServer.memberAccount);

    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isNotEmpty,
      what: 'editor row before downgrade',
    );
    await tester.enterText(
      find.widgetWithText(TextField, 'Location'),
      'Basement',
    );
    server.setGrantOnServer(seed.tableId, TablesServer.memberAccount, 'reader');
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          find.byType(TextField).evaluate().isEmpty &&
          find.text('Drill').evaluate().isNotEmpty &&
          find.text('New row').evaluate().isEmpty,
      what: 'app reader after downgrade',
    );
    expect(find.text('Basement'), findsNothing);
    expect(find.text('Rename table'), findsNothing);
    expect(barOffers('Share'), isFalse);
    expect(find.textContaining('Location: Attic'), findsOneWidget);

    final readsBefore = _appDetailReads(server, localApp);
    server.revokeOnServer(seed.tableId, TablesServer.memberAccount);
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          _appDetailReads(server, localApp) > readsBefore &&
          find.text('Drill').evaluate().isEmpty &&
          find.text('Attic').evaluate().isEmpty,
      what: 'cleared revoked link grid',
    );
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(
      find.textContaining(RegExp('not.?found', caseSensitive: false)),
      findsWidgets,
    );
    expect(find.byType(TextField), findsNothing);
    expect(find.byType(Dialog), findsNothing);
    expect(server.unauthorized, isEmpty);

    await tester.pumpWidget(const SizedBox.shrink());
    await _share(server, seed.tableId, TableGrantRole.reader);
    await openLink(tester, session: signed.session, path: '/app/${app.id}');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'reader native grid',
    );
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(barOffers('Publish as app'), isFalse);
    expect(barOffers('Remove app'), isFalse);
    expect(find.text('Rename table'), findsNothing);
    expect(find.text('New row'), findsNothing);
    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isNotEmpty,
      what: 'reader row',
    );
    expect(
      tester.widget<TextField>(find.widgetWithText(TextField, 'Name')).enabled,
      isFalse,
    );
    expect(find.text('Save'), findsNothing);
    expect(find.text('Close'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_published_link_rejects_malformed_target', (tester) async {
    final signed = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    await openLink(
      tester,
      session: signed.session,
      path: '/app/stube:tables:app:not-a-uuid',
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeProblemView).evaluate().isNotEmpty,
      what: 'malformed link problem',
    );
    expect(
      find.textContaining(RegExp('not.?found', caseSensitive: false)),
      findsWidgets,
    );
    expect(server.appCalls, isEmpty);
    expect(server.tableReads, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_published_link_retries_same_app_after_grant_restored', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final app = await _publishApi(server, seed);
    final localApp = _local(app.id);
    server.clearLog();

    final signed = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    await openLink(tester, session: signed.session, path: '/app/${app.id}');
    await settleOrFail(
      tester,
      done: () => find.byType(StubeProblemView).evaluate().isNotEmpty,
      what: 'denied app link problem',
    );
    expect(
      find.textContaining(RegExp('not.?found', caseSensitive: false)),
      findsWidgets,
    );
    expect(_appDetailReads(server, localApp), 1);

    await _share(server, seed.tableId, TableGrantRole.editor);
    final readsBefore = _appDetailReads(server, localApp);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty ||
          find.text('New table').evaluate().isNotEmpty,
      what: 'retried original app grid or table list',
    );
    expect(_appDetailReads(server, localApp), greaterThan(readsBefore));
    expect(find.text('Drill'), findsOneWidget);
    expect(find.text('New table'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_published_link_late_list_keeps_failed_app_route', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await _share(server, seed.tableId, TableGrantRole.editor);
    final app = await _publishApi(server, seed);
    final localApp = _local(app.id);
    server.clearLog();

    final signed = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    final hold = Completer<void>();
    server.holdTableList = hold;
    server.failNextAppLookupStatus = 503;
    await openLink(tester, session: signed.session, path: '/app/${app.id}');
    await settleOrFail(
      tester,
      done: () =>
          find.byType(StubeProblemView).evaluate().isNotEmpty &&
          find.text('Retry').evaluate().isNotEmpty &&
          server.requestLog.any(
            (r) => r.method == 'GET' && r.path == '/api/tables/v1/tables',
          ),
      what: 'failed app lookup while list is held',
    );
    expect(_appDetailReads(server, localApp), 1);

    hold.complete();
    await settle(tester);
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    expect(find.text('New table'), findsNothing);
    expect(find.text('Drill'), findsNothing);

    await tester.tap(find.text('Retry'));
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'original grid after retrying failed app lookup',
    );
    expect(_appDetailReads(server, localApp), 2);
    expect(find.text('New table'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  for (final status in [401, 403, 404]) {
    final kept = status == 401;
    testWidgets('hub_direct_table_late_list_${status}_'
        '${kept ? 'keeps' : 'clears'}_grid_and_draft', (tester) async {
      final seed = await _seedInventory(server);
      await _share(server, seed.tableId, TableGrantRole.editor);
      server.clearLog();

      final signed = await real(
        tester,
        () => signInTo(
          phone,
          server,
          account: TablesServer.memberAccount,
          moreScopes: const ['tables:read', 'tables:write'],
        ),
      );
      final listHold = Completer<void>();
      server.holdTableList = listHold;
      server.failNextTableListStatus = status;
      await openLink(
        tester,
        session: signed.session,
        path: '/table/${seed.tableId}',
      );
      await settleOrFail(
        tester,
        done: () =>
            find.text('Drill').evaluate().isNotEmpty &&
            server.requestLog.any(
              (r) => r.method == 'GET' && r.path == '/api/tables/v1/tables',
            ),
        what: '$status direct table grid while list is held',
      );

      await tester.tap(find.text('Drill'));
      await settleOrFail(
        tester,
        done: () => find.byType(TextField).evaluate().isNotEmpty,
        what: '$status row editor',
      );
      await tester.enterText(
        find.widgetWithText(TextField, 'Location'),
        'Basement',
      );
      await tester.pump();
      expect(find.text('Basement'), findsOneWidget);

      listHold.complete();
      await settleOrFail(
        tester,
        done: () =>
            server.tableListReplies == 1 &&
            (kept || find.byType(StubeProblemView).evaluate().isNotEmpty),
        what: '$status late list reply',
      );
      if (kept) {
        // A refused sign-in that has not ended takes nothing away.
        await settle(tester);
        expect(find.text('Basement'), findsOneWidget);
        expect(find.byType(TextField), findsWidgets);
        expect(find.byType(StubeProblemView), findsNothing);
        return;
      }
      expect(find.text('Drill'), findsNothing);
      expect(find.text('Inventory'), findsNothing);
      expect(find.text('Basement'), findsNothing);
      expect(find.byType(TextField), findsNothing);

      final beforeRetry = server.calls.length;
      await tester.tap(find.text('Retry'));
      await settleOrFail(
        tester,
        done: () => find.text('Drill').evaluate().isNotEmpty,
        what: '$status direct table retry',
      );
      expect(find.byType(StubeProblemView), findsNothing);
      expect(find.byTooltip('All tables'), findsOneWidget);
      expect(find.text('Basement'), findsNothing);
      final retryCalls = server.calls.skip(beforeRetry).toList();
      expect(
        retryCalls.any(
          (c) =>
              c.method == 'GET' &&
              c.path == '/api/tables/v1/tables/${seed.tableId}',
        ),
        isTrue,
      );
      expect(
        retryCalls.any(
          (c) => c.method == 'GET' && c.path == '/api/tables/v1/tables',
        ),
        isFalse,
      );
      expect(server.unauthorized, isEmpty);
      expect(tester.takeException(), isNull);
    });
  }
}

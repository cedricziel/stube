// Household apps in Hub: publish, open through /app/<global id>, remove and lose access.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/tables.dart';
import 'package:stube_module/stube_module.dart' show StubeClient;
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/page_bar.dart';
import 'support/refusing_client.dart';
import 'tables_fixture.dart';

typedef _AppCall = ({
  String method,
  String path,
  String account,
  String? key,
  Map<String, dynamic>? body,
});

/// [TablesServer] plus the real Tables app endpoints, scoped to current grants.
class _AppServer extends TablesServer {
  _AppServer(super.households);

  final apps = <String, Map<String, Object?>>{};
  final appCalls = <_AppCall>[];
  final requestLog = <({String method, String path, String account})>[];

  /// Answers the next N non-GET app requests with an unanswered 503 without
  /// applying them, standing for a reply whose outcome the client cannot see.
  int unansweredAppWrites = 0;

  /// Fails the next non-GET app request with this status without applying it.
  int? failNextAppWriteStatus;

  /// Holds the next app-list response after taking its snapshot.
  Completer<void>? holdNextAppList;

  /// Holds the next app-detail response after taking its snapshot.
  Completer<void>? holdNextAppDetail;
  var _seq = 0;

  String appIdForTable(String tableId) =>
      apps.values.singleWhere((app) => app['table_id'] == tableId)['id']!
          as String;

  @override
  void clearLog() {
    super.clearLog();
    appCalls.clear();
    requestLog.clear();
    failNextAppWriteStatus = null;
    holdNextAppList = null;
    holdNextAppDetail = null;
  }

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
    if (request.method != 'GET' && unansweredAppWrites > 0) {
      unansweredAppWrites--;
      return _problem(503, 'unavailable');
    }
    final forcedStatus = request.method == 'GET'
        ? null
        : failNextAppWriteStatus;
    if (forcedStatus != null) {
      failNextAppWriteStatus = null;
      return _problem(forcedStatus, switch (forcedStatus) {
        403 => 'forbidden',
        404 => 'not-found',
        409 => 'conflict',
        _ => 'failed',
      });
    }
    final tail = request.url.pathSegments.skip(4).toList();

    if (tail.isEmpty) {
      if (request.method == 'GET') {
        final snapshot = {
          'items': [
            for (final local in apps.keys)
              if (_role(apps[local]!['table_id']! as String, account) != null)
                {
                  'id': apps[local]!['id'],
                  'name': apps[local]!['name'],
                  'icon': apps[local]!['icon'],
                },
          ],
        };
        final hold = holdNextAppList;
        if (hold != null) {
          holdNextAppList = null;
          await hold.future;
        }
        return _json(200, snapshot);
      }
      if (request.method != 'POST') return _problem(404, 'not-found');
      final tableId = body?['table_id'] as String?;
      final name = (body?['name'] as String?)?.trim();
      final icon = body?['icon'] as String?;
      if (tableId == null ||
          name == null ||
          name.isEmpty ||
          name.runes.length > 80 ||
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
    final found = apps[local];
    if (found == null) return _problem(404, 'not-found');
    final role = _role(found['table_id']! as String, account);
    if (role == null) return _problem(404, 'not-found');
    if (request.method == 'GET') {
      final snapshot = _app(local);
      final hold = holdNextAppDetail;
      if (hold != null) {
        holdNextAppDetail = null;
        await hold.future;
      }
      return _json(200, snapshot);
    }
    if (request.method == 'DELETE') {
      if (role != 'owner') return _problem(403, 'forbidden');
      final removed = _app(local);
      apps.remove(local);
      return _json(200, removed);
    }
    return _problem(404, 'not-found');
  }
}

TablesApi _api(_AppServer server, {String account = subject}) => TablesApi(
  StubeClient(
    baseUrl: Uri.parse(home),
    httpClient: server,
    bearerToken: () => accessFor(homeId, account: account),
  ),
);

typedef _Seed = ({
  String tableId,
  String rowId,
  String nameField,
  String priceField,
  String locationField,
});

Future<_Seed> _seedInventory(_AppServer server) async {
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
        name.id: TableCellText(value: 'Drill'),
        price.id: TableCellDecimal(value: '12.30'),
        purchased.id: TableCellDate(value: '2026-12-20'),
        location.id: TableCellText(value: 'Garage'),
      },
    ),
  );
  await api.addTableRow(
    id: tableId,
    body: NewTableRow(
      cells: {
        name.id: TableCellText(value: 'Saw'),
        price.id: TableCellDecimal(value: '45.00'),
        purchased.id: TableCellDate(value: '2026-01-15'),
        location.id: TableCellText(value: 'Loft'),
      },
    ),
  );
  server.clearLog();
  return (
    tableId: tableId,
    rowId: drill.id,
    nameField: name.id,
    priceField: price.id,
    locationField: location.id,
  );
}

Future<void> _share(
  _AppServer server,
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

Future<HouseholdApp> _publishApi(_AppServer server, _Seed seed) =>
    _api(server).publishTableApp(
      body: NewHouseholdApp(
        tableId: seed.tableId,
        name: 'Home Inventory',
        icon: 'grid',
      ),
    );

String _local(String globalId) => globalId.split(':').last;

int _appDetailReads(_AppServer server, String local, {String? account}) =>
    server.appCalls
        .where(
          (call) =>
              call.method == 'GET' &&
              call.path == '/api/tables/v1/apps/$local' &&
              (account == null || call.account == account),
        )
        .length;

int _appListReads(_AppServer server) => server.appCalls
    .where((call) => call.method == 'GET' && call.path == '/api/tables/v1/apps')
    .length;

Future<void> _loadMaterialIcons() async {
  final flutterRoot = Platform.environment['FLUTTER_ROOT'];
  if (flutterRoot == null) {
    fail('Run this capture through flutter so FLUTTER_ROOT is set.');
  }
  final icons = await File(
    '$flutterRoot/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
  ).readAsBytes();
  await (FontLoader(
    'MaterialIcons',
  )..addFont(Future.value(ByteData.sublistView(icons)))).load();
}

const _shotKey = ValueKey('hub-household-apps-shot');

Future<void> _saveShot(
  WidgetTester tester,
  String directory,
  String name,
) async {
  expect(tester.takeException(), isNull);
  final boundary = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(_shotKey),
  );
  await tester.runAsync(() async {
    final image = await boundary.toImage(pixelRatio: 2);
    final png = await image.toByteData(format: ui.ImageByteFormat.png);
    await File('$directory/$name').writeAsBytes(png!.buffer.asUint8List());
    image.dispose();
  });
}

void main() {
  late Phone phone;
  late ServerRegistry registry;
  late HouseholdServer households;
  late _AppServer server;
  late AccountSessions sessions;
  late RefusingClient refusing;
  var signedOut = 0;
  late AccountSession session;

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
    server = _AppServer(households);
    refusing = RefusingClient(server);
    signedOut = 0;
    final signed = await signInTo(
      phone,
      refusing,
      moreScopes: const ['tables:read', 'tables:write'],
    );
    sessions = signed.sessions;
    session = signed.session;
    registry = ServerRegistry.release(
      httpClient: server,
      storage: FileServerStorage(File('${phone.root.path}/servers.json')),
    );
    await registry.load();
  });

  tearDown(() => phone.dispose());

  Future<void> openHub(
    WidgetTester tester, {
    AccountSessions? usingSessions,
    AccountSession? asSession,
    Size size = const Size(390, 844),
    ThemeData? theme,
    Key? captureKey,
    DateTime Function()? now,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final app = MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: theme ?? StubeTheme.light(),
      home: ModuleShell(
        session: asSession ?? session,
        sessions: usingSessions ?? sessions,
        httpClient: refusing,
        webSession: WebSessionCleanup(FakeCookieStore()),
        nativeModules: hubModulesFor(registry),
        openInBrowser: (url) => fail('unexpected external browser fallback'),
        onSignInAgain: () {},
        onSignedOut: (_, _) => signedOut++,
        now: now ?? DateTime.now,
      ),
    );
    await tester.pumpWidget(
      captureKey == null ? app : RepaintBoundary(key: captureKey, child: app),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
      what: 'signed-in Hub shell',
    );
    expect(generalOAuthApp.modules, contains('tables'));
    expect(households.modulesRequests(), greaterThan(0));
  }

  Future<void> tapText(
    WidgetTester tester,
    String text, {
    bool last = false,
  }) async {
    await showBarAction(tester, text);
    final finder = find.text(text);
    expect(finder, findsWidgets, reason: 'missing text: $text');
    final target = last ? finder.last : finder.first;
    await tester.ensureVisible(target);
    await tester.tap(target);
    await settle(tester);
  }

  Finder destination(String label) {
    final bar = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text(label),
    );
    if (bar.evaluate().isNotEmpty) return bar.first;
    final rail = find.descendant(
      of: find.byType(NavigationRail),
      matching: find.text(label),
    );
    expect(rail, findsOneWidget, reason: 'missing destination $label');
    return rail.first;
  }

  Future<void> tapHome(WidgetTester tester) async {
    await tester.tap(destination('Home'));
    await settle(tester);
  }

  Finder homeTile(String appId) => find.byKey(ValueKey('home-tile-$appId'));

  Future<void> openAppFromHome(
    WidgetTester tester,
    String appId, {
    required String what,
  }) async {
    await settleOrFail(
      tester,
      done: () => homeTile(appId).evaluate().isNotEmpty,
      what: 'launcher entry $what',
    );
    await tester.ensureVisible(homeTile(appId));
    await tester.tap(homeTile(appId));
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: '$what published grid',
    );
  }

  Finder field(String label) => find.widgetWithText(TextField, label);

  Future<void> openRowEditor(WidgetTester tester, String row) async {
    await tapText(tester, row);
    if (find.text('Edit').evaluate().isNotEmpty) await tapText(tester, 'Edit');
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isNotEmpty,
      what: 'row editor',
    );
  }

  String dialogText(WidgetTester tester) {
    final dialog = find.byType(Dialog);
    final texts = tester.widgetList<Text>(
      find.descendant(of: dialog, matching: find.byType(Text)),
    );
    return texts.map((text) => text.data ?? '').join('\n');
  }

  Future<void> tapDialogButton(WidgetTester tester, String label) async {
    final dialog = find.byType(Dialog);
    final button = find.descendant(
      of: dialog,
      matching: find.widgetWithText(FilledButton, label),
    );
    expect(button, findsOneWidget, reason: 'dialog button $label');
    await tester.tap(button);
    await settle(tester);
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

  Future<({_Seed seed, Completer<void> listHold})>
  openOwnerGridWithHeldPublication(WidgetTester tester) async {
    final seed = await _seedInventory(server);
    server.clearLog();
    await openHub(tester);
    await tester.tap(destination('Tables'));
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables list',
    );
    final listHold = Completer<void>();
    addTearDown(() {
      if (!listHold.isCompleted) listHold.complete();
    });
    server.holdNextAppList = listHold;
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty &&
          server.appCalls.any(
            (call) =>
                call.method == 'GET' && call.path == '/api/tables/v1/apps',
          ),
      what: 'owner grid with held publication check',
    );
    expect(barOffers('Checking published apps'), isTrue);
    expect(barOffers('Publish as app'), isFalse);
    return (seed: seed, listHold: listHold);
  }

  Future<Completer<void>> holdTableRefresh(WidgetTester tester) async {
    final refreshHold = Completer<void>();
    addTearDown(() {
      if (!refreshHold.isCompleted) refreshHold.complete();
    });
    server.holdTableRead = refreshHold;
    final readsBefore = server.tableReads.length;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => server.tableReads.length > readsBefore,
      what: 'held refresh table detail',
    );
    expect(refreshHold.isCompleted, isFalse);
    return refreshHold;
  }

  group('a refused app lookup', () {
    final stale = find.text('Couldn’t refresh. This may be out of date.');
    bool apps(String path) => path == '/api/tables/v1/apps';

    VoidCallback? action(WidgetTester tester, String label) => tester
        .widget<StubePageBar>(find.byType(StubePageBar))
        .actions
        .singleWhere((action) => action.label == label)
        .onPressed;

    /// Publishes the table, then has the next look for its app refused.
    Future<void> refused(WidgetTester tester) async {
      await _seedInventory(server);
      await openHub(tester);
      await tester.tap(destination('Tables'));
      await settleOrFail(
        tester,
        done: () => find.text('Inventory').evaluate().isNotEmpty,
        what: 'Tables list',
      );
      await tapText(tester, 'Inventory');
      await settleOrFail(
        tester,
        done: () => barOffers('Publish as app'),
        what: 'owner grid',
      );
      await tapText(tester, 'Publish as app');
      await tapDialogButton(tester, 'Publish');
      await settleOrFail(
        tester,
        done: () =>
            find.byType(Dialog).evaluate().isEmpty && barOffers('Remove app'),
        what: 'published app',
      );
      refusing.refuses = apps;
      await tapText(tester, 'Refresh');
      await settleOrFail(
        tester,
        done: () => stale.evaluate().isNotEmpty,
        what: 'the stale notice',
      );
    }

    Future<void> retry(WidgetTester tester) async {
      await tester.tap(find.text('Retry'));
      await tester.pump();
    }

    testWidgets('keeps the app, and does not remove it', (tester) async {
      await refused(tester);
      expect(action(tester, 'Remove app'), isNull);

      refusing.refuses = (_) => false;
      await retry(tester);
      await settleOrFail(
        tester,
        done: () => stale.evaluate().isEmpty,
        what: 'the fresh read',
      );
      expect(action(tester, 'Remove app'), isNotNull);
    });

    for (final status in [403, 404]) {
      testWidgets('forgets the app at once on $status', (tester) async {
        await refused(tester);
        refusing.refuses = (_) => false;
        status == 403 ? refusing.forbids = apps : refusing.misses = apps;
        await retry(tester);
        await settleOrFail(
          tester,
          done: () => !barOffers('Remove app'),
          what: 'the app to go',
        );
        expect(stale, findsNothing);
      });
    }

    testWidgets('goes when the sign-in has ended', (tester) async {
      await refused(tester);
      refusing
        ..ended = true
        ..refuses = (path) => path.startsWith('/api/');
      await retry(tester);
      await settleOrFail(tester, done: () => signedOut > 0, what: 'sign-out');
      await tester.pump(const Duration(seconds: 1));
      expect(find.text('Drill'), findsNothing);
    });
  });

  testWidgets('hub_publish_open_remove_compact_and_wide', (tester) async {
    final seed = await _seedInventory(server);
    await _share(server, seed.tableId, TableGrantRole.editor);
    server.clearLog();
    final semantics = tester.ensureSemantics();

    // Owner publishes from the table grid on a compact window.
    await openHub(tester);
    await tester.tap(destination('Tables'));
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables list',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'owner grid',
    );
    expect(barOffers('Publish as app'), isTrue);
    expect(barOffers('Remove app'), isFalse);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));

    await tapText(tester, 'Publish as app');
    expect(find.byType(Dialog), findsOneWidget);
    final publishCopy = dialogText(tester);
    expect(
      publishCopy,
      matches(
        RegExp(
          r'shar|access|permission|who can (see|open|edit)|visible',
          caseSensitive: false,
        ),
      ),
      reason: 'publish confirmation says sharing stays as it is',
    );
    expect(
      publishCopy,
      matches(
        RegExp(r'keep|same|unchanged|preserv|stay', caseSensitive: false),
      ),
    );
    final nameField = find
        .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
        .first;
    expect(
      tester.widget<TextField>(nameField).decoration?.labelText,
      isNotNull,
    );
    await tester.enterText(nameField, 'Home Inventory');
    expect(server.appCalls.where((call) => call.method == 'POST'), isEmpty);
    await tapDialogButton(tester, 'Publish');
    await settleOrFail(
      tester,
      done: () =>
          server.appCalls.any(
            (call) =>
                call.method == 'POST' && call.path == '/api/tables/v1/apps',
          ) &&
          find.byType(Dialog).evaluate().isEmpty &&
          barOffers('Remove app'),
      what: 'published app',
    );
    final post = server.appCalls.singleWhere(
      (call) => call.method == 'POST' && call.path == '/api/tables/v1/apps',
    );
    expect(post.account, subject);
    expect(post.key, isNotNull);
    expect(post.body?['table_id'], seed.tableId);
    expect(post.body?['name'], 'Home Inventory');
    expect(post.body?['icon'], isA<String>());
    expect((post.body!['icon'] as String), isNotEmpty);
    expect(tester.takeException(), isNull);
    expect(barOffers('Publish as app'), isFalse);
    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), 'editor');
    final appId = server.appIdForTable(seed.tableId);
    final localApp = _local(appId);

    // Editor opens the published app from the launcher through the global app route.
    await tester.pumpWidget(const SizedBox.shrink());
    final sam = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    server.clearLog();
    await openHub(tester, usingSessions: sam.sessions, asSession: sam.session);
    final start = server.requestLog.length;
    await openAppFromHome(tester, appId, what: 'editor');
    expect(
      _appDetailReads(server, localApp, account: TablesServer.memberAccount),
      greaterThanOrEqualTo(1),
    );
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(server.unauthorized, isEmpty);
    final timeline = server.requestLog.skip(start).toList();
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
    expect(barOffers('Publish as app'), isFalse);
    expect(barOffers('Remove app'), isFalse);
    expect(find.text('Rename table'), findsNothing);
    expect(find.text('Columns'), findsNothing);
    expect(find.text('New row'), findsOneWidget);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Location'), 'Shed');
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () =>
          server.calls.any((call) => call.method == 'PATCH') &&
          find.textContaining('Location: Shed').evaluate().isNotEmpty,
      what: 'editor row change',
    );
    final saved = await _api(
      server,
      account: TablesServer.memberAccount,
    ).getTableRow(id: seed.tableId, row: seed.rowId);
    expect((saved.cells[seed.locationField]! as TableCellText).value, 'Shed');
    final patch = server.calls.singleWhere((call) => call.method == 'PATCH');
    expect(
      patch.path,
      '/api/tables/v1/tables/${seed.tableId}/rows/${seed.rowId}',
    );
    expect(patch.account, TablesServer.memberAccount);
    expect(patch.key, isNotNull);

    // Reader sees the same original grid read-only, without owner controls.
    await tester.pumpWidget(const SizedBox.shrink());
    await _share(server, seed.tableId, TableGrantRole.reader);
    server.clearLog();
    await openHub(tester, usingSessions: sam.sessions, asSession: sam.session);
    await openAppFromHome(tester, appId, what: 'reader');
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(barOffers('Publish as app'), isFalse);
    expect(barOffers('Remove app'), isFalse);
    expect(find.text('Rename table'), findsNothing);
    expect(find.text('Columns'), findsNothing);
    expect(find.text('New row'), findsNothing);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await openRowEditor(tester, 'Drill');
    expect(tester.widget<TextField>(field('Name')).enabled, isFalse);
    expect(find.text('Save'), findsNothing);
    expect(find.text('Delete row'), findsNothing);
    expect(find.text('Close'), findsOneWidget);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    // Owner reopens from Home, checks the wide grid and removes the app.
    await tester.pumpWidget(const SizedBox.shrink());
    final owner = await real(
      tester,
      () => signInTo(
        phone,
        server,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    server.clearLog();
    await openHub(
      tester,
      usingSessions: owner.sessions,
      asSession: owner.session,
    );
    await openAppFromHome(tester, appId, what: 'owner');
    expect(barOffers('Remove app'), isTrue);
    expect(barOffers('Publish as app'), isFalse);
    tester.view.physicalSize = const Size(1024, 768);
    await tester.pump();
    await settle(tester);
    expect(find.byType(NavigationRail), findsOneWidget);
    for (final text in [
      'Inventory',
      'Drill',
      'Saw',
      'Name',
      'Price',
      'Purchased',
      'Location',
    ]) {
      expect(find.text(text), findsWidgets, reason: text);
    }
    expect(tester.takeException(), isNull);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    await tapText(tester, 'Remove app');
    expect(find.byType(Dialog), findsOneWidget);
    final removeCopy = dialogText(tester);
    expect(
      removeCopy,
      matches(RegExp(r'table|rows|records', caseSensitive: false)),
    );
    expect(
      removeCopy,
      matches(
        RegExp(
          r'keep|kept|remain|stays?|preserv|not delete',
          caseSensitive: false,
        ),
      ),
    );
    expect(
      removeCopy,
      matches(RegExp(r'shar|access|permission', caseSensitive: false)),
    );
    expect(server.appCalls.where((call) => call.method == 'DELETE'), isEmpty);
    await tapDialogButton(tester, 'Remove app');
    await settleOrFail(
      tester,
      done: () =>
          server.appCalls.any(
            (call) =>
                call.method == 'DELETE' &&
                call.path == '/api/tables/v1/apps/$localApp',
          ) &&
          find.byType(Dialog).evaluate().isEmpty &&
          barOffers('Publish as app'),
      what: 'removed app',
    );
    final delete = server.appCalls.singleWhere(
      (call) => call.method == 'DELETE',
    );
    expect(delete.account, subject);
    expect(delete.key, isNotNull);
    expect(server.apps, isEmpty);
    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), 'reader');
    final kept = await _api(server).getTable(id: seed.tableId);
    expect(kept.title, 'Inventory');
    final keptRow = await _api(server)
        .getTableRow(id: seed.tableId, row: seed.rowId);
    expect((keptRow.cells[seed.nameField]! as TableCellText).value, 'Drill');
    expect(server.calls.where((call) => call.method == 'DELETE'), isEmpty);

    await tapHome(tester);
    await settleOrFail(
      tester,
      done: () => homeTile(appId).evaluate().isEmpty,
      what: 'removed launcher entry',
    );
    expect(find.text('Tables'), findsWidgets);
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  testWidgets('hub_ambiguous_publish_and_remove_retry_same_key', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    server.clearLog();

    await openHub(tester);
    await tester.tap(destination('Tables'));
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables list',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty &&
          barOffers('Publish as app'),
      what: 'owner table',
    );

    // A 503 leaves the publish outcome unknown; Try again in the same dialog
    // replays the one POST with its key and body.
    server.unansweredAppWrites = 1;
    await tapText(tester, 'Publish as app');
    final nameField = find
        .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
        .first;
    await tester.enterText(nameField, 'Home Inventory');
    await tapDialogButton(tester, 'Publish');
    await settleOrFail(
      tester,
      done: () =>
          find.byType(Dialog).evaluate().isNotEmpty &&
          find
              .textContaining('Could not confirm the app was published')
              .evaluate()
              .isNotEmpty &&
          find
              .descendant(
                of: find.byType(Dialog),
                matching: find.widgetWithText(FilledButton, 'Try again'),
              )
              .evaluate()
              .isNotEmpty,
      what: 'unanswered publish in same dialog',
    );
    expect(
      server.appCalls.where((call) => call.method == 'POST'),
      hasLength(1),
    );
    expect(server.apps, isEmpty);
    await tapDialogButton(tester, 'Try again');
    await settleOrFail(
      tester,
      done: () =>
          server.apps.isNotEmpty &&
          find.byType(Dialog).evaluate().isEmpty &&
          barOffers('Remove app'),
      what: 'published on retry',
    );
    final posts = server.appCalls
        .where(
          (call) => call.method == 'POST' && call.path == '/api/tables/v1/apps',
        )
        .toList();
    expect(posts, hasLength(2));
    final publishKey = posts.first.key;
    expect(publishKey, isNotNull);
    expect(publishKey, isNotEmpty);
    expect(posts.last.key, publishKey);
    expect(posts.first.body?['name'], 'Home Inventory');
    expect(posts.last.body, posts.first.body);

    // The same for an unanswered removal: same key, same app target, and a
    // different key from the publish.
    final appId = server.appIdForTable(seed.tableId);
    final localApp = _local(appId);
    server.unansweredAppWrites = 1;
    await tapText(tester, 'Remove app');
    await tapDialogButton(tester, 'Remove app');
    await settleOrFail(
      tester,
      done: () =>
          find.byType(Dialog).evaluate().isNotEmpty &&
          find
              .textContaining('Could not confirm the removal')
              .evaluate()
              .isNotEmpty &&
          find
              .descendant(
                of: find.byType(Dialog),
                matching: find.widgetWithText(FilledButton, 'Try again'),
              )
              .evaluate()
              .isNotEmpty,
      what: 'unanswered removal in same dialog',
    );
    expect(
      server.appCalls.where((call) => call.method == 'DELETE'),
      hasLength(1),
    );
    expect(server.apps.keys, contains(localApp));
    await tapDialogButton(tester, 'Try again');
    await settleOrFail(
      tester,
      done: () =>
          server.apps.isEmpty &&
          find.byType(Dialog).evaluate().isEmpty &&
          barOffers('Publish as app'),
      what: 'removed on retry',
    );
    final deletes = server.appCalls
        .where((call) => call.method == 'DELETE')
        .toList();
    expect(deletes, hasLength(2));
    final removeKey = deletes.first.key;
    expect(removeKey, isNotNull);
    expect(removeKey, isNotEmpty);
    expect(removeKey, isNot(publishKey));
    expect(deletes.last.key, removeKey);
    expect(
      deletes.map((call) => call.path),
      everyElement('/api/tables/v1/apps/$localApp'),
    );
    expect(deletes.last.path, deletes.first.path);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_revocation_clears_published_grid', (tester) async {
    final seed = await _seedInventory(server);
    await _share(server, seed.tableId, TableGrantRole.editor);
    final app = await _publishApi(server, seed);
    final localApp = _local(app.id);
    server.clearLog();

    final sam = await real(
      tester,
      () => signInTo(
        phone,
        server,
        account: TablesServer.memberAccount,
        moreScopes: const ['tables:read', 'tables:write'],
      ),
    );
    await openHub(tester, usingSessions: sam.sessions, asSession: sam.session);
    await openAppFromHome(tester, app.id, what: 'editor');
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Location'), 'Attic');
    expect(find.text('Attic'), findsOneWidget);

    // The owner revokes the member's grant while the grid and draft are open.
    final readsBefore = _appDetailReads(server, localApp);
    server.revokeOnServer(seed.tableId, TablesServer.memberAccount);
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          _appDetailReads(server, localApp) > readsBefore &&
          find.text('Drill').evaluate().isEmpty &&
          find.text('Saw').evaluate().isEmpty,
      what: 'cleared revoked published grid',
    );
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(
      find.textContaining(RegExp('not.?found', caseSensitive: false)),
      findsWidgets,
    );
    expect(find.text('Inventory'), findsNothing);
    expect(find.text('Drill'), findsNothing);
    expect(find.text('Attic'), findsNothing);
    expect(find.byType(TextField), findsNothing);
    expect(find.byType(Dialog), findsNothing);
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(server.unauthorized, isEmpty);

    // The launcher drops the revoked entry on refresh without losing Tables.
    await tapHome(tester);
    await settleOrFail(
      tester,
      done: () => homeTile(app.id).evaluate().isEmpty,
      what: 'drop revoked launcher entry',
    );
    expect(find.text('Tables'), findsWidgets);

    // Restore access, reopen, then remove the publication and resync again.
    await tester.pumpWidget(const SizedBox.shrink());
    await _share(server, seed.tableId, TableGrantRole.editor);
    server.clearLog();
    await openHub(tester, usingSessions: sam.sessions, asSession: sam.session);
    await openAppFromHome(tester, app.id, what: 'restored editor');
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Location'), 'Cellar');
    final detailReads = _appDetailReads(server, localApp);
    await _api(server).unpublishTableApp(id: localApp);
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          _appDetailReads(server, localApp) > detailReads &&
          find.text('Drill').evaluate().isEmpty &&
          find.text('Saw').evaluate().isEmpty,
      what: 'cleared removed published grid',
    );
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.text('Inventory'), findsNothing);
    expect(find.text('Drill'), findsNothing);
    expect(find.text('Cellar'), findsNothing);
    expect(find.byType(TextField), findsNothing);
    expect(find.byType(Dialog), findsNothing);
    expect(
      server.appCalls.where((call) => call.method == 'DELETE').single.account,
      subject,
    );
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'hub_refresh_stale_app_detail_does_not_resurrect_unpublished_app',
    (tester) async {
      final seed = await _seedInventory(server);
      await _share(server, seed.tableId, TableGrantRole.editor);
      final app = await _publishApi(server, seed);
      final localApp = _local(app.id);
      server.clearLog();

      await openHub(tester);
      await openAppFromHome(tester, app.id, what: 'owner');
      await settleOrFail(
        tester,
        done: () => barOffers('Remove app'),
        what: 'owner publication controls',
      );
      expect(barOffers('Publish as app'), isFalse);

      final hold = Completer<void>();
      addTearDown(() {
        if (!hold.isCompleted) hold.complete();
      });
      server.holdNextAppDetail = hold;
      final appReads = _appDetailReads(server, localApp);
      await tapText(tester, 'Refresh');
      await settleOrFail(
        tester,
        done: () => _appDetailReads(server, localApp) > appReads,
        what: 'held refresh app detail',
      );
      expect(hold.isCompleted, isFalse);

      await tapText(tester, 'Remove app');
      await tapDialogButton(tester, 'Remove app');
      await settleOrFail(
        tester,
        done: () =>
            server.apps.isEmpty &&
            find.byType(Dialog).evaluate().isEmpty &&
            barOffers('Publish as app'),
        what: 'unpublished while refresh held',
      );
      expect(find.text('Drill'), findsOneWidget);
      expect(barOffers('Remove app'), isFalse);

      hold.complete();
      await settle(tester);
      expect(barOffers('Remove app'), isFalse);
      expect(barOffers('Publish as app'), isTrue);
      expect(find.text('Drill'), findsOneWidget);
      expect(find.text('Saw'), findsOneWidget);
      expect(find.byType(StubeProblemView), findsNothing);

      final tableReads = server.tableReads.length;
      final appReadsAfterRelease = _appDetailReads(server, localApp);
      await backgroundAndBack(tester);
      await settleOrFail(
        tester,
        done: () => server.tableReads.length > tableReads,
        what: 'resync underlying table after unpublish',
      );
      expect(server.tableReads.last.id, seed.tableId);
      expect(_appDetailReads(server, localApp), appReadsAfterRelease);
      expect(find.text('Drill'), findsOneWidget);
      expect(barOffers('Publish as app'), isTrue);
      expect(barOffers('Remove app'), isFalse);
      expect(find.byType(StubeProblemView), findsNothing);
      expect(server.unauthorized, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'hub_failed_table_refresh_with_unknown_publication_offers_retry',
    (tester) async {
      await _seedInventory(server);
      server.clearLog();

      await openHub(tester);
      await tester.tap(destination('Tables'));
      await settleOrFail(
        tester,
        done: () => find.text('Inventory').evaluate().isNotEmpty,
        what: 'Tables list',
      );
      final listHold = Completer<void>();
      addTearDown(() {
        if (!listHold.isCompleted) listHold.complete();
      });
      server.holdNextAppList = listHold;
      await tapText(tester, 'Inventory');
      await settleOrFail(
        tester,
        done: () =>
            find.text('Drill').evaluate().isNotEmpty &&
            server.appCalls.any(
              (call) =>
                  call.method == 'GET' && call.path == '/api/tables/v1/apps',
            ),
        what: 'owner grid with held publication check',
      );
      expect(barOffers('Checking published apps'), isTrue);
      expect(barOffers('Publish as app'), isFalse);
      expect(barOffers('Check published apps again'), isFalse);

      server.failNextTableReadStatus = 503;
      await tapText(tester, 'Refresh');
      await settleOrFail(
        tester,
        done: () => barOffers('Check published apps again'),
        what: 'publication retry after failed table refresh',
        timeout: const Duration(seconds: 5),
      );
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(find.text('Drill'), findsOneWidget);

      await tapText(tester, 'Check published apps again');
      await settleOrFail(
        tester,
        done: () => barOffers('Publish as app'),
        what: 'publication retried after failed refresh',
        timeout: const Duration(seconds: 5),
      );
      expect(find.byType(CircularProgressIndicator), findsNothing);
      listHold.complete();
      await settle(tester);
      expect(barOffers('Publish as app'), isTrue);
      expect(barOffers('Remove app'), isFalse);
      expect(find.text('Drill'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('hub_refresh_schema_save_reloads_unknown_publication', (
    tester,
  ) async {
    final opened = await openOwnerGridWithHeldPublication(tester);
    final seed = opened.seed;
    final listHold = opened.listHold;
    final refreshHold = await holdTableRefresh(tester);
    final listsBefore = _appListReads(server);

    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Pantry');
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () =>
          server.calls.any(
            (call) =>
                call.method == 'PATCH' &&
                call.path == '/api/tables/v1/tables/${seed.tableId}',
          ) &&
          find.widgetWithText(TextField, 'Table name').evaluate().isEmpty,
      what: 'schema save while refresh held',
      timeout: const Duration(seconds: 5),
    );
    expect(refreshHold.isCompleted, isFalse);
    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);

    refreshHold.complete();
    listHold.complete();
    await settleOrFail(
      tester,
      done: () => barOffers('Publish as app'),
      what: 'publication after schema save during refresh',
      timeout: const Duration(seconds: 5),
    );
    expect(_appListReads(server), greaterThan(listsBefore));
    expect(find.byType(CircularProgressIndicator), findsNothing);
    expect(barOffers('Remove app'), isFalse);
    expect(find.text('Pantry'), findsOneWidget);
    await tapText(tester, 'Columns');
    expect(find.text('Drill'), findsOneWidget);
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_refresh_share_update_reloads_unknown_publication', (
    tester,
  ) async {
    final opened = await openOwnerGridWithHeldPublication(tester);
    final seed = opened.seed;
    final listHold = opened.listHold;
    final refreshHold = await holdTableRefresh(tester);
    final listsBefore = _appListReads(server);

    await tapText(tester, 'Share');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sam Reed').evaluate().isNotEmpty &&
          server.calls.any(
            (call) => call.method == 'GET' && call.path.endsWith('/members'),
          ),
      what: 'share panel while refresh held',
    );
    await tapText(tester, 'Sam Reed');
    final dialogShare = find.descendant(
      of: find.byType(Dialog),
      matching: find.widgetWithText(FilledButton, 'Share'),
    );
    expect(dialogShare, findsOneWidget);
    await tester.tap(dialogShare);
    await settle(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.memberWrites.any(
            (write) => write.account == TablesServer.memberAccount,
          ) &&
          find.byType(Dialog).evaluate().isEmpty,
      what: 'sharing update while refresh held',
      timeout: const Duration(seconds: 5),
    );
    expect(refreshHold.isCompleted, isFalse);

    refreshHold.complete();
    listHold.complete();
    await settleOrFail(
      tester,
      done: () => barOffers('Publish as app'),
      what: 'publication after sharing update during refresh',
      timeout: const Duration(seconds: 5),
    );
    expect(_appListReads(server), greaterThan(listsBefore));
    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), 'reader');
    expect(find.byType(CircularProgressIndicator), findsNothing);
    expect(barOffers('Remove app'), isFalse);
    expect(find.text('Drill'), findsOneWidget);
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_duplicate_publish_conflict_reconciles_existing_app', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    server.clearLog();
    final semantics = tester.ensureSemantics();

    await openHub(tester);
    await tester.tap(destination('Tables'));
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables list',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty &&
          barOffers('Publish as app'),
      what: 'owner table before duplicate publish',
    );

    // Another client publishes the same table after this grid loaded.
    final existing = await _publishApi(server, seed);
    final localExisting = _local(existing.id);
    final listReads = server.appCalls
        .where(
          (call) => call.method == 'GET' && call.path == '/api/tables/v1/apps',
        )
        .length;
    final postsBefore = server.appCalls
        .where((call) => call.method == 'POST')
        .length;

    await tapText(tester, 'Publish as app');
    final nameField = find
        .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
        .first;
    await tester.enterText(nameField, 'Stale Inventory');
    await tapDialogButton(tester, 'Publish');
    await settleOrFail(
      tester,
      done: () =>
          find.byType(Dialog).evaluate().isEmpty && barOffers('Remove app'),
      what: 'reconciled existing publication',
      timeout: const Duration(seconds: 5),
    );
    expect(barOffers('Publish as app'), isFalse);
    final posts = server.appCalls
        .where(
          (call) => call.method == 'POST' && call.path == '/api/tables/v1/apps',
        )
        .skip(postsBefore)
        .toList();
    expect(posts, hasLength(1));
    expect(posts.single.body?['name'], 'Stale Inventory');
    expect(
      server.appCalls
          .where(
            (call) =>
                call.method == 'GET' && call.path == '/api/tables/v1/apps',
          )
          .length,
      greaterThan(listReads),
    );
    expect(_appDetailReads(server, localExisting), greaterThanOrEqualTo(1));
    expect(server.apps, hasLength(1));
    expect(server.apps[localExisting]!['name'], 'Home Inventory');

    await tapText(tester, 'Remove app');
    expect(find.text('Remove app “Home Inventory”?'), findsOneWidget);
    await tester.tap(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.widgetWithText(TextButton, 'Cancel'),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(Dialog).evaluate().isEmpty,
      what: 'closed reconciled remove dialog',
    );
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  testWidgets('hub_publish_conflict_without_publication_keeps_same_key', (
    tester,
  ) async {
    await _seedInventory(server);
    server.clearLog();

    await openHub(tester);
    await tester.tap(destination('Tables'));
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables list',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty &&
          barOffers('Publish as app'),
      what: 'owner table before conflict',
    );

    server.failNextAppWriteStatus = 409;
    await tapText(tester, 'Publish as app');
    final nameField = find
        .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
        .first;
    await tester.enterText(nameField, 'Home Inventory');
    await tapDialogButton(tester, 'Publish');
    await settleOrFail(
      tester,
      done: () =>
          find.byType(Dialog).evaluate().isNotEmpty &&
          find
              .textContaining('Could not confirm the app was published')
              .evaluate()
              .isNotEmpty &&
          find
              .descendant(
                of: find.byType(Dialog),
                matching: find.widgetWithText(FilledButton, 'Try again'),
              )
              .evaluate()
              .isNotEmpty,
      what: 'unanswered conflict without existing publication',
      timeout: const Duration(seconds: 5),
    );
    expect(
      server.appCalls.where((call) => call.method == 'POST'),
      hasLength(1),
    );
    expect(server.apps, isEmpty);
    expect(
      server.appCalls.any(
        (call) => call.method == 'GET' && call.path == '/api/tables/v1/apps',
      ),
      isTrue,
    );

    await tapDialogButton(tester, 'Try again');
    await settleOrFail(
      tester,
      done: () =>
          server.apps.isNotEmpty &&
          find.byType(Dialog).evaluate().isEmpty &&
          barOffers('Remove app'),
      what: 'published on same-key retry after conflict',
      timeout: const Duration(seconds: 5),
    );
    final posts = server.appCalls
        .where(
          (call) => call.method == 'POST' && call.path == '/api/tables/v1/apps',
        )
        .toList();
    expect(posts, hasLength(2));
    expect(posts.first.key, isNotNull);
    expect(posts.last.key, posts.first.key);
    expect(posts.last.body, posts.first.body);
    expect(server.apps, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  for (final status in [403, 404]) {
    testWidgets('hub_publish_${status}_denial_clears_grid_and_dialog', (
      tester,
    ) async {
      await _seedInventory(server);
      server.clearLog();

      await openHub(tester);
      await tester.tap(destination('Tables'));
      await settleOrFail(
        tester,
        done: () => find.text('Inventory').evaluate().isNotEmpty,
        what: 'Tables list',
      );
      await tapText(tester, 'Inventory');
      await settleOrFail(
        tester,
        done: () =>
            find.text('Drill').evaluate().isNotEmpty &&
            barOffers('Publish as app'),
        what: 'owner grid before denied publish',
      );

      server.failNextAppWriteStatus = status;
      await tapText(tester, 'Publish as app');
      final nameField = find
          .descendant(of: find.byType(Dialog), matching: find.byType(TextField))
          .first;
      await tester.enterText(nameField, 'Home Inventory');
      await tapDialogButton(tester, 'Publish');
      await settleOrFail(
        tester,
        done: () =>
            find.byType(StubeProblemView).evaluate().isNotEmpty &&
            find.byType(Dialog).evaluate().isEmpty,
        what: '$status publish denial clears grid and dialog',
        timeout: const Duration(seconds: 5),
      );
      expect(find.text('Drill'), findsNothing);
      expect(find.text('Saw'), findsNothing);
      expect(barOffers('Publish as app'), isFalse);
      expect(barOffers('Remove app'), isFalse);
      expect(barOffers('Share'), isFalse);
      expect(barOffers('Export'), isFalse);
      expect(find.text('New row'), findsNothing);
      expect(find.byType(TextField), findsNothing);
      expect(find.byType(Dialog), findsNothing);
      expect(find.byType(StubeProblemView), findsOneWidget);
      expect(
        server.appCalls.where((call) => call.method == 'POST'),
        hasLength(1),
      );
      expect(server.apps, isEmpty);
      expect(tester.takeException(), isNull);
    });

    testWidgets('hub_remove_${status}_denial_clears_grid_and_dialog', (
      tester,
    ) async {
      final seed = await _seedInventory(server);
      final app = await _publishApi(server, seed);
      server.clearLog();

      await openHub(tester);
      await tester.tap(destination('Tables'));
      await settleOrFail(
        tester,
        done: () => find.text('Inventory').evaluate().isNotEmpty,
        what: 'Tables list',
      );
      await tapText(tester, 'Inventory');
      await settleOrFail(
        tester,
        done: () =>
            find.text('Drill').evaluate().isNotEmpty && barOffers('Remove app'),
        what: 'owner grid before denied removal',
      );

      server.failNextAppWriteStatus = status;
      await tapText(tester, 'Remove app');
      await tapDialogButton(tester, 'Remove app');
      await settleOrFail(
        tester,
        done: () =>
            find.byType(StubeProblemView).evaluate().isNotEmpty &&
            find.byType(Dialog).evaluate().isEmpty,
        what: '$status removal denial clears grid and dialog',
        timeout: const Duration(seconds: 5),
      );
      expect(find.text('Drill'), findsNothing);
      expect(find.text('Saw'), findsNothing);
      expect(barOffers('Publish as app'), isFalse);
      expect(barOffers('Remove app'), isFalse);
      expect(barOffers('Share'), isFalse);
      expect(barOffers('Export'), isFalse);
      expect(find.text('New row'), findsNothing);
      expect(find.byType(TextField), findsNothing);
      expect(find.byType(Dialog), findsNothing);
      expect(find.byType(StubeProblemView), findsOneWidget);
      expect(
        server.appCalls.where((call) => call.method == 'DELETE'),
        hasLength(1),
      );
      expect(server.apps.keys, contains(_local(app.id)));
      expect(tester.takeException(), isNull);
    });
  }

  // Opt-in visual review captures of the real Hub household apps flow.
  // Run with HUB_APP_SHOTS=/tmp/apps-hub-shots and --plain-name opt_in_household_apps_shots.
  final shotsDir = Platform.environment['HUB_APP_SHOTS'];
  for (final mode in [
    (name: 'compact', size: const Size(390, 844)),
    (name: 'wide', size: const Size(1024, 768)),
  ]) {
    for (final evening in [false, true]) {
      final themeName = evening ? 'evening' : 'day';
      final prefix = '${mode.name}-$themeName';
      testWidgets('opt_in_household_apps_shots_$prefix', (tester) async {
        await tester.runAsync(() async {
          await loadBundledFont();
          await _loadMaterialIcons();
          await Directory(shotsDir!).create(recursive: true);
        });
        final seed = await _seedInventory(server);
        await _share(server, seed.tableId, TableGrantRole.editor);
        server.clearLog();
        await openHub(
          tester,
          size: mode.size,
          theme: evening ? StubeTheme.dark() : StubeTheme.light(),
          captureKey: _shotKey,
          now: () => DateTime(2026, 12, 30, 10),
        );
        await settleOrFail(
          tester,
          done: () => homeTile('tables').evaluate().isNotEmpty,
          what: 'owner Home tiles',
        );

        // Owner table with Publish as app before publishing.
        await tester.tap(destination('Tables'));
        await settleOrFail(
          tester,
          done: () => find.text('Inventory').evaluate().isNotEmpty,
          what: 'Tables list',
        );
        await tapText(tester, 'Inventory');
        await settleOrFail(
          tester,
          done: () =>
              find.text('Drill').evaluate().isNotEmpty &&
              barOffers('Publish as app'),
          what: 'owner table with Publish as app',
        );
        await settle(tester);
        await _saveShot(tester, shotsDir!, '$prefix-owner-table.png');

        // Publish dialog on the owner table.
        await tapText(tester, 'Publish as app');
        await settleOrFail(
          tester,
          done: () => find.byType(Dialog).evaluate().isNotEmpty,
          what: 'publish dialog',
        );
        await settle(tester);
        await _saveShot(tester, shotsDir, '$prefix-publish-dialog.png');

        // Close, then publish through the dialog for the Home and removal states.
        await tapText(tester, 'Cancel');
        await settleOrFail(
          tester,
          done: () => find.byType(Dialog).evaluate().isEmpty,
          what: 'closed publish dialog',
        );
        await tapText(tester, 'Publish as app');
        await settleOrFail(
          tester,
          done: () => find.byType(Dialog).evaluate().isNotEmpty,
          what: 'publish dialog again',
        );
        final nameField = find
            .descendant(
              of: find.byType(Dialog),
              matching: find.byType(TextField),
            )
            .first;
        await tester.enterText(nameField, 'Home Inventory');
        await tapDialogButton(tester, 'Publish');
        await settleOrFail(
          tester,
          done: () =>
              server.appCalls.any(
                (call) =>
                    call.method == 'POST' && call.path == '/api/tables/v1/apps',
              ) &&
              find.byType(Dialog).evaluate().isEmpty &&
              barOffers('Remove app'),
          what: 'published app',
        );
        final appId = server.appIdForTable(seed.tableId);

        // Native Hub Home with Tables and the published app.
        await tapHome(tester);
        await settleOrFail(
          tester,
          done: () =>
              homeTile('tables').evaluate().isNotEmpty &&
              homeTile(appId).evaluate().isNotEmpty,
          what: 'Home with Tables and published app',
        );
        await tester.pump(const Duration(milliseconds: 400));
        await _saveShot(tester, shotsDir, '$prefix-home.png');

        // Owner table opened from Home, then the remove confirmation.
        await openAppFromHome(tester, appId, what: 'owner');
        await settleOrFail(
          tester,
          done: () => barOffers('Remove app'),
          what: 'owner table with Remove app',
        );
        await tapText(tester, 'Remove app');
        await settleOrFail(
          tester,
          done: () => find.byType(Dialog).evaluate().isNotEmpty,
          what: 'remove confirmation',
        );
        await settle(tester);
        await _saveShot(tester, shotsDir, '$prefix-remove-confirmation.png');

        await tester.tap(
          find.descendant(
            of: find.byType(Dialog),
            matching: find.widgetWithText(TextButton, 'Cancel'),
          ),
        );
        await settleOrFail(
          tester,
          done: () => find.byType(Dialog).evaluate().isEmpty,
          what: 'closed remove confirmation',
        );
      }, skip: shotsDir == null);
    }
  }
}

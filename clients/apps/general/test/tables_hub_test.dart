// Household Tables G6 widget tests for clients/apps/general/test/, beside
// tables_fixture.dart. G6 hosts Tables natively in Hub (generalOAuthApp.modules,
// module routes `/` and `/table/<local UUID>`).
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Tristate;

import 'package:flutter/foundation.dart' show ValueListenable, ValueNotifier;
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_module_context.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/modules/tables.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart' hide TableRow;
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/tables.dart';
import 'package:stube_module/platform_save_dialog.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_module/stube_module.dart' show SaveDialog, StubeClient;
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
import 'support/chip_labels.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/page_bar.dart';
import 'tables_fixture.dart';

TablesApi _api(TablesServer server, {String account = subject}) => TablesApi(
  StubeClient(
    baseUrl: Uri.parse(home),
    httpClient: server,
    bearerToken: () => accessFor(homeId, account: account),
  ),
);

typedef _Seed = ({
  String tableId,
  String nameField,
  String priceField,
  String locationField,
  String drillId,
});

Future<_Seed> _seedInventory(TablesServer server) async {
  final api = _api(server);
  var table = await api.createTable(body: const TableTitle(title: 'Inventory'));
  final tableId = table.id;

  Future<TableField> field(String name, TableFieldKind kind) async {
    table = await api.addTableField(
      id: tableId,
      ifMatch: table.etag,
      body: NewTableField(kind: kind, name: name),
    );
    return table.fields.last;
  }

  final name = await field('Name', TableFieldKind.text);
  final price = await field('Price', TableFieldKind.decimal);
  final purchased = await field('Purchased', TableFieldKind.date);
  final location = await field('Location', TableFieldKind.text);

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
    nameField: name.id,
    priceField: price.id,
    locationField: location.id,
    drillId: drill.id,
  );
}

class _BlockedExportDialog implements SaveDialog {
  _BlockedExportDialog(this.cache);

  final Directory cache;
  int dialogs = 0;
  final scratches = <Directory>[];

  @override
  Future<Directory> createScratchDirectory() async {
    final dir = await cache.createTemp('stube-save-');
    scratches.add(dir);
    await Directory('${dir.path}${Platform.pathSeparator}Inventory.zip')
        .create();
    return dir;
  }

  @override
  Future<bool> save({required String sourcePath}) async {
    dialogs++;
    return true;
  }
}

class _ThrowingScratchDialog implements SaveDialog {
  @override
  Future<Directory> createScratchDirectory() async =>
      throw StateError('scratch unavailable');

  @override
  Future<bool> save({required String sourcePath}) async => false;
}

Future<HubNativeContext> _moduleContext(
  TablesServer server, {
  String path = '/',
}) async {
  final client = StubeClient(
    baseUrl: Uri.parse(home),
    httpClient: server,
    bearerToken: () => accessFor(homeId),
  );
  return HubNativeContext(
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
    api: client,
    resolve: (_) async => const [],
    showToast: (_, _) {},
    progressSink: null,
    theme: const host.ThemeState(
      scheme: host.ThemeScheme.light,
      contrast: host.ThemeContrast.normal,
      reducedMotion: false,
    ),
  );
}

Widget _directTablesHost({
  required HubNativeContext ctx,
  required SaveDialog? picker,
  required ValueListenable<bool> visible,
}) => MaterialApp(
  theme: StubeTheme.light(),
  home: StubeLanguageScope(
    language: StubeLanguage.english,
    chosen: StubeLanguage.english,
    child: StubeTranslated(
      child: Scaffold(
        body: ValueListenableBuilder<bool>(
          valueListenable: visible,
          builder: (context, shown, _) => shown
              ? Builder(
                  builder: (context) =>
                      TablesModule(saveDialog: picker).build(context, ctx),
                )
              : const SizedBox.shrink(),
        ),
      ),
    ),
  ),
);

Iterable<Directory> _scratches(Directory root) => root.existsSync()
    ? root.listSync().whereType<Directory>().where(
        (entry) => entry.path
            .split(Platform.pathSeparator)
            .last
            .startsWith('stube-save-'),
      )
    : const [];

void main() {
  const old = 'Couldn’t refresh. This may be out of date.';
  late Phone phone;
  late ServerRegistry registry;
  late HouseholdServer households;
  late TablesServer server;
  late AccountSessions sessions;
  late AccountSession session;
  final offers = <Uri?>[];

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
    final tablesSurface = tablesModule['surface']! as Map<String, Object?>;
    tablesSurface['routes'] = [
      '/tables',
      '/tables/app/{id}',
      '/tables/table/{id}',
    ];
    tablesSurface['dynamic_apps'] = true;
    households.modules[homeId] = [tablesModule];
    // The G5 manifest entry: nav Tables/grid and module-qualified routes.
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
    server = TablesServer(households);
    final signed = await signInTo(
      phone,
      server,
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
    SaveDialog? picker,
    VoidCallback? onSignInAgain,
    Size size = const Size(390, 844),
    StubeLanguage language = StubeLanguage.english,
    ValueListenable<StubeLanguage>? languageListenable,
    bool dark = false,
    IncomingLinks? links,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: dark ? StubeTheme.dark() : StubeTheme.light(),
        builder: (context, child) {
          Widget inLanguage(StubeLanguage choice) => StubeLanguageScope(
            language: choice,
            chosen: choice,
            child: child!,
          );
          final choice = languageListenable;
          return choice == null
              ? inLanguage(language)
              : ValueListenableBuilder<StubeLanguage>(
                  valueListenable: choice,
                  builder: (_, value, _) => inLanguage(value),
                );
        },
        home: ModuleShell(
          session: asSession ?? session,
          sessions: usingSessions ?? sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubModulesFor(registry, saveDialog: picker),
          openInBrowser: (_) => fail('browser handoff'),
          offerPage: (page) async => offers.add(page),
          incomingLinks: links,
          onSignInAgain: onSignInAgain ?? () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeScaffold).evaluate().isNotEmpty,
      what: 'signed-in Hub shell',
    );
    expect(generalOAuthApp.modules, contains('tables'));
    expect(households.modulesRequests(), greaterThan(0));
  }

  Future<void> tapShown(WidgetTester tester, Finder target) async {
    // A focused field scrolls itself into view. Taps do not land while that
    // runs, so let it end before scrolling to the target.
    for (var frame = 0; frame < 4; frame++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    await tester.ensureVisible(target);
    await tester.pump();
    await tester.tap(target);
    await settle(tester);
  }

  Future<void> tapText(
    WidgetTester tester,
    String text, {
    bool last = false,
  }) async {
    await showBarAction(tester, text);
    final finder = find.text(text);
    expect(finder, findsWidgets, reason: 'missing text: $text');
    await tapShown(tester, last ? finder.last : finder.first);
  }

  Future<void> openTables(
    WidgetTester tester, {
    String navLabel = 'Tables',
  }) async {
    final bar = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text(navLabel),
    );
    final nav = bar.evaluate().isNotEmpty
        ? bar
        : find.descendant(
            of: find.byType(NavigationRail),
            matching: find.text(navLabel),
          );
    expect(nav, findsOneWidget);
    await tester.tap(nav);
    await settle(tester);
  }

  Future<void> openGrid(
    WidgetTester tester,
    _Seed seed, {
    String navLabel = 'Tables',
  }) async {
    await openTables(tester, navLabel: navLabel);
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables discovery list',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'Inventory grid',
    );
    // The native module opens `/table/<local UUID>` over the session bearer;
    // REST paths never carry a global ID.
    expect(server.tableReads.where((r) => r.id == seed.tableId), isNotEmpty);
    expect(server.tableReads.last.account, isNotNull);
    expect(
      server.calls.every((c) => !c.path.contains('stube:tables:table:')),
      isTrue,
    );
    expect(server.unauthorized, isEmpty);
  }

  Future<void> openSharePanel(WidgetTester tester) async {
    await tapText(tester, 'Share');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sam Reed').evaluate().isNotEmpty &&
          server.calls.any(
            (c) => c.method == 'GET' && c.path.endsWith('/members'),
          ),
      what: 'share panel',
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

  Future<void> saveRow(WidgetTester tester) async {
    await tapText(tester, 'Save', last: true);
    await settle(tester);
  }

  Future<void> backgroundAndBack(WidgetTester tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester);
  }

  Future<HubNativeContext> openDirectTables(
    WidgetTester tester, {
    SaveDialog? picker,
    ValueNotifier<bool>? visible,
  }) async {
    final show = visible ?? ValueNotifier<bool>(true);
    if (visible == null) addTearDown(show.dispose);
    final ctx = await _moduleContext(server);
    await tester.pumpWidget(
      _directTablesHost(ctx: ctx, picker: picker, visible: show),
    );
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'direct Tables discovery',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'direct Tables grid',
    );
    return ctx;
  }

  Future<HubNativeContext> openDirectTableDeepLink(
    WidgetTester tester,
    String tableId,
  ) async {
    final ctx = await _moduleContext(server, path: '/table/$tableId');
    final show = ValueNotifier<bool>(true);
    addTearDown(show.dispose);
    await tester.pumpWidget(
      _directTablesHost(ctx: ctx, picker: null, visible: show),
    );
    return ctx;
  }

  testWidgets('a_session_older_than_tables_is_asked_to_sign_in_again', (
    tester,
  ) async {
    households.extraManifestModules.last['authorized'] = false;
    final older = (await tester.runAsync(() => signInTo(phone, server)))!;
    var signInAgain = 0;
    await openHub(
      tester,
      usingSessions: older.sessions,
      asSession: older.session,
      onSignInAgain: () => signInAgain++,
    );
    await openTables(tester);

    expect(find.text('No access to Tables'), findsNothing);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in again'));
    await tester.pump();
    expect(signInAgain, 1);
  });

  testWidgets('a_person_without_access_is_not_asked_to_sign_in_again', (
    tester,
  ) async {
    households.extraManifestModules.last['authorized'] = false;
    await openHub(tester);
    await openTables(tester);

    expect(find.text('No access to Tables'), findsOneWidget);
    expect(find.text('Sign in again'), findsNothing);
  });

  testWidgets('tables_offers_the_open_table', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    final page = offers.last!;
    expect(page.path, '/app/tables/table/${seed.tableId}');
    await tester.tap(find.byTooltip('All tables'));
    await tester.pumpAndSettle();
    expect(offers.last!.path, '/app/tables');
  });

  testWidgets('a_malformed_app_page_offers_only_tables', (tester) async {
    final links = IncomingLinks();
    addTearDown(links.dispose);
    final page = '${session.server.origin.origin}/app/tables/app/not-an-id';
    links.offer('dev.stube.general:/open?url=${Uri.encodeComponent(page)}');
    await openHub(tester, links: links);
    await settle(tester, done: () => offers.isNotEmpty);
    await settle(tester);
    expect(tester.takeException(), isNull);
    expect(offers.last!.path, '/app/tables');
  });

  testWidgets('the_list_and_a_row_have_a_readable_width_and_a_table_has_all', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester, size: const Size(1300, 850));
    await openTables(tester);
    await settle(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
    );
    final page = tester.getRect(find.byType(ListView).hitTestable());
    expect(page.width, greaterThan(1100));
    void readable(Finder what) {
      final place = tester.getRect(what);
      // The form of a row stands on a card of its own.
      expect(place.width, inInclusiveRange(680, 720));
      expect(place.center.dx, moreOrLessEquals(page.center.dx, epsilon: 1));
    }

    readable(find.byKey(ValueKey('table-${seed.tableId}')));

    await openGrid(tester, seed);
    final button = tester.getRect(find.widgetWithText(FilledButton, 'New row'));
    expect(button.left, lessThan(page.left + 40));

    await openRowEditor(tester, 'Drill');
    readable(field('Price'));
  });

  testWidgets('hub_inventory_compact_and_wide', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    // Row editor labels follow the table's column names.
    for (final label in ['Name', 'Price', 'Purchased', 'Location']) {
      expect(field(label), findsOneWidget, reason: label);
    }
    await tester.enterText(field('Price'), '13.00');
    await saveRow(tester);

    final saved = await _api(server)
        .getTableRow(id: seed.tableId, row: seed.drillId);
    expect((saved.cells[seed.priceField]! as TableCellDecimal).value, '13.00');
    final patch = server.calls.singleWhere((c) => c.method == 'PATCH');
    expect(
      patch.path,
      '/api/tables/v1/tables/${seed.tableId}/rows/${seed.drillId}',
    );
    expect(patch.account, subject);
    expect(patch.key, isNotNull);
    expect(patch.match, '"1"');

    // Wide keeps the same grid mounted and shows every column.
    tester.view.physicalSize = const Size(1024, 768);
    await tester.pump();
    await settle(tester);
    expect(find.byType(NavigationRail), findsOneWidget);
    final gridScroll = find.byKey(const ValueKey('tables-wide-scroll'));
    expect(gridScroll, findsOneWidget);
    expect(
      tester.widget<SingleChildScrollView>(gridScroll).scrollDirection,
      Axis.horizontal,
    );
    final scrollWidth = tester.getSize(gridScroll).width;
    expect(scrollWidth, greaterThan(700));
    expect(
      tester.getSize(find.byType(DataTable)).width,
      greaterThanOrEqualTo(scrollWidth - 0.5),
      reason: 'wide grid should use the available width',
    );
    const columns = ['Drill', 'Saw', 'Name', 'Price', 'Purchased', 'Location'];
    for (final title in columns) {
      expect(find.text(title), findsWidgets, reason: title);
    }
    expect(tester.takeException(), isNull);

    // Filter/Sort controls apply G2 query params, not client-side.
    await tapText(tester, 'Filter');
    await tapText(tester, 'Location');
    await tester.enterText(find.byType(TextField).last, 'Garage');
    await tapText(tester, 'Apply');
    await tapText(tester, 'Sort');
    await tapText(tester, 'Price');
    await tapText(tester, 'Descending');
    await tapText(tester, 'Apply');
    await settleOrFail(
      tester,
      done: () => find.text('Saw').evaluate().isEmpty,
      what: 'filtered rows',
    );
    final query = server.queries.last.queryParameters;
    expect(query, containsPair('filter_field', seed.locationField));
    expect(query, containsPair('filter_kind', 'text'));
    expect(query, containsPair('filter_value', 'Garage'));
    expect(query, containsPair('sort_field', seed.priceField));
    expect(query, containsPair('descending', 'true'));
    expect(find.text('Drill'), findsOneWidget);
  });

  for (final size in const [Size(390, 844), Size(320, 640)]) {
    testWidgets('hub_column_save_can_be_scrolled_to_above_the_keyboard $size', (
      tester,
    ) async {
      final seed = await _seedInventory(server);
      await openHub(tester, size: size);
      await openGrid(tester, seed);
      await tapText(tester, 'Columns');
      final rename = find.bySemanticsLabel('Rename Name');
      await tester.ensureVisible(rename);
      await tester.tap(rename);
      await settle(tester);
      tester.view.viewInsets = const FakeViewPadding(bottom: 336);
      await tester.enterText(field('Column name'), 'Item');
      await tester.pump(const Duration(milliseconds: 300));

      final save = find.widgetWithText(FilledButton, 'Save').hitTestable();
      for (var i = 0; i < 20 && save.evaluate().isEmpty; i++) {
        await tester.drag(find.byType(ListView).last, const Offset(0, -60));
        await tester.pump(const Duration(milliseconds: 300));
      }
      expect(save, findsOneWidget);
      expect(tester.getRect(save).bottom, lessThanOrEqualTo(size.height - 336));
    });
  }

  testWidgets('hub_columns_disclosure_keeps_schema_out_of_the_grid', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    // Compact rows lead with the first value and do not repeat it as a field.
    expect(find.textContaining('Name: Drill'), findsNothing);
    expect(
      find.text('Price: 12.30 · Purchased: 2026-12-20 · Location: Garage'),
      findsOneWidget,
    );

    // Populated schema settings stay out of the way until Columns is opened.
    expect(find.text('Columns'), findsOneWidget);
    expect(find.text('Add column'), findsNothing);
    expect(find.text('Rename table'), findsNothing);
    expect(find.bySemanticsLabel('Rename Name'), findsNothing);
    await tapText(tester, 'Columns');

    expect(find.text('Add column'), findsOneWidget);
    expect(find.text('Rename table'), findsOneWidget);
    final renameName = find.bySemanticsLabel('Rename Name');
    expect(renameName, findsOneWidget);
    await tester.ensureVisible(renameName);
    await tester.tap(renameName);
    await settle(tester);
    expect(find.text('Rename column'), findsOneWidget);

    await tester.enterText(field('Column name'), 'Item');
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => server.calls.any(
        (c) =>
            c.method == 'PATCH' && c.path.endsWith('/fields/${seed.nameField}'),
      ),
      what: 'renamed populated column',
    );
    final patch = server.calls.lastWhere(
      (c) =>
          c.method == 'PATCH' && c.path.endsWith('/fields/${seed.nameField}'),
    );
    expect(patch.key, isNotNull);
    expect(patch.match, isNotNull);
    final updated = await _api(server).getTable(id: seed.tableId);
    expect(
      updated.fields.firstWhere((f) => f.id == seed.nameField).name,
      'Item',
    );
    expect(find.text('Item'), findsWidgets);
    expect(find.bySemanticsLabel('Rename Item'), findsOneWidget);

    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);
    await tapText(tester, 'Columns');
    expect(find.text('Add column'), findsNothing);
    expect(find.text('Rename table'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_empty_schema_offers_add_column_directly', (tester) async {
    await _api(server).createTable(body: const TableTitle(title: 'Empty'));
    server.clearLog();
    await openHub(tester);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Empty').evaluate().isNotEmpty,
      what: 'Empty discovery',
    );
    await tapText(tester, 'Empty');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'empty schema grid',
    );
    expect(find.text('Columns'), findsNothing);
    expect(find.text('Add column'), findsOneWidget);
    expect(find.text('Rename table'), findsOneWidget);
    expect(find.text('Add columns before entering rows.'), findsOneWidget);

    await tapText(tester, 'Add column');
    expect(find.text('Column name'), findsOneWidget);
    await tester.enterText(field('Column name'), 'Thing');
    await tapText(tester, 'Add', last: true);
    await settleOrFail(
      tester,
      done: () => find.text('Columns').evaluate().isNotEmpty,
      what: 'populated table after first column',
    );
    expect(find.text('Add column'), findsNothing);
    expect(find.text('Rename table'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_conflict_keeps_input', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Cordless drill');

    // Another client edits the row through the generated G2 client.
    await _api(server).editTableRow(
      id: seed.tableId,
      row: seed.drillId,
      ifMatch: '"1"',
      body: TablePatch(
        cells: {seed.nameField: const TableCellText(value: 'Hammer')},
      ),
    );
    final beforeSave = server.calls.length;
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.calls.skip(beforeSave).any((c) => c.method == 'PATCH') &&
          find.textContaining('changed').evaluate().isNotEmpty,
      what: 'stale save conflict',
    );

    final stale = server.calls
        .skip(beforeSave)
        .singleWhere((c) => c.method == 'PATCH');
    expect(stale.match, '"1"');
    expect(stale.key, isNotNull);
    expect(find.widgetWithText(TextField, 'Cordless drill'), findsOneWidget);
    final serverRow = await _api(server)
        .getTableRow(id: seed.tableId, row: seed.drillId);
    expect((serverRow.cells[seed.nameField]! as TableCellText).value, 'Hammer');

    // Conflict copy offers Reload latest instead of overwriting.
    await tapText(tester, 'Reload latest');
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(TextField, 'Hammer').evaluate().isNotEmpty,
      what: 'reloaded row',
    );
  });

  testWidgets('hub_share_export_and_clear_revoked_grid', (tester) async {
    final seed = await _seedInventory(server);
    final saved = <({String name, List<int> bytes})>[];
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (params) async {
        final source = params.sourceFilePath!;
        saved.add((
          name: source.split(Platform.pathSeparator).last,
          bytes: File(source).readAsBytesSync(),
        ));
        return 'saved';
      },
    );
    await openHub(tester, picker: picker);
    await openGrid(tester, seed);

    await openSharePanel(tester);
    await tapText(tester, 'Sam Reed');
    await tapText(tester, 'Editor');
    await tapText(tester, 'Share', last: true);
    await settleOrFail(
      tester,
      done: () => server.memberWrites.isNotEmpty,
      what: 'member grant',
    );
    final grant = server.memberWrites.single;
    expect(grant.account, TablesServer.memberAccount);
    expect(grant.body, {'role': 'editor'});
    final put = server.calls.lastWhere((c) => c.method == 'PUT');
    expect(put.key, isNotNull);
    expect(put.match, isNotNull);

    // Export reads the generated readTable stream and saves through SaveDialog.
    await tapText(tester, 'Export');
    expect(
      find.textContaining(RegExp('revok', caseSensitive: false)),
      findsOneWidget,
      reason: 'explain that saved copies remain outside revocation',
    );
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => saved.isNotEmpty,
      what: 'saved export',
    );
    expect(server.exportReads, [seed.tableId]);
    expect(saved.single.bytes, NativeServer.zip);
    expect(saved.single.name, endsWith('.zip'));
    expect(
      server.calls.lastWhere((c) => c.path.endsWith('/export')).account,
      subject,
    );
    final copy = await (await _api(server).readTable(id: seed.tableId))
        .toList();
    expect(copy.expand((chunk) => chunk).toList(), NativeServer.zip);

    // A second session is the editor whose open grid the owner revokes.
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
    await openGrid(tester, seed);
    expect(barOffers('Share'), isFalse, reason: 'grants are owner-only');
    expect(server.tableReads.last.account, TablesServer.memberAccount);
    expect(server.unauthorized, isEmpty);

    server.revokeOnServer(seed.tableId, TablesServer.memberAccount);
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isEmpty,
      what: 'cleared revoked grid',
    );
    expect(find.text('Saw'), findsNothing);
    expect(server.unauthorized, isEmpty);
  });

  ChoiceChip roleChip(WidgetTester tester, String role) =>
      tester.widget<ChoiceChip>(find.widgetWithText(ChoiceChip, role).first);

  IconButton removeSam(WidgetTester tester) => tester.widget<IconButton>(
    find.byWidgetPredicate(
      (w) => w is IconButton && (w.tooltip?.contains('Sam Reed') ?? false),
    ),
  );

  testWidgets('hub_share_refresh_failure_recovers_without_regrant', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openSharePanel(tester);

    final revision = server.revisionOf(seed.tableId);
    await tapText(tester, 'Sam Reed');
    await tapText(tester, 'Editor');
    // The grant PUT succeeds and persists; the following membership GET fails.
    server.failMemberReadAfterGrant = true;
    await tapText(tester, 'Share', last: true);

    await settleOrFail(
      tester,
      done: () =>
          server.failedMemberReads == 1 && find.text(old).evaluate().isNotEmpty,
      what: 'unconfirmed membership after failed refresh',
    );
    expect(server.memberWrites.single.account, TablesServer.memberAccount);
    expect(server.memberWrites.single.body, {'role': 'editor'});
    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), 'editor');
    expect(server.revisionOf(seed.tableId), revision + 1);
    final put = server.calls.singleWhere((c) => c.method == 'PUT');
    expect(put.key, isNotNull);
    expect(put.match, '"$revision"');

    // Unread membership is not rendered as private.
    expect(
      find.textContaining(
        RegExp(
          r'only you can see|no one else|not shared|no access|'
          r'private to you|private table|this table is private',
          caseSensitive: false,
        ),
      ),
      findsNothing,
    );
    // The confirmed grant shows, with changes off.
    expect(find.text('Sam Reed'), findsOneWidget);
    expect(roleChip(tester, 'Editor').selected, isTrue);
    expect(roleChip(tester, 'Editor').onSelected, isNull);
    expect(find.text('Retry'), findsOneWidget);

    final memberPath = '/api/tables/v1/tables/${seed.tableId}/members';
    final beforeCalls = server.calls.length;
    final beforeWrites = server.memberWrites.length;
    await tapText(tester, 'Retry');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sam Reed').evaluate().isNotEmpty &&
          find.text('Editor').evaluate().isNotEmpty &&
          find.text('Retry').evaluate().isEmpty,
      what: 'confirmed membership after reload',
    );

    final retry = server.calls.skip(beforeCalls).toList();
    expect(retry, isNotEmpty);
    expect(
      retry.every((c) => c.method == 'GET'),
      isTrue,
      reason: 'reload is read-only',
    );
    expect(retry.where((c) => c.path == memberPath), isNotEmpty);
    expect(server.memberWrites, hasLength(beforeWrites));
    expect(server.revisionOf(seed.tableId), revision + 1);
    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), 'editor');

    final members = await _api(server).listTableMembers(id: seed.tableId);
    expect(members.items.single.accountId, TablesServer.memberAccount);
    expect(members.items.single.role, TableGrantRole.editor);
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  /// Opens sharing for a table that Sam can edit.
  Future<_Seed> openSharedPanel(WidgetTester tester) async {
    final seed = await _seedInventory(server);
    server.setGrantOnServer(seed.tableId, TablesServer.memberAccount, 'editor');
    await openHub(tester);
    await openGrid(tester, seed);
    await openSharePanel(tester);
    return seed;
  }

  for (final status in [503, 401]) {
    testWidgets('hub_share_list_stays_when_reading_it_answers_$status', (
      tester,
    ) async {
      await openSharedPanel(tester);

      server.memberReadStatus = status;
      await tapText(tester, 'Reader');
      await settleOrFail(
        tester,
        done: () => find.text(old).evaluate().isNotEmpty,
        what: 'the stale notice',
      );

      expect(find.text('Sam Reed'), findsOneWidget);
      expect(find.text('Only you can see this table.'), findsNothing);
      expect(roleChip(tester, 'Reader').selected, isTrue);
      expect(roleChip(tester, 'Editor').onSelected, isNull);
      expect(removeSam(tester).onPressed, isNull);

      server.memberReadStatus = null;
      await tapText(tester, 'Retry', last: true);
      await settleOrFail(
        tester,
        done: () => find.text(old).evaluate().isEmpty,
        what: 'the list read again',
      );
      expect(roleChip(tester, 'Editor').onSelected, isNotNull);
      expect(removeSam(tester).onPressed, isNotNull);
    });
  }

  testWidgets('hub_share_drops_a_removed_person_when_reading_again_fails', (
    tester,
  ) async {
    final seed = await openSharedPanel(tester);

    server.memberReadStatus = 503;
    await tester.tap(
      find.byWidgetPredicate(
        (w) => w is IconButton && (w.tooltip?.contains('Sam Reed') ?? false),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isNotEmpty,
      what: 'the stale notice',
    );

    expect(server.grantOf(seed.tableId, TablesServer.memberAccount), isNull);
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(find.text('Sam Reed'), findsNothing);
    expect(find.text('Only you can see this table.'), findsNothing);
  });

  testWidgets('hub_share_keeps_the_list_after_a_change_without_an_answer', (
    tester,
  ) async {
    await openSharedPanel(tester);

    server.memberWriteStatus = 503;
    server.calls.clear();
    await tapText(tester, 'Reader');
    await settleOrFail(
      tester,
      done: () => find.text('unavailable').evaluate().isNotEmpty,
      what: 'the refused change',
    );

    expect(server.calls.where((c) => c.method == 'PUT'), hasLength(1));
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(find.text('Sam Reed'), findsOneWidget);
    expect(roleChip(tester, 'Editor').selected, isTrue);
    expect(roleChip(tester, 'Reader').selected, isFalse);
  });

  testWidgets('hub_share_keeps_the_pick_while_sharing_is_off', (tester) async {
    households.roster.add(
      rosterMember(
        'stube:core:account:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6',
        'jo',
        'Jo Park',
        'member',
      ),
    );
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openSharePanel(tester);
    expect(find.widgetWithText(ChoiceChip, 'Jo Park'), findsOneWidget);
    await tapText(tester, 'Sam Reed');

    server.memberReadStatus = 503;
    final current = await _api(server).getTable(id: seed.tableId);
    await _api(server).renameTable(
      id: seed.tableId,
      ifMatch: current.etag,
      body: const TableTitle(title: 'Tools'),
    );
    await tapText(tester, 'Share', last: true);
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isNotEmpty,
      what: 'the stale notice',
    );

    final chip = tester.widget<ChoiceChip>(
      find.widgetWithText(ChoiceChip, 'Sam Reed'),
    );
    expect(chip.selected, isTrue);
    expect(chip.onSelected, isNull);
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Share'))
          .onPressed,
      isNull,
    );
    expect(find.widgetWithText(ChoiceChip, 'Jo Park'), findsNothing);

    server.memberReadStatus = null;
    await tapText(tester, 'Retry', last: true);
    await settleOrFail(
      tester,
      done: () => find.text('Jo Park').evaluate().isNotEmpty,
      what: 'every candidate again',
    );
    final again = tester.widget<ChoiceChip>(
      find.widgetWithText(ChoiceChip, 'Sam Reed'),
    );
    expect(again.selected, isTrue);
    expect(again.onSelected, isNotNull);
  });

  for (final (name, status, ended) in [
    ('403', 403, false),
    ('404', 404, false),
    ('an_ended_sign_in', 401, true),
  ]) {
    testWidgets('hub_share_goes_on_$name', (tester) async {
      await openSharedPanel(tester);

      expect(find.byType(AlertDialog), findsOneWidget);
      server
        ..memberReadStatus = status
        ..revoked = ended;
      await tapText(tester, 'Reader');
      await settleOrFail(
        tester,
        done: () => find.byType(AlertDialog).evaluate().isEmpty,
        what: 'the closed share dialog',
      );
      expect(find.text('Sam Reed'), findsNothing);
    });
  }

  testWidgets('hub_export_stream_failure_cleans_scratch_and_retries', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final saved = <({String name, List<int> bytes})>[];
    var dialogs = 0;
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (params) async {
        dialogs++;
        final source = params.sourceFilePath!;
        saved.add((
          name: source.split(Platform.pathSeparator).last,
          bytes: File(source).readAsBytesSync(),
        ));
        return 'saved';
      },
    );
    await openHub(tester, picker: picker);
    await openGrid(tester, seed);
    server.failExportAfterBytes = true;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    final failed = RegExp(r'could not (save|export)', caseSensitive: false);
    await settleOrFail(
      tester,
      done: () => find.textContaining(failed).evaluate().isNotEmpty,
      what: 'interrupted export failure',
    );
    expect(dialogs, 0);
    expect(saved, isEmpty);
    expect(find.textContaining(failed), findsOneWidget);
    Iterable<Directory> scratches() =>
        phone.root.listSync().whereType<Directory>().where(
          (entry) => entry.path
              .split(Platform.pathSeparator)
              .last
              .startsWith('stube-save-'),
        );
    expect(scratches(), isEmpty, reason: 'partial scratch must be deleted');
    expect(server.exportReads, [seed.tableId]);

    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => saved.isNotEmpty,
      what: 'retried export',
    );
    expect(dialogs, 1);
    expect(saved.single.bytes, NativeServer.zip);
    expect(saved.single.name, endsWith('.zip'));
    expect(server.exportReads, [seed.tableId, seed.tableId]);
    expect(scratches(), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_boolean_editor_keeps_blank_true_and_false', (tester) async {
    final api = _api(server);
    var table = await api.createTable(
      body: const TableTitle(title: 'Supplies'),
    );
    table = await api.addTableField(
      id: table.id,
      ifMatch: table.etag,
      body: const NewTableField(kind: TableFieldKind.text, name: 'Item'),
    );
    final item = table.fields.last;
    table = await api.addTableField(
      id: table.id,
      ifMatch: table.etag,
      body: const NewTableField(kind: TableFieldKind.boolean, name: 'Packed'),
    );
    final packed = table.fields.last;
    server.clearLog();
    await openHub(tester);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Supplies').evaluate().isNotEmpty,
      what: 'Supplies discovery',
    );
    await tapText(tester, 'Supplies');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'empty Supplies grid',
    );

    int patches() => server.calls.where((c) => c.method == 'PATCH').length;
    Future<TableRow> fetch(String rowId) =>
        api.getTableRow(id: table.id, row: rowId);
    Future<List<TableRow>> rows() async =>
        (await api.listTableRows(id: table.id)).items;

    await tapText(tester, 'New row');
    await tester.enterText(field('Item'), 'Tape');
    await tapText(tester, 'Yes');
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () => find.text('Tape').evaluate().isNotEmpty,
      what: 'created true row',
    );
    final created = await rows();
    expect(created, hasLength(1));
    expect(
      (created.single.cells[packed.id]! as TableCellBoolean).value,
      isTrue,
    );

    final firstPatch = patches();
    await openRowEditor(tester, 'Tape');
    await tapText(tester, 'No');
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () => patches() > firstPatch,
      what: 'saved false row',
    );
    final edited = await fetch(created.single.id);
    expect(edited.cells[packed.id], isA<TableCellBoolean>());
    expect((edited.cells[packed.id]! as TableCellBoolean).value, isFalse);

    final secondPatch = patches();
    await openRowEditor(tester, 'Tape');
    await tapText(tester, 'Blank');
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () => patches() > secondPatch,
      what: 'cleared boolean',
    );
    final cleared = await fetch(created.single.id);
    expect(cleared.cells.containsKey(packed.id), isFalse);

    await tapText(tester, 'New row');
    await tester.enterText(field('Item'), 'Box');
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () => find.text('Box').evaluate().isNotEmpty,
      what: 'created blank row',
    );
    final withBox = await rows();
    final box = withBox.singleWhere(
      (row) => (row.cells[item.id] as TableCellText?)?.value == 'Box',
    );
    expect(box.cells.containsKey(packed.id), isFalse);

    final thirdPatch = patches();
    await openRowEditor(tester, 'Box');
    await tapText(tester, 'No');
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () => patches() > thirdPatch,
      what: 'saved blank to false',
    );
    final boxEdited = await fetch(box.id);
    expect(boxEdited.cells[packed.id], isA<TableCellBoolean>());
    expect((boxEdited.cells[packed.id]! as TableCellBoolean).value, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_editor_downgrade_drops_draft_and_late_save', (tester) async {
    final seed = await _seedInventory(server);
    final revision = server.revisionOf(seed.tableId);
    await _api(server).shareTable(
      id: seed.tableId,
      account: TablesServer.memberAccount,
      ifMatch: '"$revision"',
      body: const TableGrant(role: TableGrantRole.editor),
    );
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
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Cordless drill');

    final hold = Completer<void>();
    server.holdRowPatch = hold;
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => server.calls.any((c) => c.method == 'PATCH'),
      what: 'held save request',
    );

    server.setGrantOnServer(seed.tableId, TablesServer.memberAccount, 'reader');
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          find.text('Row details').evaluate().isEmpty &&
          find.text('Drill').evaluate().isNotEmpty &&
          find.text('New row').evaluate().isEmpty,
      what: 'reader after downgrade',
    );
    expect(find.widgetWithText(TextField, 'Cordless drill'), findsNothing);
    expect(find.text('Rename table'), findsNothing);
    expect(find.text('Columns'), findsNothing);
    expect(barOffers('Share'), isFalse);

    hold.complete();
    await settleOrFail(
      tester,
      done: () => server.rowPatches == 1,
      what: 'late save reply',
    );
    expect(find.text('Cordless drill'), findsNothing);
    expect(find.text('Drill'), findsOneWidget);
    expect(find.text('Row details'), findsNothing);

    await openRowEditor(tester, 'Drill');
    expect(
      find.text('You can see this row, but not change it.'),
      findsOneWidget,
    );
    expect(find.text('Save'), findsNothing);
    expect(find.text('Delete row'), findsNothing);
    expect(find.text('Close'), findsOneWidget);
    expect(tester.widget<TextField>(field('Name')).enabled, isFalse);
    expect(find.widgetWithText(TextField, 'Cordless drill'), findsOneWidget);
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });
  testWidgets('hub_tables_screen_and_semantics_follow_language', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.german);
    addTearDown(language.dispose);
    final semantics = tester.ensureSemantics();
    await openHub(
      tester,
      languageListenable: language,
      size: const Size(390, 1200),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    expectGerman(tester);
    expect(barOffers('Neu laden'), isTrue);
    expect(find.text('Neue Zeile'), findsOneWidget);
    expect(find.text('Spalten'), findsOneWidget);
    expect(find.bySemanticsLabel('Name umbenennen'), findsNothing);
    expect(
      tester
          .getSemantics(find.text('Spalten'))
          .getSemanticsData()
          .flagsCollection
          .isExpanded,
      Tristate.isFalse,
    );
    await tapText(tester, 'Spalten');
    expect(
      tester
          .getSemantics(find.text('Spalten'))
          .getSemanticsData()
          .flagsCollection
          .isExpanded,
      Tristate.isTrue,
    );
    expect(find.bySemanticsLabel('Name umbenennen'), findsOneWidget);
    expect(find.bySemanticsLabel('Rename Name'), findsNothing);
    expect(
      tester
          .getSemantics(find.text('Drill'))
          .getSemanticsData()
          .locale
          ?.languageCode,
      'de',
    );

    language.value = StubeLanguage.english;
    await tester.pumpAndSettle();
    expect(barOffers('Refresh'), isTrue);
    expect(barOffers('Neu laden'), isFalse);
    expect(find.text('Columns'), findsOneWidget);
    expect(find.bySemanticsLabel('Rename Name'), findsOneWidget);
    expect(find.bySemanticsLabel('Name umbenennen'), findsNothing);
    expect(
      tester
          .getSemantics(find.text('Drill'))
          .getSemanticsData()
          .locale
          ?.languageCode,
      'en',
    );
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  for (final (name, dark, size) in [
    ('day_compact', false, const Size(390, 844)),
    ('evening_compact', true, const Size(390, 844)),
    ('day_wide', false, const Size(1024, 768)),
    ('evening_wide', true, const Size(1024, 768)),
  ]) {
    testWidgets('hub_tables_grid_is_accessible_$name', (tester) async {
      final seed = await _seedInventory(server);
      final semantics = tester.ensureSemantics();
      await openHub(tester, dark: dark, size: size);
      await openGrid(tester, seed);
      expect(find.text('Drill'), findsOneWidget);
      expect(find.text('Saw'), findsOneWidget);
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      await expectLater(tester, meetsGuideline(textContrastGuideline));
      expect(tester.takeException(), isNull);
      semantics.dispose();
    });
  }

  testWidgets('hub_export_cancel_cleans_scratch_and_retries', (tester) async {
    final seed = await _seedInventory(server);
    final saved = <({String name, List<int> bytes})>[];
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (params) async {
        final source = params.sourceFilePath!;
        saved.add((
          name: source.split(Platform.pathSeparator).last,
          bytes: File(source).readAsBytesSync(),
        ));
        return 'saved';
      },
    );
    Iterable<Directory> scratches() =>
        phone.root.listSync().whereType<Directory>().where(
          (entry) => entry.path
              .split(Platform.pathSeparator)
              .last
              .startsWith('stube-save-'),
        );
    await openHub(tester, picker: picker);
    await openGrid(tester, seed);
    server.holdExport = true;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => server.exportListened,
      what: 'held export stream',
    );
    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () => server.exportCancelled && scratches().isEmpty,
      what: 'export cancellation cleanup',
    );
    expect(saved, isEmpty);
    expect(find.byType(AlertDialog), findsNothing);
    expect(tester.takeException(), isNull);

    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => saved.isNotEmpty,
      what: 'retried export after cancel',
    );
    expect(saved.single.bytes, NativeServer.zip);
    expect(saved.single.name, endsWith('.zip'));
    expect(scratches(), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_early_sink_failure_cleans_scratch', (tester) async {
    final seed = await _seedInventory(server);
    final dialog = _BlockedExportDialog(phone.root);
    await openHub(tester, picker: dialog);
    await openGrid(tester, seed);
    server.holdExport = true;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Could not save').evaluate().isNotEmpty &&
          server.exportCancelled,
      what: 'early sink failure',
      timeout: const Duration(seconds: 5),
    );
    expect(dialog.dialogs, 0);
    expect(dialog.scratches, hasLength(1));
    expect(dialog.scratches.single.existsSync(), isFalse);
    expect(find.textContaining('Could not save'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'hub_export_no_first_chunk_file_open_failure_cancels_and_cleans',
    (tester) async {
      final seed = await _seedInventory(server);
      final dialog = _BlockedExportDialog(phone.root);
      await openHub(tester, picker: dialog);
      await openGrid(tester, seed);
      server.holdExportBeforeFirstChunk = true;
      await tapText(tester, 'Export');
      await tapText(tester, 'Export', last: true);
      await settleOrFail(
        tester,
        done: () =>
            find
                .textContaining('Could not save the ZIP')
                .evaluate()
                .isNotEmpty &&
            server.exportCancelled,
        what: 'file open failure before the first chunk',
        timeout: const Duration(seconds: 5),
      );
      expect(server.exportListened, isTrue);
      expect(server.exportCancelled, isTrue);
      expect(dialog.dialogs, 0);
      expect(dialog.scratches, hasLength(1));
      expect(dialog.scratches.single.existsSync(), isFalse);
      expect(find.textContaining('Could not save the ZIP'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('hub_reader_closes_row_editor_back_to_grid', (tester) async {
    final seed = await _seedInventory(server);
    final revision = server.revisionOf(seed.tableId);
    await _api(server).shareTable(
      id: seed.tableId,
      account: TablesServer.memberAccount,
      ifMatch: '"$revision"',
      body: const TableGrant(role: TableGrantRole.reader),
    );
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
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    expect(
      find.text('You can see this row, but not change it.'),
      findsOneWidget,
    );
    expect(find.text('Close'), findsOneWidget);
    await tapText(tester, 'Close');
    expect(find.text('Row details'), findsNothing);
    expect(find.byTooltip('All tables'), findsOneWidget);
    expect(find.text('Drill'), findsOneWidget);
    await tapShown(tester, find.byTooltip('All tables'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Inventory').evaluate().isNotEmpty &&
          find.text('Drill').evaluate().isEmpty,
      what: 'discovery after closing the reader row',
    );
    expect(find.text('Inventory'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_row_editor_keeps_draft_and_adds_schema_fields', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Cordless drill');
    final api = _api(server);
    var table = await api.getTable(id: seed.tableId);
    table = await api.addTableField(
      id: table.id,
      ifMatch: table.etag,
      body: const NewTableField(kind: TableFieldKind.text, name: 'Note'),
    );
    final note = table.fields.last;
    table = await api.addTableField(
      id: table.id,
      ifMatch: table.etag,
      body: const NewTableField(kind: TableFieldKind.boolean, name: 'Checked'),
    );
    final checked = table.fields.last;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () =>
          field('Note').evaluate().isNotEmpty &&
          find.text('Checked').evaluate().isNotEmpty,
      what: 'refreshed schema in the open row editor',
    );
    expect(find.widgetWithText(TextField, 'Cordless drill'), findsOneWidget);
    await tester.enterText(field('Note'), 'Basement');
    await tapText(tester, 'Yes');
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () => find.text('Row details').evaluate().isEmpty,
      what: 'saved refreshed row',
    );
    final saved = await api.getTableRow(id: seed.tableId, row: seed.drillId);
    expect(
      (saved.cells[seed.nameField]! as TableCellText).value,
      'Cordless drill',
    );
    expect((saved.cells[note.id]! as TableCellText).value, 'Basement');
    expect((saved.cells[checked.id]! as TableCellBoolean).value, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_row_save_and_delete_drop_stale_list_reset', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    final queriesBeforeSave = server.queries.length;
    final saveHold = Completer<void>();
    server.holdRowList = saveHold;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => server.queries.length > queriesBeforeSave,
      what: 'held row reset before save',
    );
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Price'), '99.00');
    await saveRow(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.rowPatches == 1 &&
          server.queries.length >= queriesBeforeSave + 2,
      what: 'fresh rows after saved row',
    );
    saveHold.complete();
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.textContaining('Price: 99.00'), findsOneWidget);
    expect(find.textContaining('Price: 12.30'), findsNothing);

    final queriesBeforeDelete = server.queries.length;
    final deleteHold = Completer<void>();
    server.holdRowList = deleteHold;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => server.queries.length > queriesBeforeDelete,
      what: 'held row reset before delete',
    );
    await openRowEditor(tester, 'Drill');
    await tapText(tester, 'Delete row');
    await tapText(tester, 'Delete');
    await settleOrFail(
      tester,
      done: () =>
          server.rowDeletes == 1 &&
          server.queries.length >= queriesBeforeDelete + 2,
      what: 'fresh rows after deleted row',
    );
    deleteHold.complete();
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Drill'), findsNothing);
    expect(find.text('Saw'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_rows_stay_when_reading_them_again_fails', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    server.rowListStatus = 500;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isNotEmpty,
      what: 'the stale notice',
    );
    expect(find.text('Drill'), findsOneWidget);

    server.rowListStatus = null;
    await tapText(tester, 'Retry');
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isEmpty,
      what: 'the rows read again',
    );
    expect(find.text('Drill'), findsOneWidget);
  });

  testWidgets('hub_rows_of_another_sort_do_not_stand_in', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    server.rowListStatus = 500;
    await tapText(tester, 'Sort');
    await tapText(tester, 'Price');
    await tapText(tester, 'Apply');
    await settle(tester);

    expect(find.text('Drill'), findsNothing);
    expect(find.text(old), findsNothing);
    expect(find.byType(StubeProblemView), findsOneWidget);
  });

  for (final status in [403, 404]) {
    testWidgets('hub_rows_go_when_reading_them_answers_$status', (
      tester,
    ) async {
      final seed = await _seedInventory(server);
      await openHub(tester);
      await openGrid(tester, seed);

      server.rowListStatus = status;
      await tapText(tester, 'Refresh');
      await settle(tester);

      expect(find.text('Drill'), findsNothing);
      expect(find.text(old), findsNothing);
    });
  }

  testWidgets('hub_tables_stay_while_a_refused_sign_in_has_not_ended', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    server.tablesStatus = 401;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.byType(MaterialBanner).evaluate().isNotEmpty,
      what: 'the sign-in offer',
    );
    expect(find.text('Drill'), findsOneWidget);

    await tapText(tester, 'Drill');
    await settleOrFail(
      tester,
      done: () => find.text('Could not open the row.').evaluate().isNotEmpty,
      what: 'the refused row',
    );
    expect(find.text('Drill'), findsOneWidget);

    await tester.tap(find.byTooltip('All tables'));
    await settle(tester);
    expect(find.text('Inventory'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);
  });

  testWidgets('hub_rows_stay_when_reading_them_answers_401', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    server.rowListStatus = 401;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isNotEmpty,
      what: 'the stale notice',
    );
    expect(find.text('Drill'), findsOneWidget);
  });

  testWidgets('hub_tables_go_when_the_sign_in_has_ended', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);

    server.tablesStatus = 401;
    server.revoked = true;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isEmpty,
      what: 'the ended sign-in',
    );
    expect(find.text('Inventory'), findsNothing);
  });

  testWidgets('hub_a_refused_delete_keeps_the_row_and_what_was_typed', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Hammer drill');

    server.tablesStatus = 401;
    await tapText(tester, 'Delete row');
    await tapText(tester, 'Delete');
    await settleOrFail(
      tester,
      done: () => find.byType(MaterialBanner).evaluate().isNotEmpty,
      what: 'the sign-in offer',
    );

    expect(find.text('Hammer drill'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);
  });

  testWidgets('hub_the_next_rows_stay_reachable_after_two_failed_reads', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    server.rowPageSize = 1;
    await openHub(tester);
    await openGrid(tester, seed);
    expect(find.text('Load more'), findsOneWidget);

    server.rowListStatus = 500;
    await tapText(tester, 'Filter');
    await tapText(tester, 'Location');
    await tester.enterText(find.byType(TextField).last, 'Loft');
    await tapText(tester, 'Apply');
    await settle(tester);
    expect(find.text('Drill'), findsNothing);
    await tapText(tester, 'Clear filter');
    await settle(tester);
    expect(find.text('Drill'), findsOneWidget);
    expect(find.text('Load more'), findsOneWidget);

    server.rowListStatus = null;
    await tapText(tester, 'Load more');
    await settleOrFail(
      tester,
      done: () => find.text('Saw').evaluate().isNotEmpty,
      what: 'the second page',
    );
  });

  testWidgets('hub_the_next_rows_stay_reachable_when_a_reload_is_replaced', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    server.rowPageSize = 1;
    await openHub(tester);
    await openGrid(tester, seed);

    final hold = server.holdRowList = Completer<void>();
    await tapText(tester, 'Refresh');
    server.rowListStatus = 500;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () => find.text(old).evaluate().isNotEmpty,
      what: 'the stale notice',
    );
    hold.complete();
    await settle(tester);

    expect(find.text('Load more'), findsOneWidget);
  });

  testWidgets('hub_mount_end_cancels_held_export_and_cleans_scratch', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final saved = <String>[];
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (params) async {
        saved.add(params.sourceFilePath!);
        return 'saved';
      },
    );
    final ctx = await openDirectTables(tester, picker: picker);
    expect(seed.tableId, isNotEmpty);
    server.holdExport = true;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => server.exportListened,
      what: 'held export before mount end',
    );
    expect(_scratches(phone.root), isNotEmpty);
    ctx.end();
    await settleOrFail(
      tester,
      done: () =>
          server.exportCancelled &&
          find.byType(AlertDialog).evaluate().isEmpty &&
          _scratches(phone.root).isEmpty,
      what: 'mount end cancelled held export',
    );
    expect(saved, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_dispose_closes_open_share_dialog', (tester) async {
    await _seedInventory(server);
    final visible = ValueNotifier(true);
    addTearDown(visible.dispose);
    await openDirectTables(tester, visible: visible);
    await openSharePanel(tester);
    expect(find.byType(AlertDialog), findsOneWidget);
    visible.value = false;
    await tester.pump();
    await settleOrFail(
      tester,
      done: () => find.byType(AlertDialog).evaluate().isEmpty,
      what: 'share dialog removed when module is disposed',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_cancel_aborts_before_response_headers', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (_) async => 'saved',
    );
    await openHub(tester, picker: picker);
    await openGrid(tester, seed);
    final hold = Completer<void>();
    server.holdExportResponse = hold;
    final reads = server.exportReads.length;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => server.exportReads.length > reads,
      what: 'held export response',
    );
    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () => server.exportAborted,
      what: 'export abort before response headers',
      timeout: const Duration(seconds: 5),
    );
    expect(find.byType(AlertDialog), findsNothing);
    expect(server.exportListened, isFalse);
    expect(_scratches(phone.root), isEmpty);
    hold.complete();
    await settle(tester);
    expect(server.exportListened, isFalse);
    expect(_scratches(phone.root), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_cancel_cleans_up_stream_returned_despite_abort', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (_) async => 'saved',
    );
    await openHub(tester, picker: picker);
    await openGrid(tester, seed);
    final hold = Completer<void>();
    server
      ..holdExportResponse = hold
      ..ignoreExportAbort = true;
    final reads = server.exportReads.length;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => server.exportReads.length > reads,
      what: 'held export response',
    );
    server.holdExport = true;
    await tapText(tester, 'Cancel');
    expect(find.byType(AlertDialog), findsNothing);
    hold.complete();
    await settleOrFail(
      tester,
      done: () => server.exportListened && server.exportCancelled,
      what: 'cancelled late export stream',
    );
    expect(_scratches(phone.root), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_scratch_failure_cancels_read', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester, picker: _ThrowingScratchDialog());
    await openGrid(tester, seed);
    server.holdExport = true;
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () =>
          server.exportListened &&
          server.exportCancelled &&
          find.textContaining('Could not save').evaluate().isNotEmpty,
      what: 'cancelled read after scratch failure',
    );
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(_scratches(phone.root), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_messages_follow_language', (tester) async {
    final seed = await _seedInventory(server);
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (_) async => null,
    );
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, picker: picker, languageListenable: language);
    await openGrid(tester, seed);
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () => find.text('Save cancelled.').evaluate().isNotEmpty,
      what: 'export save cancelled',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(find.text('Es wurde nichts gespeichert.'), findsOneWidget);
    expect(find.text('Save cancelled.'), findsNothing);

    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    expect(find.text('Save cancelled.'), findsOneWidget);
    server.failExportAfterBytes = true;
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Could not save the ZIP').evaluate().isNotEmpty,
      what: 'export error in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.textContaining('Die ZIP-Datei konnte nicht gespeichert werden.'),
      findsOneWidget,
    );
    expect(find.textContaining('Could not save the ZIP'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_share_errors_follow_language_and_reload_stays_read_only', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    await openSharePanel(tester);
    server.failMemberReadAfterGrant = true;
    await tapText(tester, 'Sam Reed');
    await tapText(tester, 'Editor');
    await tapText(tester, 'Share', last: true);
    await settleOrFail(
      tester,
      done: () =>
          server.failedMemberReads == 1 && find.text(old).evaluate().isNotEmpty,
      what: 'failed share refresh in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.text('Nicht aktualisiert. Der Stand ist vielleicht veraltet.'),
      findsOneWidget,
    );
    expect(find.text(old), findsNothing);
    expect(find.text('Noch einmal versuchen'), findsOneWidget);
    final writes = server.memberWrites.length;
    final before = server.calls.length;
    await tapText(tester, 'Noch einmal versuchen');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Sam Reed').evaluate().isNotEmpty &&
          find.text('Ändern').evaluate().isNotEmpty &&
          find.text('Noch einmal versuchen').evaluate().isEmpty,
      what: 'reload share after language switch',
    );
    final retry = server.calls.skip(before).toList();
    expect(retry, isNotEmpty);
    expect(retry.every((call) => call.method == 'GET'), isTrue);
    expect(server.memberWrites, hasLength(writes));
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_choices_are_whole_with_large_text', (tester) async {
    final seed = await _seedInventory(server);
    final api = _api(server);
    final current = await api.getTable(id: seed.tableId);
    await api.addTableField(
      id: seed.tableId,
      ifMatch: current.etag,
      body: const NewTableField(
        kind: TableFieldKind.text,
        name: 'Where the spare parts and the manual are kept',
      ),
    );
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await openHub(
      tester,
      // Tall, so that the grid builds its rows.
      size: const Size(320, 3000),
      language: StubeLanguage.german,
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    for (final panel in ['Filtern', 'Sortieren', 'Teilen']) {
      await tapText(tester, panel);
      expectWholeChips(tester);
      expect(tester.takeException(), isNull, reason: panel);
    }
  });

  testWidgets('hub_tables_speak_with_sie', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(
      tester,
      language: StubeLanguage.germanFormal,
      size: const Size(390, 3000),
    );
    void formal(String where) {
      expect(tester.takeException(), isNull, reason: where);
      expectGerman(tester, formal: true);
    }

    await openGrid(tester, seed, navLabel: 'Tabellen');
    formal('the table');
    for (final panel in ['Filtern', 'Sortieren', 'Spalten']) {
      await tapText(tester, panel);
      formal(panel);
    }
    await tapText(tester, 'Teilen');
    expect(find.textContaining('sobald Sie sie mit ihnen'), findsOneWidget);
    formal('sharing');
    await tapText(tester, 'Schließen');
    await tapText(tester, 'Neue Zeile');
    expect(find.textContaining('Tragen Sie ein'), findsOneWidget);
    formal('a new row');
  });

  test('every_sentence_with_du_has_one_with_sie', () {
    final direct = RegExp(
      r'\b(du|dein\w*|dir|dich|versuche|prüfe|gib|sieh|speichere|wähle|lege|'
      r'öffne|füge|lade|ändere|trage)\b',
      caseSensitive: false,
    );
    final quoted = RegExp(r"'([^'\n]*)'");
    for (final name in ['tables_copy', 'tables_publication']) {
      final source = File('lib/modules/$name.dart').readAsStringSync();
      final paired = RegExp(r'_you\(([^)]*)\)', dotAll: true);
      for (final pair in paired.allMatches(source)) {
        final words = [
          for (final m in quoted.allMatches(pair.group(1)!)) m.group(1)!,
        ];
        // The parameters of the function itself hold no words.
        if (words.isEmpty) continue;
        expect(words, hasLength(2));
        expect(words.first, matches(direct));
        expect(words.last, isNot(matches(direct)));
        expect(words.last, matches(RegExp(r'\b(Sie|Ihnen|Ihre)\b')));
      }
      final alone = source.replaceAll(paired, '');
      for (final m in quoted.allMatches(alone)) {
        expect(m.group(1), isNot(matches(direct)));
      }
    }
  });

  /// Adds the column "Checked" to the inventory: yes for the drill, no for the saw.
  Future<String> addChecked(_Seed seed) async {
    final api = _api(server);
    final before = await api.getTable(id: seed.tableId);
    final table = await api.addTableField(
      id: seed.tableId,
      ifMatch: before.etag,
      body: const NewTableField(kind: TableFieldKind.boolean, name: 'Checked'),
    );
    final checked = table.fields.last.id;
    for (final row in (await api.listTableRows(id: seed.tableId)).items) {
      await api.editTableRow(
        id: seed.tableId,
        row: row.id,
        ifMatch: '"${row.revision}"',
        body: TablePatch(
          cells: {checked: TableCellBoolean(value: row.id == seed.drillId)},
        ),
      );
    }
    server.clearLog();
    return checked;
  }

  testWidgets('hub_a_list_that_did_not_load_is_not_empty', (tester) async {
    for (final (language, tables, failed, empty) in [
      (
        StubeLanguage.german,
        'Tabellen',
        'Die Tabellen konnten nicht geladen werden.',
        'Noch keine Tabellen',
      ),
      (
        StubeLanguage.english,
        'Tables',
        'Could not load the tables.',
        'No tables yet',
      ),
    ]) {
      server.failNextTableListTransport = true;
      await openHub(tester, language: language);
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text(tables),
        ),
      );
      await settleOrFail(
        tester,
        done: () => find.text(failed).evaluate().isNotEmpty,
        what: 'failed list',
      );
      expect(find.text(empty), findsNothing);
      // Coming back reads again. A second failure still says nothing false.
      server.failNextTableListTransport = true;
      await backgroundAndBack(tester);
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.text(failed), findsOneWidget);
      expect(find.text(empty), findsNothing);
      await backgroundAndBack(tester);
      await settleOrFail(
        tester,
        done: () => find.text(empty).evaluate().isNotEmpty,
        what: 'loaded empty list',
      );
      expect(find.text(failed), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets('hub_a_wrong_value_is_told_at_its_field', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.germanFormal);
    addTearDown(language.dispose);
    await openHub(
      tester,
      languageListenable: language,
      size: const Size(390, 1600),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    await openRowEditor(tester, 'Drill');
    String? wrong(String label) =>
        tester.widget<TextField>(field(label)).decoration!.errorText;
    int patches() => server.calls.where((c) => c.method == 'PATCH').length;

    Future<void> save(String button) => tapText(tester, button, last: true);
    for (final typed in ['abc', '007', '12,', '1 000', '1e5']) {
      await tester.enterText(field('Price'), typed);
      await save('Speichern');
      expect(
        wrong('Price'),
        'Bitte eine Zahl, zum Beispiel 1234,50.',
        reason: typed,
      );
    }
    await tester.enterText(field('Price'), '1' * 257);
    await tester.enterText(field('Name'), 'ä' * 32769);
    await tester.enterText(field('Purchased'), '2026-02-31');
    await save('Speichern');
    expect(wrong('Price'), 'Das ist zu lang.');
    expect(wrong('Name'), 'Das ist zu lang.');
    expect(wrong('Purchased'), startsWith('Bitte mit Tag, Monat und Jahr'));
    expect(wrong('Location'), isNull);

    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    expect(wrong('Name'), 'This is too long.');
    await tester.enterText(field('Price'), 'abc');
    await tester.enterText(field('Name'), 'ä' * 32768);
    await tester.enterText(field('Purchased'), '20.12.2026');
    await save('Save');
    expect(wrong('Price'), 'Enter a number, for example 1234.50.');
    expect(wrong('Name'), isNull);
    expect(wrong('Purchased'), startsWith('With year, month and day'));
    expect(patches(), 0);

    await tester.enterText(field('Price'), '-0.50');
    await tester.enterText(field('Name'), 'Drill');
    await tester.enterText(field('Purchased'), '2024-02-29');
    await save('Save');
    await settleOrFail(tester, done: () => patches() == 1, what: 'saved row');
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_a_name_is_refused_at_its_field', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester, language: StubeLanguage.german);
    await openGrid(tester, seed, navLabel: 'Tabellen');
    final before = server.calls.where((c) => c.method != 'GET').length;
    String? wrong(String label) =>
        tester.widget<TextField>(field(label)).decoration!.errorText;
    await tapText(tester, 'Spalten');
    await tapText(tester, 'Spalte hinzufügen');
    await tester.enterText(field('Name der Spalte'), ' Price ');
    await tapText(tester, 'Hinzufügen', last: true);
    expect(
      wrong('Name der Spalte'),
      'Eine Spalte mit diesem Namen gibt es schon.',
    );
    await tester.enterText(field('Name der Spalte'), 'ü' * 129);
    await tester.pump();
    expect(wrong('Name der Spalte'), isNull);
    await tapText(tester, 'Hinzufügen', last: true);
    expect(wrong('Name der Spalte'), 'Der Name ist zu lang.');
    expect(server.calls.where((c) => c.method != 'GET').length, before);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_filter_errors_follow_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.german);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed, navLabel: 'Tabellen');
    await tapText(tester, 'Filtern');
    await tapText(tester, 'Price');
    await tester.enterText(field('Gesuchter Wert'), '1.234');
    server.queries.clear();
    await tapText(tester, 'Anwenden');
    expect(find.textContaining('Bitte ohne Tausenderpunkt'), findsOneWidget);
    expect(server.queries, isEmpty);
    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    expect(find.textContaining('Without a separator'), findsOneWidget);
    expect(find.textContaining('Bitte ohne Tausenderpunkt'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_values_are_german', (tester) async {
    final seed = await _seedInventory(server);
    await addChecked(seed);
    await openHub(
      tester,
      language: StubeLanguage.german,
      size: const Size(390, 1600),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    expect(
      find.text(
        'Price: 12,30 · Purchased: 20.12.2026 · Location: Garage · Checked: Ja',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('Checked: Nein'), findsOneWidget);

    int patches() => server.calls.where((c) => c.method == 'PATCH').length;
    String typed(String label) =>
        tester.widget<TextField>(field(label)).controller!.text;
    await openRowEditor(tester, 'Drill');
    expect([typed('Price'), typed('Purchased')], ['12,30', '20.12.2026']);
    // Nothing changed, so nothing is sent.
    await tapText(tester, 'Speichern', last: true);
    expect(patches(), 0);

    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Price'), '1.234,50');
    await tester.enterText(field('Purchased'), '31.02.2027');
    await tapText(tester, 'Speichern', last: true);
    expect(find.textContaining('Bitte ohne Tausenderpunkt'), findsOneWidget);
    expect(find.textContaining('Bitte mit Tag, Monat'), findsOneWidget);
    expect(patches(), 0);

    await tester.enterText(field('Price'), '-1234,050');
    await tester.enterText(field('Purchased'), '5.1.2027');
    await tester.pump();
    expect(find.textContaining('Bitte '), findsNothing);
    await tapText(tester, 'Speichern', last: true);
    await settleOrFail(
      tester,
      done: () => find.textContaining('05.01.2027').evaluate().isNotEmpty,
      what: 'saved row',
    );
    expect(find.textContaining('Price: -1234,050'), findsOneWidget);
    final saved = await _api(server)
        .getTableRow(id: seed.tableId, row: seed.drillId);
    expect([
      for (final cell in saved.cells.values) cell.toJson()['value'],
    ], containsAll(['-1234.050', '2027-01-05']));
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_yes_no_filter_is_a_choice', (tester) async {
    final seed = await _seedInventory(server);
    final checked = await addChecked(seed);
    await openHub(
      tester,
      language: StubeLanguage.german,
      size: const Size(390, 1600),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    await tapText(tester, 'Filtern');
    await tapText(tester, 'Checked');
    expect(find.byType(TextField), findsNothing);
    await tapText(tester, 'Nein');
    await tapText(tester, 'Anwenden');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isEmpty,
      what: 'rows with no',
    );
    expect(find.text('Saw'), findsOneWidget);
    var query = server.queries.last.queryParameters;
    expect(query, containsPair('filter_field', checked));
    expect(query, containsPair('filter_value', 'false'));

    await tapText(tester, 'Gefiltert: Checked');
    await tapText(tester, 'Price');
    await tester.enterText(field('Gesuchter Wert'), '12,30');
    await tapText(tester, 'Anwenden');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'rows with the price',
    );
    query = server.queries.last.queryParameters;
    expect(query, containsPair('filter_value', '12.30'));
    await tapText(tester, 'Gefiltert: Price');
    expect(
      tester.widget<TextField>(field('Gesuchter Wert')).controller!.text,
      '12,30',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_numbers_get_a_keyboard_with_signs', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester, size: const Size(390, 1600));
    await openGrid(tester, seed);
    const signs = TextInputType.numberWithOptions(signed: true, decimal: true);
    TextInputType keyboard(String label) =>
        tester.widget<TextField>(field(label)).keyboardType;
    await tapText(tester, 'Filter');
    for (final (column, expected) in [
      ('Price', signs),
      ('Purchased', TextInputType.datetime),
      ('Location', TextInputType.text),
    ]) {
      await tapText(tester, column);
      expect(keyboard('Value'), expected, reason: column);
      // The keyboard of the column before has closed.
      expect(tester.testTextInput.isVisible, isFalse, reason: column);
      await tapShown(tester, field('Value'));
      expect(tester.testTextInput.isVisible, isTrue, reason: column);
    }
    await tapText(tester, 'Cancel');
    await openRowEditor(tester, 'Drill');
    expect(keyboard('Price'), signs);
    expect(keyboard('Purchased'), TextInputType.datetime);
  });

  testWidgets('hub_the_bar_holds_what_is_done_with_a_table', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester, language: StubeLanguage.german);
    await openGrid(tester, seed, navLabel: 'Tabellen');
    // Hub leaves its own bar out.
    expect(find.byType(AppBar), findsOneWidget);
    expect(
      find.descendant(
        of: find.byType(AppBar),
        matching: find.text('Inventory'),
      ),
      findsOneWidget,
    );
    expect(find.text('Neu laden'), findsNothing);
    await settleOrFail(
      tester,
      done: () => barOffers('Noch einmal nach der App sehen'),
      what: 'the entry of the app',
    );
    await tester.tap(find.byTooltip('Weitere Aktionen'));
    await tester.pumpAndSettle();
    for (final entry in [
      'Neu laden',
      'Teilen',
      'Exportieren',
      'Noch einmal nach der App sehen',
    ]) {
      expect(find.text(entry), findsOneWidget, reason: entry);
    }
    await tester.tapAt(const Offset(5, 500));
    await tester.pumpAndSettle();
    expect(find.byType(FilledButton), findsOneWidget);

    await tapText(tester, 'Sortieren');
    await tapText(tester, 'Price');
    await tapText(tester, 'Anwenden');
    bool inUse(String label) => tester
        .widget<FilterChip>(find.widgetWithText(FilterChip, label))
        .selected;
    expect(inUse('Sortiert: Price'), isTrue);
    expect(inUse('Filtern'), isFalse);
    expect(inUse('Spalten'), isFalse);

    await tapShown(tester, find.byTooltip('Alle Tabellen'));
    await settleOrFail(
      tester,
      done: () => find.text('Neue Tabelle').evaluate().isNotEmpty,
      what: 'the list of tables',
    );
    expect(find.byType(StubePageBar), findsNothing);
    expect(find.byType(AppBar), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_a_name_keeps_its_quotes_with_large_text', (tester) async {
    final seed = await _seedInventory(server);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.runAsync(loadBundledFont);
    await openHub(
      tester,
      language: StubeLanguage.german,
      size: const Size(320, 1600),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    for (final (entry, title) in [
      ('Teilen', '„Inventory“ teilen'),
      ('Exportieren', '„Inventory“ exportieren'),
    ]) {
      await tapText(tester, entry);
      final words = tester.renderObject<RenderParagraph>(
        find.descendant(of: find.text(title), matching: find.byType(RichText)),
      );
      final name = words.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 11),
      );
      expect({for (final box in name) box.top}, hasLength(1), reason: title);
      await tapText(tester, entry == 'Teilen' ? 'Schließen' : 'Abbrechen');
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_a_typed_number_keeps_its_value_in_a_new_language', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.german);
    addTearDown(language.dispose);
    await openHub(
      tester,
      languageListenable: language,
      size: const Size(390, 1600),
    );
    await openGrid(tester, seed, navLabel: 'Tabellen');
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Price'), '7,25');
    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    String typed(String label) =>
        tester.widget<TextField>(field(label)).controller!.text;
    expect([typed('Price'), typed('Purchased')], ['7.25', '2026-12-20']);
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect([typed('Price'), typed('Purchased')], ['7,25', '20.12.2026']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_create_table_errors_follow_language', (tester) async {
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('New table').evaluate().isNotEmpty,
      what: 'Tables discovery',
    );
    await tapText(tester, 'New table');
    await tapText(tester, 'Create table');
    expect(find.text('Enter a table name.'), findsOneWidget);
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(find.text('Gib der Tabelle einen Namen.'), findsOneWidget);
    expect(find.text('Enter a table name.'), findsNothing);

    await tester.enterText(field('Name der Tabelle'), 'First aid');
    server.lostCreateReplies = 2;
    await tapText(tester, 'Tabelle anlegen');
    await settleOrFail(
      tester,
      done: () => find
          .textContaining('Das konnte nicht gespeichert werden')
          .evaluate()
          .isNotEmpty,
      what: 'lost create reply in German',
    );
    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    expect(find.textContaining('Could not save'), findsOneWidget);
    expect(
      find.textContaining('Das konnte nicht gespeichert werden'),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_errors_follow_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), '');
    await tapText(tester, 'Save', last: true);
    expect(find.text('Enter a table name.'), findsOneWidget);
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(find.text('Gib der Tabelle einen Namen.'), findsOneWidget);
    expect(find.text('Enter a table name.'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_add_column_error_follows_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Add column');
    await tapText(tester, 'Add');
    expect(find.text('Enter a column name.'), findsOneWidget);
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(find.text('Gib der Spalte einen Namen.'), findsOneWidget);
    expect(find.text('Enter a column name.'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_conflict_error_follows_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');
    final api = _api(server);
    final before = await api.getTable(id: seed.tableId);
    await api.renameTable(
      id: seed.tableId,
      ifMatch: before.etag,
      body: const TableTitle(title: 'Pantry'),
    );
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => find
          .textContaining('Someone else changed this table')
          .evaluate()
          .isNotEmpty,
      what: 'schema conflict in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.textContaining('Jemand hat diese Tabelle inzwischen geändert'),
      findsOneWidget,
    );
    expect(
      find.textContaining('Someone else changed this table'),
      findsNothing,
    );
    expect(find.text('Neuen Stand laden'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_row_errors_follow_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Cordless drill');
    final api = _api(server);
    final before = await api.getTableRow(id: seed.tableId, row: seed.drillId);
    await api.editTableRow(
      id: seed.tableId,
      row: seed.drillId,
      ifMatch: before.etag,
      body: TablePatch(
        cells: {seed.locationField: const TableCellText(value: 'Shed')},
      ),
    );
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => find
          .textContaining('Someone else changed this row')
          .evaluate()
          .isNotEmpty,
      what: 'row conflict in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.textContaining('Jemand hat diese Zeile inzwischen geändert'),
      findsOneWidget,
    );
    expect(find.textContaining('Someone else changed this row'), findsNothing);

    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    await tapText(tester, 'Cancel');
    await tapText(tester, 'New row');
    await tester.enterText(field('Name'), 'Tape');
    server.lostAddRowReplies = 2;
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () => find.textContaining('Could not save').evaluate().isNotEmpty,
      what: 'lost add row reply in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.textContaining('Das konnte nicht gespeichert werden'),
      findsOneWidget,
    );
    expect(find.textContaining('Could not save'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_notices_follow_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openGrid(tester, seed);
    server.failNextTableReadTransport = true;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => find.text('Could not load the table.').evaluate().isNotEmpty,
      what: 'transport notice in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.text('Die Tabelle konnte nicht geladen werden.'),
      findsOneWidget,
    );
    expect(find.text('Could not load the table.'), findsNothing);

    language.value = StubeLanguage.english;
    await tester.pump();
    await settle(tester);
    server.failNextTableReadStatus = 503;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => find.text('unavailable').evaluate().isNotEmpty,
      what: 'server notice in English',
    );
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.text(
        'Der Server antwortet nicht. Prüfe deine Verbindung und versuche es noch einmal.',
      ),
      findsOneWidget,
    );
    expect(find.text('unavailable'), findsNothing);
    expect(find.text('Die Tabelle konnte nicht geladen werden.'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_load_problem_follows_language', (tester) async {
    final seed = await _seedInventory(server);
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables discovery',
    );
    server.failNextTableReadTransport = true;
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Could not load the table.').evaluate().isNotEmpty,
      what: 'load problem in English',
    );
    expect(seed.tableId, isNotEmpty);
    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.text('Die Tabelle konnte nicht geladen werden.'),
      findsOneWidget,
    );
    expect(find.text('Could not load the table.'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_editor_keeps_initial_revision_until_reload', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');

    final api = _api(server);
    final before = await api.getTable(id: seed.tableId);
    await api.renameTable(
      id: seed.tableId,
      ifMatch: before.etag,
      body: const TableTitle(title: 'Pantry'),
    );

    final readsBefore = server.tableReads.length;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.tableReads.length > readsBefore &&
          find.widgetWithText(TextField, 'Draft title').evaluate().isNotEmpty,
      what: 'refreshed table while editor keeps draft',
    );

    final tablePath = '/api/tables/v1/tables/${seed.tableId}';
    int patches() => server.calls
        .where((c) => c.method == 'PATCH' && c.path == tablePath)
        .length;
    final patchesBefore = patches();
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () =>
          patches() > patchesBefore &&
          find.text('Reload latest').evaluate().isNotEmpty,
      what: 'conflicting schema save',
    );
    final stale = server.calls.lastWhere(
      (c) => c.method == 'PATCH' && c.path == tablePath,
    );
    expect(stale.match, '"${before.revision}"');
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);
    expect((await api.getTable(id: seed.tableId)).title, 'Pantry');

    await tapText(tester, 'Reload latest');
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(TextField, 'Pantry').evaluate().isNotEmpty &&
          find.text('Reload latest').evaluate().isEmpty,
      what: 'reloaded schema editor',
    );
    await tester.enterText(field('Table name'), 'Parcel');
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isEmpty,
      what: 'saved reloaded schema',
    );
    final saved = await api.getTable(id: seed.tableId);
    expect(saved.title, 'Parcel');
    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);
    expect(find.text('Parcel'), findsWidgets);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_same_schema_action_tap_keeps_held_save_and_draft', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');

    final tablePath = '/api/tables/v1/tables/${seed.tableId}';
    int patches() => server.calls
        .where((c) => c.method == 'PATCH' && c.path == tablePath)
        .length;
    final patchesBefore = patches();
    final hold = Completer<void>();
    server.holdTablePatch = hold;
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => patches() > patchesBefore,
      what: 'held schema save',
    );

    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await tester.pump();
    final renameButton = find.widgetWithText(OutlinedButton, 'Rename table');
    await tester.ensureVisible(renameButton);
    await tester.tap(renameButton);
    await tester.pump();
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);

    hold.complete();
    await settleOrFail(
      tester,
      done: () => find.byType(TextField).evaluate().isEmpty,
      what: 'held schema save completes after same action tap',
    );
    expect(
      (await _api(server).getTable(id: seed.tableId)).title,
      'Draft title',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_same_schema_action_tap_keeps_draft_and_revision', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');

    final api = _api(server);
    final before = await api.getTable(id: seed.tableId);
    await api.renameTable(
      id: seed.tableId,
      ifMatch: before.etag,
      body: const TableTitle(title: 'Pantry'),
    );
    final readsBefore = server.tableReads.length;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.tableReads.length > readsBefore &&
          find.widgetWithText(TextField, 'Draft title').evaluate().isNotEmpty,
      what: 'refreshed table while editor keeps draft',
    );

    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await tester.pump();
    final renameButton = find.widgetWithText(OutlinedButton, 'Rename table');
    await tester.ensureVisible(renameButton);
    await tester.tap(renameButton);
    await tester.pump();
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);

    final tablePath = '/api/tables/v1/tables/${seed.tableId}';
    int patches() => server.calls
        .where((c) => c.method == 'PATCH' && c.path == tablePath)
        .length;
    final patchesBefore = patches();
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () =>
          patches() > patchesBefore &&
          find.text('Reload latest').evaluate().isNotEmpty,
      what: 'same action tap keeps initial revision',
    );
    final stale = server.calls.lastWhere(
      (c) => c.method == 'PATCH' && c.path == tablePath,
    );
    expect(stale.match, '"${before.revision}"');
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);
    expect(
      (await api.getTable(id: seed.tableId)).title,
      'Pantry',
      reason: 'stale revision must not overwrite the external rename',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_same_field_keeps_draft_other_field_starts_new', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    final renameName = find.bySemanticsLabel('Rename Name');
    await tester.ensureVisible(renameName);
    await tester.tap(renameName);
    await settle(tester);
    await tester.enterText(field('Column name'), 'Draft column');

    final sameName = find.bySemanticsLabel('Rename Name');
    await tapShown(tester, sameName);
    await settle(tester);
    expect(find.widgetWithText(TextField, 'Draft column'), findsOneWidget);

    final renamePrice = find.bySemanticsLabel('Rename Price');
    await tapShown(tester, renamePrice);
    await settle(tester);
    expect(find.widgetWithText(TextField, 'Price'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Draft column'), findsNothing);
    expect(find.text('Draft column'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_stale_table_refresh_ignored_after_schema_mutation', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Parcel');

    final hold = Completer<void>();
    server.holdTableRead = hold;
    final readsBefore = server.tableReads.length;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => server.tableReads.length > readsBefore,
      what: 'held table refresh',
    );

    final tablePath = '/api/tables/v1/tables/${seed.tableId}';
    int patches() => server.calls
        .where((c) => c.method == 'PATCH' && c.path == tablePath)
        .length;
    final patchesBefore = patches();
    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () =>
          patches() > patchesBefore &&
          find.byType(TextField).evaluate().isEmpty,
      what: 'renamed table during older refresh',
    );

    final queriesBefore = server.queries.length;
    hold.complete();
    await settle(tester);
    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(server.queries, hasLength(queriesBefore));
    expect(find.text('Parcel'), findsWidgets);
    expect(find.text('Inventory'), findsNothing);
    await tapText(tester, 'Columns');
    expect(find.text('Drill'), findsOneWidget);
    expect(find.text('Saw'), findsOneWidget);

    await tapShown(tester, find.byTooltip('All tables'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Parcel').evaluate().isNotEmpty &&
          find.text('Inventory').evaluate().isEmpty,
      what: 'list keeps renamed table',
    );
    expect(find.text('Parcel'), findsOneWidget);
    expect(find.text('Inventory'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_stale_table_refresh_ignored_after_schema_reload', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');

    final api = _api(server);
    final current = await api.getTable(id: seed.tableId);
    await api.renameTable(
      id: seed.tableId,
      ifMatch: current.etag,
      body: const TableTitle(title: 'Pantry'),
    );

    final hold = Completer<void>();
    server.holdTableRead = hold;
    final readsBefore = server.tableReads.length;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => server.tableReads.length > readsBefore,
      what: 'held table refresh',
    );

    await tapText(tester, 'Save', last: true);
    await settleOrFail(
      tester,
      done: () => find.text('Reload latest').evaluate().isNotEmpty,
      what: 'conflicting schema save',
    );
    await tapText(tester, 'Reload latest');
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(TextField, 'Pantry').evaluate().isNotEmpty,
      what: 'reloaded latest schema',
    );

    final queriesBefore = server.queries.length;
    hold.complete();
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(server.queries, hasLength(queriesBefore));
    expect(find.text('Pantry'), findsWidgets);
    expect(find.text('Inventory'), findsNothing);
    expect(find.text('Drill'), findsOneWidget);
    expect(find.text('Saw'), findsOneWidget);

    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);
    await tapShown(tester, find.byTooltip('All tables'));
    await settleOrFail(
      tester,
      done: () =>
          find.text('Pantry').evaluate().isNotEmpty &&
          find.text('Inventory').evaluate().isEmpty,
      what: 'list keeps reloaded table',
    );
    expect(find.text('Pantry'), findsOneWidget);
    expect(find.text('Inventory'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_schema_editor_survives_external_first_column', (
    tester,
  ) async {
    final api = _api(server);
    final table = await api.createTable(body: const TableTitle(title: 'Empty'));
    server.clearLog();
    await openHub(tester);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Empty').evaluate().isNotEmpty,
      what: 'Empty discovery',
    );
    await tapText(tester, 'Empty');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'empty schema grid',
    );
    await tapText(tester, 'Add column');
    await tester.enterText(field('Column name'), 'Thing');

    final current = await api.getTable(id: table.id);
    await api.addTableField(
      id: table.id,
      ifMatch: current.etag,
      body: const NewTableField(kind: TableFieldKind.text, name: 'Name'),
    );
    final readsBefore = server.tableReads.length;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => server.tableReads.length > readsBefore,
      what: 'table refresh with an external first column',
    );
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));

    expect(field('Column name'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Thing'), findsOneWidget);
    await tapText(tester, 'Add', last: true);
    await settleOrFail(
      tester,
      done: () =>
          find.text('Reload latest').evaluate().isNotEmpty &&
          find.widgetWithText(TextField, 'Thing').evaluate().isNotEmpty,
      what: 'conflicting first-column add',
    );
    final adds = server.calls
        .where((c) => c.method == 'POST' && c.path.endsWith('/fields'))
        .toList();
    expect(adds.last.match, '"${current.revision}"');
    expect(find.widgetWithText(TextField, 'Thing'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_table_deep_link_detail_failure_survives_discovery', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    server.failNextTableReadStatus = 500;
    final listHold = Completer<void>();
    server.holdTableList = listHold;
    await openDirectTableDeepLink(tester, seed.tableId);
    await settleOrFail(
      tester,
      done: () =>
          server.failedTableReads == 1 &&
          find.byType(StubeProblemView).evaluate().isNotEmpty,
      what: 'deep link detail failure',
    );
    expect(find.byType(StubeLoading), findsNothing);

    listHold.complete();
    await settleOrFail(
      tester,
      done: () => server.tableListReplies == 1,
      what: 'background discovery reply',
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.byType(StubeLoading), findsNothing);
    expect(find.text('Drill'), findsNothing);
    expect(find.text('Inventory'), findsNothing);

    await tapText(tester, 'Retry');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'retried deep link table',
    );
    expect(find.byTooltip('All tables'), findsOneWidget);
    expect(server.tableReads.last.id, seed.tableId);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_table_deep_link_discovery_failure_keeps_detail', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    final listHold = Completer<void>();
    server.holdTableList = listHold;
    server.failNextTableListStatus = 500;
    await openDirectTableDeepLink(tester, seed.tableId);
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'deep link detail',
    );
    expect(find.byType(StubeProblemView), findsNothing);

    listHold.complete();
    await settleOrFail(
      tester,
      done: () => server.tableListReplies == 1,
      what: 'failed background discovery',
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Drill'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);
    expect(find.textContaining('Could not load the table'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  for (final status in [403, 404]) {
    testWidgets('hub_table_deep_link_${status}_clears_and_retries_same_route', (
      tester,
    ) async {
      final seed = await _seedInventory(server);
      server.failNextTableReadStatus = status;
      final listHold = Completer<void>();
      server.holdTableList = listHold;
      await openDirectTableDeepLink(tester, seed.tableId);
      await settleOrFail(
        tester,
        done: () =>
            server.failedTableReads == 1 &&
            find.byType(StubeProblemView).evaluate().isNotEmpty,
        what: '$status deep link denial',
      );
      expect(find.text('Drill'), findsNothing);
      expect(find.text('Inventory'), findsNothing);
      expect(find.byTooltip('All tables'), findsNothing);
      expect(find.byType(StubeLoading), findsNothing);

      listHold.complete();
      await settleOrFail(
        tester,
        done: () => server.tableListReplies == 1,
        what: 'stale discovery after denial',
      );
      await tester.pump(const Duration(milliseconds: 100));
      expect(find.byType(StubeProblemView), findsOneWidget);
      expect(find.byType(StubeLoading), findsNothing);
      expect(find.text('Drill'), findsNothing);
      expect(find.text('Inventory'), findsNothing);
      expect(find.text('Retry'), findsOneWidget);

      final beforeRetry = server.calls.length;
      await tapText(tester, 'Retry');
      await settleOrFail(
        tester,
        done: () => find.text('Drill').evaluate().isNotEmpty,
        what: 'retried $status deep link table',
      );
      expect(find.byTooltip('All tables'), findsOneWidget);
      expect(find.byType(StubeProblemView), findsNothing);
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
        reason: 'Retry refetches the same table route, not discovery',
      );
      expect(server.unauthorized, isEmpty);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('hub_stale_discovery_error_ignored_after_opening_table', (
    tester,
  ) async {
    await _seedInventory(server);
    await openHub(tester);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Inventory').evaluate().isNotEmpty,
      what: 'Tables discovery',
    );
    final listHold = Completer<void>();
    server.holdTableList = listHold;
    server.failNextTableListStatus = 503;
    final listReadsBefore = server.calls
        .where((c) => c.method == 'GET' && c.path == '/api/tables/v1/tables')
        .length;
    await tapText(tester, 'Refresh');
    await settleOrFail(
      tester,
      done: () =>
          server.calls
              .where(
                (c) => c.method == 'GET' && c.path == '/api/tables/v1/tables',
              )
              .length >
          listReadsBefore,
      what: 'held discovery refresh',
    );
    await tapText(tester, 'Inventory');
    await settleOrFail(
      tester,
      done: () => find.text('Drill').evaluate().isNotEmpty,
      what: 'table detail',
    );

    listHold.complete();
    await settleOrFail(
      tester,
      done: () => server.tableListReplies == 1,
      what: 'stale discovery failure',
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Drill'), findsOneWidget);
    expect(find.byTooltip('All tables'), findsOneWidget);
    expect(find.text('unavailable'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_refresh_failure_keeps_drafts_and_shows_notice', (
    tester,
  ) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openRowEditor(tester, 'Drill');
    await tester.enterText(field('Name'), 'Cordless drill');

    server.failNextTableReadStatus = 503;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.failedTableReads == 1 &&
          find.text('unavailable').evaluate().isNotEmpty,
      what: 'detail refresh problem notice',
    );
    expect(find.text('Row details'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Cordless drill'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);

    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () => find.text('Row details').evaluate().isEmpty,
      what: 'closed row editor',
    );
    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');

    server.failNextTableReadTransport = true;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => server.failedTableReads == 2,
      what: 'detail refresh transport failure',
    );
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);
    await tester.drag(find.byType(ListView).last, const Offset(0, 1000));
    await settle(tester);
    expect(find.text('Could not load the table.'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);

    server.failNextTableReadStatus = 403;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () =>
          server.failedTableReads == 3 &&
          find.byType(StubeProblemView).evaluate().isNotEmpty,
      what: 'denied detail refresh clears drafts',
    );
    expect(find.widgetWithText(TextField, 'Draft title'), findsNothing);
    expect(find.text('Draft title'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_new_row_invalidates_held_row_open', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    final rowPath =
        '/api/tables/v1/tables/${seed.tableId}/rows/${seed.drillId}';
    int rowReads() => server.calls
        .where((c) => c.method == 'GET' && c.path == rowPath)
        .length;

    final hold = Completer<void>();
    server.holdRowGet = hold;
    final readsBefore = rowReads();
    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () => rowReads() > readsBefore,
      what: 'held row open',
    );

    await tapText(tester, 'New row');
    await tester.enterText(field('Name'), 'Draft row');
    hold.complete();
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.widgetWithText(TextField, 'Draft row'), findsOneWidget);
    expect(find.text('Row details'), findsNothing);

    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Drill').evaluate().isNotEmpty &&
          find.text('Row details').evaluate().isEmpty,
      what: 'grid after closing new row',
    );
    final readsAfter = rowReads();
    await openRowEditor(tester, 'Drill');
    expect(rowReads(), greaterThan(readsAfter));
    expect(find.text('Row details'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Drill'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_open_schema_invalidates_held_row_open', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    final rowPath =
        '/api/tables/v1/tables/${seed.tableId}/rows/${seed.drillId}';
    int rowReads() => server.calls
        .where((c) => c.method == 'GET' && c.path == rowPath)
        .length;

    final hold = Completer<void>();
    server.holdRowGet = hold;
    final readsBefore = rowReads();
    await tester.tap(find.text('Drill'));
    await settleOrFail(
      tester,
      done: () => rowReads() > readsBefore,
      what: 'held row open',
    );

    await tapText(tester, 'Columns');
    await tapText(tester, 'Rename table');
    await tester.enterText(field('Table name'), 'Draft title');
    hold.complete();
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.widgetWithText(TextField, 'Draft title'), findsOneWidget);
    expect(find.text('Row details'), findsNothing);

    await tapText(tester, 'Cancel');
    await settleOrFail(
      tester,
      done: () =>
          find.widgetWithText(TextField, 'Draft title').evaluate().isEmpty,
      what: 'closed schema editor',
    );
    final readsAfter = rowReads();
    await openRowEditor(tester, 'Drill');
    expect(rowReads(), greaterThan(readsAfter));
    expect(find.text('Row details'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_wide_zero_field_table_with_rows_uses_compact_fallback', (
    tester,
  ) async {
    final api = _api(server);
    final table = await api.createTable(body: const TableTitle(title: 'Empty'));
    final row = await api.addTableRow(
      id: table.id,
      body: NewTableRow(cells: {}),
    );
    server.clearLog();
    await openHub(tester, size: const Size(1024, 768));
    final nav = find.descendant(
      of: find.byType(NavigationRail),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('Empty').evaluate().isNotEmpty,
      what: 'Empty discovery on wide',
    );
    await tapText(tester, 'Empty');
    expect(tester.takeException(), isNull);
    expect(find.byKey(ValueKey('row-${row.id}')), findsOneWidget);
    expect(find.byType(DataTable), findsNothing);
    expect(find.text('blank row'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_share_refresh_drops_ineligible_pick_and_keeps_eligible', (
    tester,
  ) async {
    const jo = 'stube:core:account:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
    households.roster.add(rosterMember(jo, 'jo', 'Jo Park', 'member'));
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await openSharePanel(tester);
    expect(find.text('Jo Park'), findsOneWidget);

    Finder dialogShare() => find.widgetWithText(FilledButton, 'Share');
    ChoiceChip chip(String name) => tester.widget<ChoiceChip>(
      find.ancestor(of: find.text(name), matching: find.byType(ChoiceChip)),
    );

    await tapText(tester, 'Sam Reed');
    expect(tester.widget<FilledButton>(dialogShare()).onPressed, isNotNull);
    expect(chip('Sam Reed').selected, isTrue);

    final api = _api(server);
    final current = await api.getTable(id: seed.tableId);
    await api.shareTable(
      id: seed.tableId,
      account: TablesServer.memberAccount,
      ifMatch: current.etag,
      body: const TableGrant(role: TableGrantRole.editor),
    );
    final writes = server.memberWrites.length;
    final memberReadsBefore = server.calls
        .where((c) => c.method == 'GET' && c.path.endsWith('/members'))
        .length;
    await tapText(tester, 'Share', last: true);
    await settleOrFail(
      tester,
      done: () =>
          find
              .textContaining('Someone else changed this table')
              .evaluate()
              .isNotEmpty &&
          server.calls
                  .where(
                    (c) => c.method == 'GET' && c.path.endsWith('/members'),
                  )
                  .length >
              memberReadsBefore,
      what: 'grant conflict refresh',
    );
    expect(server.memberWrites, hasLength(writes));
    expect(find.text('Sam Reed'), findsOneWidget);
    expect(tester.widget<FilledButton>(dialogShare()).onPressed, isNull);

    await tapText(tester, 'Jo Park');
    expect(tester.widget<FilledButton>(dialogShare()).onPressed, isNotNull);
    expect(chip('Jo Park').selected, isTrue);
    server.setGrantOnServer(seed.tableId, TablesServer.memberAccount, 'reader');
    final callsBefore = server.calls.length;
    await tapText(tester, 'Share', last: true);
    await settleOrFail(
      tester,
      done: () =>
          server.calls
              .skip(callsBefore)
              .any((c) => c.method == 'GET' && c.path.endsWith('/members')) &&
          find
              .textContaining('Someone else changed this table')
              .evaluate()
              .isNotEmpty,
      what: 'second grant conflict refresh',
    );
    expect(server.memberWrites, hasLength(writes));
    expect(tester.widget<FilledButton>(dialogShare()).onPressed, isNotNull);
    expect(chip('Jo Park').selected, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_export_filename_caps_long_unicode_title', (tester) async {
    final title = '界' * 84;
    await _api(server).createTable(body: TableTitle(title: title));
    server.clearLog();
    final names = <String>[];
    final picker = PlatformSaveDialog(
      cacheDirectory: () async => phone.root,
      showDialog: (params) async {
        names.add(params.sourceFilePath!.split(Platform.pathSeparator).last);
        return 'saved';
      },
    );
    await openHub(tester, picker: picker);
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text(title).evaluate().isNotEmpty,
      what: 'unicode table discovery',
    );
    await tapText(tester, title);
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'unicode table grid',
    );
    await tapText(tester, 'Export');
    await tapText(tester, 'Export', last: true);
    await settleOrFail(
      tester,
      done: () =>
          names.isNotEmpty ||
          find.textContaining('Could not save the ZIP').evaluate().isNotEmpty,
      what: 'unicode export saved',
    );
    final name = names.single;
    expect(name, '${'界' * 83}.zip');
    expect(utf8.encode(name).length, lessThanOrEqualTo(255));
    expect(tester.takeException(), isNull);
  });

  Future<void> openEmptyTablesDiscovery(WidgetTester tester) async {
    final nav = find.descendant(
      of: find.byType(NavigationBar),
      matching: find.text('Tables'),
    );
    await tester.tap(nav);
    await settleOrFail(
      tester,
      done: () => find.text('New table').evaluate().isNotEmpty,
      what: 'Tables discovery',
    );
  }

  Future<void> createTableUntilLost(WidgetTester tester, String title) async {
    await tapText(tester, 'New table');
    await tester.enterText(field('Table name'), title);
    server.lostCreateReplies = 2;
    await tapText(tester, 'Create table');
    await settleOrFail(
      tester,
      done: () => find.textContaining('Could not save').evaluate().isNotEmpty,
      what: 'lost create reply',
    );
  }

  testWidgets('hub_create_table_lost_reply_retries_same_key_once', (
    tester,
  ) async {
    await openHub(tester);
    await openEmptyTablesDiscovery(tester);
    await createTableUntilLost(tester, 'First aid');
    expect((await _api(server).listTables()).items, hasLength(1));

    await tapText(tester, 'Create table');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'confirmed created table',
    );

    final creates = server.calls
        .where((c) => c.method == 'POST' && c.path == '/api/tables/v1/tables')
        .toList();
    expect(creates, hasLength(3));
    expect(creates.every((c) => c.key != null), isTrue);
    expect(creates.map((c) => c.key).toSet(), hasLength(1));
    final tables = (await _api(server).listTables()).items;
    expect(tables, hasLength(1));
    expect(tables.single.title, 'First aid');
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_create_table_refresh_keeps_form_and_retry_key', (
    tester,
  ) async {
    await openHub(tester);
    await openEmptyTablesDiscovery(tester);
    await createTableUntilLost(tester, 'First aid');
    expect((await _api(server).listTables()).items, hasLength(1));

    final refreshHold = Completer<void>();
    server.holdTableList = refreshHold;
    final repliesBefore = server.tableListReplies;
    final listReadsBefore = server.calls
        .where((c) => c.method == 'GET' && c.path == '/api/tables/v1/tables')
        .length;
    await tester.tap(find.text('Refresh').first);
    await settleOrFail(
      tester,
      done: () =>
          server.calls
              .where(
                (c) => c.method == 'GET' && c.path == '/api/tables/v1/tables',
              )
              .length >
          listReadsBefore,
      what: 'held discovery refresh',
    );
    refreshHold.complete();
    await settleOrFail(
      tester,
      done: () => server.tableListReplies > repliesBefore,
      what: 'refreshed discovery',
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('First aid'), findsWidgets);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);

    await tapText(tester, 'Create table');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'confirmed created table after refresh',
    );

    final creates = server.calls
        .where((c) => c.method == 'POST' && c.path == '/api/tables/v1/tables')
        .toList();
    expect(creates, hasLength(3));
    expect(creates.every((c) => c.key != null), isTrue);
    expect(creates.map((c) => c.key).toSet(), hasLength(1));
    expect((await _api(server).listTables()).items, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_empty_list_transport_failure_retries_localized', (
    tester,
  ) async {
    final language = ValueNotifier(StubeLanguage.english);
    addTearDown(language.dispose);
    await openHub(tester, languageListenable: language);
    await openEmptyTablesDiscovery(tester);
    await tapText(tester, 'New table');
    await tester.enterText(field('Table name'), 'First aid');

    final repliesBefore = server.tableListReplies;
    server.failNextTableListTransport = true;
    await backgroundAndBack(tester);
    expect(server.tableListReplies, greaterThan(repliesBefore));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Could not load the tables.'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);
    expect(find.text('No tables yet'), findsNothing);

    language.value = StubeLanguage.german;
    await tester.pump();
    await settle(tester);
    expect(
      find.text('Die Tabellen konnten nicht geladen werden.'),
      findsOneWidget,
    );
    expect(find.text('Could not load the tables.'), findsNothing);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);

    final retryRepliesBefore = server.tableListReplies;
    await backgroundAndBack(tester);
    expect(server.tableListReplies, greaterThan(retryRepliesBefore));
    await tester.pump(const Duration(milliseconds: 100));
    expect(
      find.text('Die Tabellen konnten nicht geladen werden.'),
      findsNothing,
    );
    expect(find.text('Noch keine Tabellen'), findsOneWidget);
    expect(find.text('First aid'), findsWidgets);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_empty_list_failure_keeps_form_error_and_retry_key', (
    tester,
  ) async {
    await openHub(tester);
    await openEmptyTablesDiscovery(tester);
    await createTableUntilLost(tester, 'First aid');
    expect((await _api(server).listTables()).items, hasLength(1));

    final repliesBefore = server.tableListReplies;
    server.failNextTableListTransport = true;
    await backgroundAndBack(tester);
    expect(server.tableListReplies, greaterThan(repliesBefore));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Could not load the tables.'), findsOneWidget);
    expect(find.textContaining('Could not save'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);
    expect(find.byType(StubeProblemView), findsNothing);

    final retryRepliesBefore = server.tableListReplies;
    await backgroundAndBack(tester);
    expect(server.tableListReplies, greaterThan(retryRepliesBefore));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Could not load the tables.'), findsNothing);
    expect(find.textContaining('Could not save'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'First aid'), findsOneWidget);

    await tapText(tester, 'Create table');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'confirmed created table after list failure',
    );
    final creates = server.calls
        .where((c) => c.method == 'POST' && c.path == '/api/tables/v1/tables')
        .toList();
    expect(creates, hasLength(3));
    expect(creates.every((c) => c.key != null), isTrue);
    expect(creates.map((c) => c.key).toSet(), hasLength(1));
    expect((await _api(server).listTables()).items, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_create_table_changed_name_uses_new_key', (tester) async {
    await openHub(tester);
    await openEmptyTablesDiscovery(tester);
    await createTableUntilLost(tester, 'First aid');

    await tester.enterText(field('Table name'), 'Second aid');
    await tapText(tester, 'Create table');
    await settleOrFail(
      tester,
      done: () => find.text('No rows yet').evaluate().isNotEmpty,
      what: 'created changed table',
    );

    final creates = server.calls
        .where((c) => c.method == 'POST' && c.path == '/api/tables/v1/tables')
        .toList();
    expect(creates, hasLength(3));
    expect(creates[0].key, isNotNull);
    expect(creates[0].key, creates[1].key);
    expect(creates[2].key, isNot(creates[0].key));
    final tables = (await _api(server).listTables()).items;
    expect(
      tables.map((table) => table.title),
      containsAll(['First aid', 'Second aid']),
    );
    expect(tables, hasLength(2));
    expect(tester.takeException(), isNull);
  });

  Future<void> addRowUntilLost(WidgetTester tester, String name) async {
    await tapText(tester, 'New row');
    await tester.enterText(field('Name'), name);
    server.lostAddRowReplies = 2;
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () => find.textContaining('Could not save').evaluate().isNotEmpty,
      what: 'lost add row reply',
    );
  }

  List<TableCall> rowCreates({required String tableId}) => server.calls
      .where(
        (c) =>
            c.method == 'POST' &&
            c.path == '/api/tables/v1/tables/$tableId/rows',
      )
      .toList();

  testWidgets('hub_add_row_lost_reply_retries_same_key_once', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await addRowUntilLost(tester, 'Tape');
    Future<List<TableRow>> stored() async =>
        (await _api(server).listTableRows(id: seed.tableId)).items;
    expect(await stored(), hasLength(3));

    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Row details').evaluate().isEmpty &&
          find.text('Tape').evaluate().isNotEmpty,
      what: 'confirmed added row',
    );

    final creates = rowCreates(tableId: seed.tableId);
    expect(creates, hasLength(3));
    expect(creates.every((c) => c.key != null), isTrue);
    expect(creates.map((c) => c.key).toSet(), hasLength(1));
    final rows = await stored();
    expect(rows, hasLength(3));
    expect(
      rows.where(
        (row) => (row.cells[seed.nameField] as TableCellText?)?.value == 'Tape',
      ),
      hasLength(1),
    );
    expect(server.unauthorized, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_add_row_changed_body_uses_new_key', (tester) async {
    final seed = await _seedInventory(server);
    await openHub(tester);
    await openGrid(tester, seed);
    await addRowUntilLost(tester, 'Tape');

    await tester.enterText(field('Name'), 'Box');
    await tapText(tester, 'Add row');
    await settleOrFail(
      tester,
      done: () =>
          find.text('Row details').evaluate().isEmpty &&
          find.text('Box').evaluate().isNotEmpty,
      what: 'added changed row',
    );

    final creates = rowCreates(tableId: seed.tableId);
    expect(creates, hasLength(3));
    expect(creates[0].key, isNotNull);
    expect(creates[0].key, creates[1].key);
    expect(creates[2].key, isNot(creates[0].key));
    final rows = (await _api(server).listTableRows(id: seed.tableId)).items;
    expect(rows, hasLength(4));
    expect(
      rows.map((row) => (row.cells[seed.nameField] as TableCellText?)?.value),
      containsAll(['Tape', 'Box']),
    );
    expect(tester.takeException(), isNull);
  });
}

import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart'
    show NavigationDecision, WebViewPlatform;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

/// The routes `server/crates/stube-workflows/src/lib.rs` declares.
const workflowsRoutes = <String>[
  '/workflows',
  '/workflows/new',
  '/workflows/rule/{id}/edit',
  '/workflows/rule/{id}/history',
];

const workflowRuleUuid = '0190aa00-0000-7000-8000-000000000050';
const workflowRulePath = '/rule/$workflowRuleUuid';

void main() {
  late Phone phone;
  late HouseholdServer server;
  late HostWebViewPlatform platform;
  late FakeCookieStore cookies;
  late WebSessionCleanup cleanup;
  late AccountSession session;
  late AccountSessions sessions;
  late HostPageAssets assets;
  late List<Uri> launched;
  late List<String?> signedOut;
  var signInAgain = 0;

  setUp(() async {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    phone = await Phone.create();
    server = HouseholdServer();
    bundledModule(
      server,
      'workflows',
      'Workflows',
      icon: 'play',
      german: 'Abläufe',
      routes: workflowsRoutes,
      contract: '^1.5',
    );
    cookies = FakeCookieStore();
    cleanup = WebSessionCleanup(cookies);
    final signedIn = await signInTo(
      phone,
      server.client,
      hooks: cleanup.hooks,
      moreScopes: const ['workflows:read', 'workflows:write'],
    );
    session = signedIn.session;
    sessions = signedIn.sessions;
    launched = [];
    signedOut = [];
    signInAgain = 0;
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
  });

  tearDown(() => phone.dispose());

  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
    IncomingLinks? incoming,
    bool hasWorkflows = true,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: StubeLanguageScope(language: language, child: child!),
        ),
        home: ModuleShell(
          key: UniqueKey(),
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: cleanup,
          loadHostPage: () async => assets,
          incomingLinks: incoming,
          openInBrowser: (url) async {
            launched.add(url);
            return true;
          },
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, notice) => signedOut.add(notice),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byType(StubeScaffold).evaluate().isNotEmpty &&
          (!hasWorkflows ||
              find
                  .byKey(const ValueKey('home-tile-workflows'))
                  .evaluate()
                  .isNotEmpty),
      what: 'the signed-in shell with Workflows',
    );
    expect(generalOAuthApp.modules, contains('workflows'));
    await idle(tester);
  }

  Future<HostController> waitForPage(WidgetTester tester) async {
    HostController? found;
    await settleOrFail(
      tester,
      done: () {
        for (final controller in platform.controllers) {
          if (controller is HostController &&
              controller.shown != ModuleWebViewHandoff.blankPage &&
              controller.pages.any(
                (page) =>
                    page.baseUrl != null &&
                    page.html.contains('/ui/modules/workflows/index.js'),
              )) {
            found = controller;
            return true;
          }
        }
        return false;
      },
      what: 'the Workflows host page',
    );
    return found!;
  }

  Future<HostController> mountWorkflows(
    WidgetTester tester, {
    String route = '/',
    String? household,
    String? account,
  }) async {
    final host = await waitForPage(tester);
    host.post(
      bridgeChannelName,
      jsonEncode({
        'id': 1,
        'method': 'session.verify',
        'args': {
          'accountId': account ?? subject,
          'householdId': household ?? homeId,
        },
      }),
    );
    host.post(
      bridgeChannelName,
      jsonEncode({
        'id': 2,
        'method': 'ready',
        'args': {'route': route},
      }),
    );
    await settle(
      tester,
      done: () =>
          find.byKey(const ValueKey('fake-webview')).evaluate().isNotEmpty &&
          find.byType(StubeLoading).evaluate().isEmpty,
    );
    await idle(tester);
    return host;
  }

  void navigate(HostController host, String path, {int id = 3}) => host.post(
    bridgeChannelName,
    jsonEncode({
      'id': id,
      'method': 'navigate',
      'args': {'path': path, 'replace': false},
    }),
  );

  Future<void> waitForEnded(HostController host) async {
    expect(host.shown, ModuleWebViewHandoff.blankPage);
    for (final url in [
      'about:blank',
      '$home/',
      '$home/app/workflows',
      '$home/app/workflows/new',
    ]) {
      expect(await host.delegate.navigate(url), NavigationDecision.prevent);
    }
  }

  Future<void> leaveWorkflowsEnded(
    WidgetTester tester,
    HostController old,
  ) async {
    await waitForEnded(old);
    expect(find.byKey(const ValueKey('fake-webview')), findsNothing);
    expect(find.byType(BackButton), findsNothing);
    final scripts = old.scripts.length;
    await tester.binding.handlePopRoute();
    await idle(tester);
    expect(
      old.scripts,
      hasLength(scripts),
      reason: 'nothing of the old page is reachable by Back',
    );
    await waitForEnded(old);
  }

  Future<void> settingsThenHousehold(WidgetTester tester, String name) async {
    final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
    frame.onSelected(frame.destinations.length - 1);
    await idle(tester);
    await tester.tap(find.text('Household'));
    await idle(tester);
    await tester.tap(
      find.descendant(of: find.byType(StubeSheet), matching: find.text(name)),
    );
    await tester.pump();
    await settle(
      tester,
      done: () =>
          find.textContaining('Switching to').evaluate().isEmpty &&
          find.byType(StubeLoading).evaluate().isEmpty,
    );
    await idle(tester);
  }

  test('workflows_routes_are_the_routes_the_module_declares', () {
    final source = File('../../../server/crates/stube-workflows/src/lib.rs')
        .readAsStringSync();
    final declared = [
      for (final match in RegExp(
        r'\.route\("(/workflows[^"]*)"\)',
      ).allMatches(source))
        match.group(1)!,
    ];
    expect(declared, workflowsRoutes);
    expect(
      source,
      contains('NavEntry::new("Workflows", "play").named("de", "Abläufe")'),
    );
  });

  testWidgets('hub_launcher_to_pantry_rule_compact_and_wide', (tester) async {
    expect(
      StubeIcon.sourceOf('play'),
      isNot(StubeIcon.sourceOf(StubeIcon.fallback)),
      reason: 'play is in stubeIcons',
    );
    var leftHub = 0;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'SystemNavigator.pop') leftHub++;
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );

    for (final (size, sizeName) in const [
      (Size(390, 844), 'phone'),
      (Size(820, 1180), 'tablet'),
    ]) {
      for (final textScale in const [1.0, 2.0]) {
        for (final (language, title) in const [
          (StubeLanguage.english, 'Workflows'),
          (StubeLanguage.german, 'Abläufe'),
        ]) {
          final reason = '$sizeName at $textScale ${language.name}';
          final links = IncomingLinks();
          addTearDown(links.dispose);
          await open(
            tester,
            size: size,
            textScale: textScale,
            language: language,
            incoming: links,
          );

          final tile = find.byKey(const ValueKey('home-tile-workflows'));
          expect(tile, findsOneWidget, reason: reason);
          expect(
            find.descendant(of: tile, matching: find.text(title)),
            findsOneWidget,
            reason: reason,
          );
          final tileIcons = tester.widgetList<StubeIcon>(
            find.descendant(of: tile, matching: find.byType(StubeIcon)),
          );
          expect(tileIcons.map((icon) => icon.name), contains('play'));

          final nav = find.byType(NavigationBar).evaluate().isNotEmpty
              ? find.byType(NavigationBar)
              : find.byType(NavigationRail);
          expect(
            find.descendant(of: nav, matching: find.text(title)),
            findsOneWidget,
            reason: reason,
          );
          final navIcons = tester.widgetList<StubeIcon>(
            find.descendant(of: nav, matching: find.byType(StubeIcon)),
          );
          expect(navIcons.map((icon) => icon.name), contains('play'));

          await tester.ensureVisible(tile);
          await tester.pump();
          await tester.tap(tile);
          final host = await mountWorkflows(tester, household: homeId);
          expect(find.byKey(const ValueKey('fake-webview')), findsOneWidget);
          expect(launched, isEmpty, reason: reason);

          expect(find.byType(BackButton), findsNothing);
          for (final route in const [
            '/new',
            '$workflowRulePath/edit',
            '$workflowRulePath/history',
          ]) {
            navigate(host, route);
            await idle(tester);
            expect(find.byType(BackButton), findsOneWidget, reason: route);
            final before = leftHub;
            await tester.binding.handlePopRoute();
            await idle(tester);
            expect(leftHub, before, reason: 'Back stays in Hub at $route');
            expect(
              host.scripts.last,
              contains('"path":"/"'),
              reason: 'Back returns from $route to the list',
            );
            expect(find.byType(BackButton), findsNothing, reason: route);
          }

          Future<void> goHome() async {
            tester
                .widget<StubeScaffold>(find.byType(StubeScaffold))
                .onSelected(0);
            await idle(tester);
          }

          Future<void> offer(String address) async {
            links.offer(address);
            await idle(tester);
            await settle(tester);
            expect(
              tester.widget<StubeScaffold>(find.byType(StubeScaffold)).current,
              1,
              reason: address,
            );
            expect(find.byKey(const ValueKey('fake-webview')), findsOneWidget);
          }

          await goHome();
          await offer('$home/app/workflows');

          for (final route in const [
            '/new',
            '$workflowRulePath/edit',
            '$workflowRulePath/history',
          ]) {
            await goHome();
            final before = host.scripts.length;
            await offer('$home/app/workflows$route');
            expect(host.scripts.length, greaterThan(before), reason: route);
            expect(host.scripts.last, contains('"path":"$route"'));
          }
          expect(signInAgain, 0);
        }
      }
    }
  });

  testWidgets('hub_household_switch_clears_rule', (tester) async {
    await open(tester);
    final tile = find.byKey(const ValueKey('home-tile-workflows'));
    await tester.ensureVisible(tile);
    await tester.tap(tile);
    final flat = await mountWorkflows(tester, household: homeId);
    navigate(flat, '/new', id: 4);
    await idle(tester);
    expect(find.byType(BackButton), findsOneWidget);

    await settingsThenHousehold(tester, 'Cabin');
    await leaveWorkflowsEnded(tester, flat);
    expect(server.handoffs.last, cabinId);

    final cabinTile = find.byKey(const ValueKey('home-tile-workflows'));
    expect(cabinTile, findsOneWidget);
    await tester.ensureVisible(cabinTile);
    await tester.tap(cabinTile);
    final cabin = await mountWorkflows(tester, household: cabinId);
    expect(cabin, isNot(same(flat)));
    expect(cabin.pages.last.html, contains('"route":"/"'));

    navigate(cabin, '/new', id: 4);
    await idle(tester);
    expect(find.byType(BackButton), findsOneWidget);
    server.modules[cabinId] = <Map<String, Object?>>[];
    for (final state in const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await settle(
      tester,
      done: () => find.text('Workflows was turned off').evaluate().isNotEmpty,
    );
    await idle(tester);
    await leaveWorkflowsEnded(tester, cabin);
    expect(find.text('Workflows'), findsNothing);

    server.modules[cabinId] = [
      navModule(
        'workflows',
        'Workflows',
        icon: 'play',
        routes: workflowsRoutes,
      ),
    ];
    for (final state in const [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await settle(
      tester,
      done: () => find
          .byKey(const ValueKey('home-tile-workflows'))
          .evaluate()
          .isNotEmpty,
    );
    await idle(tester);
    final againTile = find.byKey(const ValueKey('home-tile-workflows'));
    await tester.ensureVisible(againTile);
    await tester.tap(againTile);
    final signedOutPage = await mountWorkflows(tester, household: cabinId);
    navigate(signedOutPage, '/new', id: 4);
    await idle(tester);
    expect(find.byType(BackButton), findsOneWidget);

    final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
    frame.onSelected(frame.destinations.length - 1);
    await idle(tester);
    tester
        .state<ScaffoldMessengerState>(find.byType(ScaffoldMessenger).first)
        .removeCurrentSnackBar();
    await tester.pump();
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    await idle(tester);
    await waitForEnded(signedOutPage);
    expect(signedOut, [null]);
    expect(find.byKey(const ValueKey('fake-webview')), findsNothing);
    expect(find.byType(BackButton), findsNothing);
  });

  for (final (name, authorized) in const [
    ('off', true),
    ('not authorized', false),
  ]) {
    testWidgets('hub_hidden_workflows_has_no_entry_$name', (tester) async {
      server.modules[homeId] = [
        navModule('recipes', 'Recipes', icon: 'file-text'),
      ];
      final entry = server.extraManifestModules.singleWhere(
        (module) => module['id'] == 'workflows',
      );
      entry['authorized'] = authorized;
      await open(tester, hasWorkflows: false);

      expect(find.byKey(const ValueKey('home-tile-workflows')), findsNothing);
      expect(
        find.descendant(
          of: find.byType(StubeScaffold),
          matching: find.text('Workflows'),
        ),
        findsNothing,
      );
      expect(
        find.descendant(
          of: find.byType(StubeScaffold),
          matching: find.text('Abläufe'),
        ),
        findsNothing,
      );

      final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
      frame.onSelected(frame.destinations.length - 1);
      await idle(tester);
      await settle(
        tester,
        done: () => find.text('Open a link').evaluate().isNotEmpty,
      );
      await tester.ensureVisible(find.text('Open a link'));
      await tester.pump();
      await tester.tap(find.text('Open a link'));
      await idle(tester);
      expect(find.byType(TextField), findsOneWidget);

      for (final address in [
        '$home/app/workflows',
        '$home/app/workflows/new',
        '$home/app/workflows$workflowRulePath/edit',
        '$home/app/workflows$workflowRulePath/history',
      ]) {
        await tester.enterText(find.byType(TextField), address);
        await tester.pump();
        await tester.tap(find.widgetWithText(FilledButton, 'Open'));
        await tester.pump();
        await settle(
          tester,
          done: () => find.text('Opening…').evaluate().isEmpty,
        );
        await idle(tester);
        expect(find.byType(TextField), findsOneWidget, reason: address);
        expect(platform.controllers, isEmpty, reason: address);
        expect(find.byKey(const ValueKey('fake-webview')), findsNothing);
      }
      expect(launched, isEmpty);
    });
  }
}

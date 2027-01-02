import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/incoming_links.dart';
import 'package:general/modules/hosted_module_page.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_module_page.dart';
import 'package:general/open_link_page.dart';
import 'package:general/private_link.dart';
import 'package:general/texts/de.dart';
import 'package:general/texts/en.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

/// `dev.stube.general:/open?url=…` from the real shell with a fake server and a fake webview
/// platform (mobile-apps task 26.1d). The fakes stand where the network and the platform web view
/// are: the private-link check, the manifest and lookup reads, the Files host and the page's route
/// are real code. A link is delivered the way the Runner delivers it, through [IncomingLinks].
/// The `universal link` group is the same for the HTTPS `/app/…` links iOS hands over for an
/// associated domain (task 26.1f).
void main() {
  const uuid = '0190aa00-0000-7000-8000-0000000000';
  const folderId = 'stube:files:folder:${uuid}01';
  const fileId = 'stube:files:file:${uuid}02';
  String scheme(String web) =>
      'dev.stube.general:/open?url=${Uri.encodeComponent(web)}';
  final folderLink = scheme('$home/app/files/folder/$folderId');
  final fileLink = scheme('$home/app/files/file/$fileId');

  late Phone phone;
  late HouseholdServer server;
  late HostWebViewPlatform platform;
  late WebSessionCleanup cleanup;
  late AccountSession session;
  late AccountSessions sessions;
  late List<Uri> launched;
  var browserAccepts = true;
  late List<String> signedOut;
  late HostPageAssets assets;
  late DateTime clock;
  late IncomingLinks links;
  late List<Uri?> offers;

  setUp(() async {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    phone = await Phone.create();
    server = HouseholdServer();
    server.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];
    server.modules[cabinId] = [navModule('files', 'Files', icon: 'folder')];
    server.objects[homeId] = {
      folderId: objectSummary(
        folderId,
        type: 'files/folder',
        deepLink: '/files/folder/$folderId',
      ),
      fileId: objectSummary(fileId),
    };
    cleanup = WebSessionCleanup(FakeCookieStore());
    final signedIn = await signInTo(
      phone,
      server.client,
      hooks: cleanup.hooks,
      signOutLockTimeout: const Duration(milliseconds: 150),
    );
    session = signedIn.session;
    sessions = signedIn.sessions;
    launched = [];
    offers = [];
    browserAccepts = true;
    signedOut = [];
    clock = DateTime.utc(2026, 12, 19, 9);
    links = IncomingLinks(now: () => clock);
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
  });

  tearDown(() async {
    links.dispose();
    await phone.dispose();
  });

  Future<void> openShell(
    WidgetTester tester, {
    bool hosted = true,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: cleanup,
          loadHostPage: hosted ? () async => assets : null,
          incomingLinks: links,
          offerPage: (page) async => offers.add(page),
          openInBrowser: (url) async {
            launched.add(url);
            return browserAccepts;
          },
          onSignInAgain: () {},
          onSignedOut: (_, notice) => signedOut.add(notice ?? ''),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);
  }

  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  HostController page() => platform.page;

  Future<void> mountFiles(WidgetTester tester) async {
    await settle(
      tester,
      done: () =>
          platform.controllers.isNotEmpty &&
          page().pages.any((p) => p.baseUrl != null),
    );
    page().post(
      bridgeChannelName,
      jsonEncode({
        'id': 1,
        'method': 'session.verify',
        'args': {'accountId': subject, 'householdId': homeId},
      }),
    );
    page().post(
      bridgeChannelName,
      jsonEncode({
        'id': 2,
        'method': 'ready',
        'args': {'route': '/'},
      }),
    );
    await settle(
      tester,
      done: () => find.textContaining('Opening Files').evaluate().isEmpty,
    );
    await idle(tester);
  }

  /// The routes the Files page was told to show, across every page this test mounted.
  Iterable<String> routePushes() =>
      platform.controllers.whereType<HostController>().expand(
        (page) => page.scripts.where(
          (script) => script.contains('__stubeBridgePush("route"'),
        ),
      );

  Future<void> deliver(WidgetTester tester, String link) async {
    links.offer(link);
    await tester.pump();
    await settle(tester);
    await idle(tester);
  }

  Finder notice(String text) => find.descendant(
    of: find.byType(SnackBar),
    matching: find.textContaining(text),
  );

  Future<void> openModulesScreen(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Modules').evaluate().isNotEmpty,
    );
    await tester.tap(find.text('Modules'));
    await idle(tester);
  }

  Future<void> switchToCabin(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Household').evaluate().isNotEmpty,
    );
    await tester.tap(find.text('Household'));
    await idle(tester);
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
    );
    await settle(
      tester,
      done: () =>
          find.textContaining('Switching to').evaluate().isEmpty &&
          find.byType(StubeLoading).evaluate().isEmpty,
    );
    await idle(tester);
  }

  for (final (source, wrap) in [
    ('shortcut', scheme),
    ('verified', (String url) => url),
  ]) {
    testWidgets('${source}_selects_app_without_files', (tester) async {
      server.modules[homeId] = [
        navModule('music', 'Music', icon: 'music'),
        navModule('recipes', 'Recipes', icon: 'file-text'),
      ];
      links.offer(wrap('$home/app/recipes'));
      await openShell(tester, hosted: false);
      await idle(tester);
      expect(find.text('Opens in your browser.'), findsOneWidget);
      expect(launched, isEmpty);
      expect(server.resolves, isEmpty);
      await tester.tap(find.text('Open in browser'));
      await idle(tester);
      expect(launched, [Uri.parse('$home/app/recipes')]);
    });

    testWidgets('${source}_returns_to_mounted_files', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      final original = page();
      await openModulesScreen(tester);
      await deliver(tester, wrap('$home/app/files'));
      expect(find.text('Modules'), findsNothing);
      expect(
        tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
        1,
      );
      expect(page(), same(original));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
    });
  }

  testWidgets('confirmed_app_link_cannot_bounce_back', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await deliver(tester, '$home/app/recipes');
    await tester.tap(find.text('Open in browser'));
    await idle(tester);
    await openModulesScreen(tester);
    await deliver(tester, '$home/app/recipes');
    expect(find.widgetWithText(AppBar, 'Modules'), findsOneWidget);
    expect(launched, [Uri.parse('$home/app/recipes')]);
  });

  testWidgets('verified_unmatched_addresses_stay_in_browser', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    for (final url in [
      '$home/app/recipes?sort=name',
      '$home/app/recipes/extra',
      'https://other.example.net/app/recipes',
      '$home/app/missing',
    ]) {
      await deliver(tester, url);
      expect(find.text('Opens in your browser.'), findsNothing);
      expect(launched.last, Uri.parse(url));
      expect(server.resolves, isEmpty);
    }
  });

  testWidgets('shortcut_refuses_other_app_addresses', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    for (final url in [
      '$home/app/recipes?token=secret',
      '$home/app/recipes/extra',
      'https://other.example.net/app/recipes',
      '$home/app/missing',
    ]) {
      await deliver(tester, scheme(url));
      expect(find.text('Opens in your browser.'), findsNothing);
      expect(launched, isEmpty);
      expect(server.resolves, isEmpty);
    }
  });

  Map<String, Object?> withRoutes(
    Map<String, Object?> module,
    List<String> routes,
  ) => {
    ...module,
    'surface': {...module['surface']! as Map, 'routes': routes},
  };

  testWidgets('shortcut_opens_a_hosted_page', (tester) async {
    server.modules[homeId]![0] = withRoutes(server.modules[homeId]![0], [
      '/files',
      '/files/shared',
    ]);
    await openShell(tester);
    await mountFiles(tester);
    await openModulesScreen(tester);

    await deliver(tester, scheme('$home/app/files/shared'));

    expect(find.widgetWithText(AppBar, 'Modules'), findsNothing);
    expect(routePushes().last, contains('"path":"/shared"'));
    expect(find.byType(SnackBar), findsNothing);
    expect(launched, isEmpty);
  });

  testWidgets('shortcut_opens_a_native_page', (tester) async {
    const path = '/lists/stube:tasks:list:${uuid}03';
    server.modules[homeId]!.add(
      withRoutes(navModule('tasks', 'Tasks', icon: 'list'), [
        '/tasks/lists/{id}',
      ]),
    );
    await openShell(tester);

    await deliver(
      tester,
      scheme('$home/app/tasks${path.replaceAll(':', '%3A')}'),
    );

    final mount = tester
        .widget<NativeModulePage>(find.byType(NativeModulePage))
        .mount;
    expect(mount.moduleId, 'tasks');
    expect(mount.pendingPath, path);
    expect(launched, isEmpty);
  });

  for (final (app, path) in [
    ('tasks', '/lists/stube:tasks:list:${uuid}03?task=${uuid}04'),
    ('calendar', '/event/${uuid}05?day=2026-12-24'),
  ]) {
    testWidgets('a_pasted_address_opens_its_item: $app', (tester) async {
      server.modules[homeId]!.addAll([
        withRoutes(navModule('tasks', 'Tasks', icon: 'list'), [
          '/tasks/lists/{id}',
        ]),
        withRoutes(navModule('calendar', 'Calendar', icon: 'calendar'), [
          '/calendar/event/{id}',
        ]),
      ]);
      await openShell(tester);
      Future<void> paste(String address) async {
        final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
        frame.onSelected(frame.destinations.length - 1);
        await idle(tester);
        await tester.ensureVisible(find.text('Open a link'));
        await tester.pump();
        await tester.tap(find.text('Open a link'));
        await idle(tester);
        await tester.enterText(find.byType(TextField), address);
        await tester.tap(find.widgetWithText(FilledButton, 'Open'));
        await idle(tester);
        await idle(tester);
      }

      await paste('$home/app/$app$path&x=1');
      expect(find.byType(OpenLinkPage), findsOneWidget);
      await tester.pageBack();
      await idle(tester);

      await paste('$home/app/$app$path');
      expect(find.byType(OpenLinkPage), findsNothing);
      expect(
        app == 'tasks'
            ? tester
                  .widget<NativeModulePage>(find.byType(NativeModulePage))
                  .mount
                  .pendingPath
            : tester
                  .widget<HostedModulePage>(find.byType(HostedModulePage))
                  .mount
                  .route,
        path,
      );
      expect(launched, isEmpty);
    });
  }

  testWidgets('shortcut_refuses_undeclared_pages', (tester) async {
    server.modules[homeId]![0] = withRoutes(server.modules[homeId]![0], [
      '/files',
      '/files/shared',
      '/files/file/{id}',
      '/files/folder/{id}',
    ]);
    await openShell(tester);
    await mountFiles(tester);
    final before = routePushes().length;
    for (final url in [
      '$home/app/files/mounts',
      '$home/app/files/file/not-an-id',
      '$home/app/files/folder/not-an-id',
      '$home/app/files/shared?q=secret',
      'https://other.example.net/app/files/shared',
    ]) {
      await deliver(tester, scheme(url));
      expect(find.byType(SnackBar), findsOneWidget);
      expect(find.textContaining('secret'), findsNothing);
    }
    expect(routePushes(), hasLength(before));
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  group('handoff', () {
    Future<void> show(WidgetTester tester, String path) async {
      page().post(
        bridgeChannelName,
        jsonEncode({
          'id': 9,
          'method': 'navigate',
          'args': {'path': path, 'replace': false},
        }),
      );
      await idle(tester);
    }

    setUp(() {
      server.modules[homeId]![0] = withRoutes(server.modules[homeId]![0], [
        '/files',
        '/files/folder/{id}',
        '/files/shared',
      ]);
    });

    testWidgets('the_open_page_is_offered_without_its_query', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      expect(offers, [Uri.parse('$home/app/files')]);

      await show(tester, '/folder/$folderId?q=salary');
      expect(offers.last, Uri.parse('$home/app/files/folder/$folderId'));
      await show(tester, '/shared');
      expect(offers.last, Uri.parse('$home/app/files/shared'));
      expect(offers, hasLength(3));
    });

    testWidgets('undeclared_routes_offer_the_start_page', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      await show(tester, '/shared');
      await show(tester, '/draft/secret');
      expect(offers.last, Uri.parse('$home/app/files'));
    });

    testWidgets('the_page_is_offered_again_on_return', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      offers.clear();
      tester.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      expect(offers, [Uri.parse('$home/app/files')]);
      await idle(tester);
      expect(offers, hasLength(1));
    });

    testWidgets('a_refused_app_list_withdraws_the_page', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      server.modulesStatus = 403;
      tester.binding
        ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
        ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      expect(offers.last, isNotNull);
      await settle(tester, done: () => offers.last == null);
      expect(offers.last, isNull);
    });

    testWidgets('home_and_settings_offer_nothing', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      await chooseSettings(tester);
      await idle(tester);
      expect(offers.last, isNull);

      tester.widget<StubeScaffold>(find.byType(StubeScaffold)).onSelected(1);
      await idle(tester);
      expect(offers.last, Uri.parse('$home/app/files'));
      tester.widget<StubeScaffold>(find.byType(StubeScaffold)).onSelected(0);
      await idle(tester);
      expect(offers.last, isNull);
    });

    testWidgets('leaving_the_shell_withdraws_the_page', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      expect(offers.last, isNotNull);
      await tester.pumpWidget(const SizedBox());
      expect(offers.last, isNull);
    });

    testWidgets('switching_household_never_offers_the_old_page', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      await show(tester, '/folder/$folderId');
      final before = offers.length;
      await switchToCabin(tester);
      expect(offers.skip(before), isNot(contains(isNotNull)));

      tester.widget<StubeScaffold>(find.byType(StubeScaffold)).onSelected(1);
      await idle(tester);
      expect(offers.last, Uri.parse('$home/app/files'));
    });
  });

  testWidgets('a_cold_link_waits_for_the_modules_then_opens_the_folder', (
    tester,
  ) async {
    // The Runner handed the link over before the shell existed.
    links.offer(folderLink);
    await openShell(tester);
    await mountFiles(tester);
    await settle(
      tester,
      done: () => page().pages.any((p) => p.html.contains('/folder/$folderId')),
    );

    // The page started on the folder: the route was recorded before the host began.
    expect(page().pages.single.html, contains('/folder/$folderId'));
    expect(server.resolves.single.ids, [folderId]);
    expect(server.resolves.single.household, homeId);
    expect(server.manifestReads.last, homeId);
    expect(find.byType(SnackBar), findsNothing);
    expect(launched, isEmpty, reason: 'nothing was sent to the browser');
  });

  testWidgets('a_link_opens_files_again_after_it_could_not_open', (
    tester,
  ) async {
    server.handoffStatus = 429;
    await openShell(tester);
    await settle(
      tester,
      done: () => find.text('Try again').evaluate().isNotEmpty,
    );
    expect(page().pages, isEmpty, reason: 'Files showed why, and no page');
    server.handoffStatus = null;

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => page().pages.isNotEmpty,
      what: 'the page of Files',
    );
    await mountFiles(tester);

    expect(page().pages.single.html, contains('"route":"/folder/$folderId"'));
    expect(find.text('Try again'), findsNothing);
  });

  testWidgets('a_warm_link_closes_settings_screens_and_opens_the_folder', (
    tester,
  ) async {
    await openShell(tester);
    await mountFiles(tester);
    await openModulesScreen(tester);
    expect(find.widgetWithText(AppBar, 'Modules'), findsOneWidget);

    await deliver(tester, folderLink);

    expect(find.widgetWithText(AppBar, 'Modules'), findsNothing);
    expect(routePushes().last, contains('"path":"/folder/$folderId"'));
    expect(
      find.byKey(const ValueKey('fake-webview')).evaluate(),
      isNotEmpty,
      reason: 'the Files tab is showing',
    );
  });

  testWidgets('a_file_link_opens_the_file', (tester) async {
    await openShell(tester);
    await mountFiles(tester);

    await deliver(tester, fileLink);

    expect(routePushes().last, contains('"path":"/file/$fileId"'));
  });

  testWidgets('a_link_for_another_server_sends_nothing', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final manifests = server.manifestReads.length;

    await deliver(
      tester,
      scheme('https://other.example.net/app/files/folder/$folderId'),
    );

    expect(notice('another server'), findsOneWidget);
    expect(server.manifestReads, hasLength(manifests));
    expect(server.resolves, isEmpty, reason: 'not even to us');
    expect(routePushes(), isEmpty);
  });

  testWidgets('a_link_for_another_household_object_is_not_found', (
    tester,
  ) async {
    server.objects[cabinId] = {folderId: server.objects[homeId]![folderId]!};
    server.objects[homeId] = {};
    await openShell(tester);
    await mountFiles(tester);

    await deliver(tester, folderLink);

    expect(notice("isn't available in Flat"), findsOneWidget);
    expect(server.resolves.single.household, homeId);
    expect(routePushes(), isEmpty);
  });

  testWidgets('a_denied_session_is_told_and_files_does_not_move', (
    tester,
  ) async {
    await openShell(tester);
    await mountFiles(tester);
    server.filesAuthorized = false;

    await deliver(tester, folderLink);

    expect(notice("You don't have access to Files"), findsOneWidget);
    expect(server.resolves, isEmpty, reason: 'denied before any lookup');
    expect(routePushes(), isEmpty);
  });

  testWidgets('a_refused_lookup_is_told_and_nothing_opens', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    server.resolveStatus = 403;

    await deliver(tester, folderLink);

    expect(notice("You don't have access to Files"), findsOneWidget);
    expect(routePushes(), isEmpty);
  });

  testWidgets('a_failing_lookup_is_told_and_opening_it_again_works', (
    tester,
  ) async {
    await openShell(tester);
    await mountFiles(tester);
    server.resolveStatus = 503;

    await deliver(tester, folderLink);
    expect(notice("Couldn't check that link"), findsOneWidget);
    expect(routePushes(), isEmpty);

    server.resolveStatus = null;
    await deliver(tester, folderLink);
    expect(routePushes().single, contains('/folder/$folderId'));
  });

  testWidgets('a_server_whose_files_has_no_bundle_cannot_open_links', (
    tester,
  ) async {
    server.filesBundleContract = null;
    await openShell(tester);

    await deliver(tester, folderLink);

    expect(notice("can't open this link in Hub yet"), findsOneWidget);
    expect(server.resolves, isEmpty);
  });

  testWidgets('an_app_that_does_not_host_files_says_so_and_checks_nothing', (
    tester,
  ) async {
    await openShell(tester, hosted: false);
    final manifests = server.manifestReads.length;

    await deliver(tester, folderLink);

    expect(notice("can't open this link in Hub yet"), findsOneWidget);
    expect(server.manifestReads, hasLength(manifests));
  });

  testWidgets('the_same_link_twice_opens_once', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final gate = server.holdNextResolve = Completer<void>();

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    links.offer(folderLink);
    await tester.pump();
    gate.complete();
    await settle(tester);
    await idle(tester);

    expect(server.resolves, hasLength(1));
    expect(routePushes(), hasLength(1));
  });

  testWidgets('a_newer_link_wins_over_a_slow_one', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final gate = server.holdNextResolve = Completer<void>();

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    links.offer(fileLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.length == 2,
      what: 'the link to be resolved',
    );
    await idle(tester);
    gate.complete();
    await settle(tester);
    await idle(tester);

    expect(routePushes().single, contains('"path":"/file/$fileId"'));
    expect(find.byType(SnackBar), findsNothing);
  });

  testWidgets('an_answer_after_a_household_switch_opens_nothing', (
    tester,
  ) async {
    server.objects[cabinId] = {};
    await openShell(tester);
    await mountFiles(tester);
    final gate = server.holdNextResolve = Completer<void>();

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    await switchToCabin(tester);
    gate.complete();
    await settle(tester);
    await idle(tester);

    expect(routePushes(), isEmpty);
    expect(find.text('Switched to Cabin'), findsOneWidget);
    // Nothing waits behind it either.
    tester
        .state<ScaffoldMessengerState>(find.byType(ScaffoldMessenger))
        .removeCurrentSnackBar();
    await tester.pump();
    expect(find.byType(SnackBar), findsNothing);
  });

  testWidgets(
    'a_link_that_arrives_during_a_switch_is_checked_in_the_new_household',
    (tester) async {
      server.objects[cabinId] = {};
      await openShell(tester);
      await mountFiles(tester);

      await switchToCabin(tester);
      await deliver(tester, folderLink);

      expect(server.resolves.single.household, cabinId);
      expect(notice("isn't available in Cabin"), findsOneWidget);
      expect(routePushes(), isEmpty);
    },
  );

  testWidgets('an_answer_after_sign_out_opens_nothing', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final gate = server.holdNextResolve = Completer<void>();

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Sign out').evaluate().isNotEmpty,
    );
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    gate.complete();
    await settle(tester);
    await idle(tester);

    expect(routePushes(), isEmpty);
    expect(links.offer(folderLink), isTrue, reason: 'nothing is held back');
  });

  testWidgets('an_answer_after_the_shell_closed_opens_nothing', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final gate = server.holdNextResolve = Completer<void>();

    links.offer(folderLink);
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    await tester.pumpWidget(const SizedBox.shrink());
    gate.complete();
    await settle(tester);

    expect(routePushes(), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a_link_that_waited_too_long_opens_nothing', (tester) async {
    links.offer(folderLink);
    clock = clock.add(const Duration(seconds: 61));

    await openShell(tester);
    await idle(tester);

    expect(server.resolves, isEmpty);
    expect(server.manifestReads.where((h) => h == homeId), isNotEmpty);
    expect(
      platform.controllers
          .whereType<HostController>()
          .expand((c) => c.scripts)
          .where((s) => s.contains('"route"')),
      isEmpty,
    );
    expect(find.byType(SnackBar), findsNothing);
  });

  group('a_malformed_link_is_told_without_its_text', () {
    for (final (name, link) in [
      ('another_path', 'dev.stube.general:/close?url=secret-token-1'),
      ('two_urls', 'dev.stube.general:/open?url=secret-token-2&url=x'),
      ('a_host', 'dev.stube.general://open?url=secret-token-3'),
    ]) {
      testWidgets(name, (tester) async {
        await openShell(tester);
        final manifests = server.manifestReads.length;

        await deliver(tester, link);

        expect(notice(const EnglishHubTexts().linkNotForHub), findsOneWidget);
        expect(
          find.byWidgetPredicate(
            (w) => w is Text && (w.data ?? '').contains('secret-token'),
          ),
          findsNothing,
        );
        expect(server.manifestReads, hasLength(manifests));
        expect(server.resolves, isEmpty);
      });
    }
  });

  testWidgets('a_link_is_told_not_logged_or_read_from_the_clipboard', (
    tester,
  ) async {
    final logged = <String>[];
    final clipboard = <String>[];
    final printer = debugPrint;
    debugPrint = (message, {wrapWidth}) => logged.add(message ?? '');
    addTearDown(() => debugPrint = printer);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.getData') clipboard.add(call.method);
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await openShell(tester);
    await mountFiles(tester);

    await deliver(tester, folderLink);
    await deliver(tester, scheme('https://other.example.net/x?token=hunter2'));

    expect(clipboard, isEmpty);
    expect(
      logged.where((l) => l.contains('hunter2') || l.contains(folderId)),
      isEmpty,
    );
  });

  group('universal link', () {
    final folderUrl = '$home/app/files/folder/$folderId';
    final fileUrl = '$home/app/files/file/$fileId';
    const photoUrl =
        '$home/app/photos/photo/stube:photos:photo:0190aa00-0000-7000-8000-000000000003';
    const otherServerUrl = 'https://other.example.net/app/photos/photo/1';

    testWidgets('a_cold_link_waits_for_the_modules_then_opens_the_folder', (
      tester,
    ) async {
      links.offer(folderUrl);
      await openShell(tester);
      await mountFiles(tester);
      await settle(
        tester,
        done: () =>
            page().pages.any((p) => p.html.contains('/folder/$folderId')),
      );

      expect(page().pages.single.html, contains('/folder/$folderId'));
      expect(server.resolves.single.ids, [folderId]);
      expect(server.resolves.single.household, homeId);
      expect(launched, isEmpty, reason: 'nothing went to the browser');
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets('a_warm_link_closes_settings_screens_and_opens_the_file', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      await openModulesScreen(tester);

      await deliver(tester, fileUrl);

      expect(find.widgetWithText(AppBar, 'Modules'), findsNothing);
      expect(routePushes().last, contains('"path":"/file/$fileId"'));
      expect(launched, isEmpty);
    });

    testWidgets('a_route_hub_does_not_handle_goes_to_the_browser_as_it_is', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;

      await deliver(tester, photoUrl);
      await deliver(tester, '$home/app/files/trash?sort=name');

      expect(launched, [
        Uri.parse(photoUrl),
        Uri.parse('$home/app/files/trash?sort=name'),
      ]);
      expect(
        server.manifestReads,
        hasLength(manifests),
        reason: 'no token sent',
      );
      expect(server.resolves, isEmpty);
      expect(routePushes(), isEmpty);
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets('another_server_goes_to_its_own_page_and_never_to_files', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;

      await deliver(
        tester,
        'https://other.example.net/app/files/folder/$folderId',
      );
      await deliver(tester, otherServerUrl);

      expect(launched, [
        Uri.parse('https://other.example.net/app/files/folder/$folderId'),
        Uri.parse(otherServerUrl),
      ]);
      expect(server.manifestReads, hasLength(manifests));
      expect(server.resolves, isEmpty, reason: 'not even to us');
      expect(routePushes(), isEmpty);
    });

    testWidgets('a_server_whose_files_cannot_open_the_route_hands_it_on', (
      tester,
    ) async {
      server.filesBundleContract = null;
      await openShell(tester);

      await deliver(tester, folderUrl);

      expect(launched, [Uri.parse(folderUrl)]);
      expect(server.resolves, isEmpty);
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets('an_app_that_does_not_host_files_hands_a_files_link_on', (
      tester,
    ) async {
      await openShell(tester, hosted: false);
      final manifests = server.manifestReads.length;

      await deliver(tester, folderUrl);

      expect(launched, [Uri.parse(folderUrl)]);
      expect(server.manifestReads, hasLength(manifests));
    });

    testWidgets('a_browser_that_refuses_is_told', (tester) async {
      browserAccepts = false;
      await openShell(tester);
      await mountFiles(tester);

      await deliver(tester, photoUrl);

      expect(notice("Couldn't open that link in the browser"), findsOneWidget);
      expect(routePushes(), isEmpty);
    });

    testWidgets('a_link_the_system_sends_straight_back_is_not_opened_again', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);

      await deliver(tester, photoUrl);
      await deliver(tester, photoUrl);

      expect(launched, [Uri.parse(photoUrl)], reason: 'no loop');

      clock = clock.add(const Duration(seconds: 11));
      await deliver(tester, photoUrl);
      expect(launched, hasLength(2), reason: 'the person opened it again');
    });

    testWidgets('a_denied_session_is_told_and_not_sent_to_the_browser', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      server.filesAuthorized = false;

      await deliver(tester, folderUrl);

      expect(notice("You don't have access to Files"), findsOneWidget);
      expect(launched, isEmpty);
      expect(server.resolves, isEmpty, reason: 'denied before any lookup');
      expect(routePushes(), isEmpty);
    });

    testWidgets('a_folder_the_household_cannot_see_is_told_not_sent_on', (
      tester,
    ) async {
      server.objects[homeId] = {};
      await openShell(tester);
      await mountFiles(tester);

      await deliver(tester, folderUrl);

      expect(notice("isn't available in Flat"), findsOneWidget);
      expect(launched, isEmpty);
      expect(routePushes(), isEmpty);
    });

    testWidgets('a_refused_or_failing_lookup_is_told_not_sent_on', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);

      server.resolveStatus = 403;
      await deliver(tester, folderUrl);
      expect(notice("You don't have access to Files"), findsOneWidget);

      server.resolveStatus = 503;
      await deliver(tester, fileUrl);
      expect(notice("Couldn't check that link"), findsOneWidget);

      expect(launched, isEmpty);
      expect(routePushes(), isEmpty);
    });

    testWidgets('files_turned_off_is_told_not_sent_on', (tester) async {
      server.modules[homeId] = [
        navModule('recipes', 'Recipes', icon: 'file-text'),
      ];
      await openShell(tester);

      await deliver(tester, folderUrl);

      expect(notice("Files isn't turned on"), findsOneWidget);
      expect(launched, isEmpty);
    });

    for (final (name, link) in [
      (
        'a_sign_in_in_the_address',
        'https://me:secret-token-1@home.example.org/app/files/folder/$folderId',
      ),
      (
        'a_plain_http_address',
        'http://home.example.org/app/files/folder/$folderId',
      ),
      ('another_port', 'https://home.example.org:8443/app/photos/1'),
      (
        'the_sign_in_callback',
        'https://home.example.org/oauth/app-callback/general?code=secret-token-2&state=s',
      ),
      ('whitespace', 'https://home.example.org/app/photos/1 secret-token-3'),
    ]) {
      testWidgets('a_link_with_${name}_is_refused_unread', (tester) async {
        await openShell(tester);
        final manifests = server.manifestReads.length;

        await deliver(tester, link);

        expect(notice(const EnglishHubTexts().linkNotForHub), findsOneWidget);
        expect(
          find.byWidgetPredicate(
            (w) => w is Text && (w.data ?? '').contains('secret-token'),
          ),
          findsNothing,
        );
        expect(launched, isEmpty);
        expect(server.manifestReads, hasLength(manifests));
        expect(server.resolves, isEmpty);
      });
    }

    testWidgets('a_link_that_waited_too_long_opens_nothing', (tester) async {
      links
        ..offer(folderUrl)
        ..offer(photoUrl);
      clock = clock.add(const Duration(seconds: 61));

      await openShell(tester);
      await idle(tester);

      expect(launched, isEmpty);
      expect(server.resolves, isEmpty);
    });

    testWidgets('an_answer_after_a_household_switch_opens_nothing', (
      tester,
    ) async {
      server.objects[cabinId] = {};
      await openShell(tester);
      await mountFiles(tester);
      final gate = server.holdNextResolve = Completer<void>();

      links.offer(folderUrl);
      await settleOrFail(
        tester,
        done: () => server.resolves.isNotEmpty,
        what: 'the link to be resolved',
      );
      await switchToCabin(tester);
      gate.complete();
      await settle(tester);
      await idle(tester);

      expect(routePushes(), isEmpty);
      expect(launched, isEmpty);
      expect(find.text('Switched to Cabin'), findsOneWidget);
      // Nothing waits behind it either.
      tester
          .state<ScaffoldMessengerState>(find.byType(ScaffoldMessenger))
          .removeCurrentSnackBar();
      await tester.pump();
      expect(find.byType(SnackBar), findsNothing);
    });

    testWidgets('an_answer_after_sign_out_sends_nothing_to_the_browser', (
      tester,
    ) async {
      server.filesBundleContract = '^1';
      await openShell(tester);
      await mountFiles(tester);
      final gate = server.holdNextResolve = Completer<void>();

      links.offer(folderUrl);
      await settleOrFail(
        tester,
        done: () => server.resolves.isNotEmpty,
        what: 'the link to be resolved',
      );
      await chooseSettings(tester);
      await settle(
        tester,
        done: () => find.text('Sign out').evaluate().isNotEmpty,
      );
      await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
      await idle(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settle(tester, done: () => signedOut.isNotEmpty);
      gate.complete();
      await settle(tester);
      await idle(tester);

      expect(routePushes(), isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('a_link_is_not_logged_or_read_from_the_clipboard', (
      tester,
    ) async {
      final logged = <String>[];
      final clipboard = <String>[];
      final printer = debugPrint;
      debugPrint = (message, {wrapWidth}) => logged.add(message ?? '');
      addTearDown(() => debugPrint = printer);
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.getData') clipboard.add(call.method);
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      await openShell(tester);
      await mountFiles(tester);

      await deliver(tester, folderUrl);
      await deliver(tester, '$home/app/photos/1?token=hunter2');

      expect(clipboard, isEmpty);
      expect(
        logged.where((l) => l.contains('hunter2') || l.contains(folderId)),
        isEmpty,
      );
    });
  });

  test('the_sign_in_callback_is_not_a_private_link', () {
    // The sign-in scheme and the link scheme share nothing: a callback is never
    // read as a link to open, and a private link is never a sign-in callback.
    const callback = 'dev.stube.general.auth:/oauth/callback?code=c&state=s';
    expect(PrivateLink.webUrl(callback), isNull);
    expect(
      FilesLink.parse(
        PrivateLink.webUrl(scheme(callback))!,
        Uri.parse('https://stube.58lab.org'),
      ).$1,
      isNull,
      reason: 'even wrapped in a private link it opens no Files page',
    );
  });

  testWidgets('a_refused_link_is_explained_in_german', (tester) async {
    await openShell(tester, language: StubeLanguage.german);
    await deliver(tester, 'dev.stube.general:/close?url=secret');
    expect(notice(const GermanHubTexts().linkNotForHub), findsOneWidget);
  });
}

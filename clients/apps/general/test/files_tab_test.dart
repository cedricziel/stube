import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_file_dialog/flutter_file_dialog.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/app_root.dart' show generalOAuthApp;
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/web_module_mount.dart';
import 'package:general/modules_index.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/platform_save_dialog.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

/// The person's path into hosted Files, from the real shell with a fake server and a fake
/// webview platform. The fakes stand where the network and the platform web view are: the
/// handoff, the manifest, the host and its bridge, the page's messages and the app's reaction to
/// them are the real code.
void main() {
  late Phone phone;
  late HouseholdServer server;
  late HostWebViewPlatform platform;
  late FakeCookieStore cookies;
  late WebSessionCleanup cleanup;
  late AccountSession session;
  late AccountSessions sessions;
  late List<Uri> launched;
  late HostPageAssets assets;
  late Directory cache;
  late List<({String name, String body})> saved;
  var dialogSaves = true;
  final signedOut = <String?>[];
  var signInAgain = 0;

  final offered = <SaveFileDialogParams>[];
  setUp(() async {
    offered.clear();
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    phone = await Phone.create();
    server = HouseholdServer();
    server.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];
    server.modules[cabinId] = [navModule('files', 'Files', icon: 'folder')];
    cookies = FakeCookieStore();
    cleanup = WebSessionCleanup(cookies);
    final signedIn = await signInTo(
      phone,
      server.client,
      hooks: cleanup.hooks,
      signOutLockTimeout: const Duration(milliseconds: 150),
    );
    session = signedIn.session;
    sessions = signedIn.sessions;
    launched = [];
    cache = Directory.systemTemp.createTempSync('general-save-test-');
    saved = [];
    dialogSaves = true;
    signedOut.clear();
    signInAgain = 0;
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
  });

  tearDown(() async {
    await phone.dispose();
    cache.deleteSync(recursive: true);
  });

  /// The real platform wrapper over a fake sheet: the person's choice is [dialogSaves], and the
  /// scratch files live under [cache].
  PlatformSaveDialog saveSheet() => PlatformSaveDialog(
    cacheDirectory: () async => cache,
    showDialog: (SaveFileDialogParams params) async {
      offered.add(params);
      final source = File(params.sourceFilePath!);

      final name = source.uri.pathSegments.last;
      saved.add((name: name, body: source.readAsStringSync(encoding: latin1)));
      return dialogSaves ? '/chosen/$name' : null;
    },
  );

  Future<void> open(
    WidgetTester tester, {
    bool dark = false,
    StubeLanguage? chosen,
    Future<HostPageAssets> Function()? loadHostPage,
    SaveDialog? saveDialog,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        darkTheme: StubeTheme.dark(),
        themeMode: dark ? ThemeMode.dark : ThemeMode.light,
        builder: (context, child) => StubeLanguageScope(
          language: chosen ?? StubeLanguage.english,
          chosen: chosen,
          child: child!,
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: cleanup,
          loadHostPage: loadHostPage ?? () async => assets,
          saveDialog: saveDialog,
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
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);
  }

  /// Lets short animations run. Not `pumpAndSettle`: a loading spinner would run the clock past
  /// the host's mount timeout.
  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  HostController page() => platform.page;

  /// The page of a mount that ended is gone, and nothing else can take its place.
  Future<void> pageHasEnded(HostController gone) async {
    expect(gone.shown, ModuleWebViewHandoff.blankPage);
    for (final url in [
      'about:blank',
      'https://home.example.org/',
      'https://home.example.org/app/files',
      'https://example.com/',
    ]) {
      expect(
        await gone.delegate.navigate(url),
        NavigationDecision.prevent,
        reason: url,
      );
    }
  }

  /// What a page that is no longer the app's still posts reaches nobody.
  Future<void> lateMessageShowsNothing(
    WidgetTester tester,
    HostController gone,
  ) async {
    gone.post(
      bridgeChannelName,
      jsonEncode({
        'id': 9,
        'method': 'toast',
        'args': {'message': 'Late message', 'kind': 'info'},
      }),
    );
    await tester.pump();
    expect(find.text('Late message'), findsNothing);
  }

  bool pageLoaded() =>
      platform.controllers.isNotEmpty &&
      page().pages.any((p) => p.baseUrl != null);

  Future<void> waitForPage(WidgetTester tester) =>
      settle(tester, done: pageLoaded);

  void post(String method, Map<String, Object?> args, {int id = 1}) =>
      page().post(
        bridgeChannelName,
        jsonEncode({'id': id, 'method': method, 'args': args}),
      );

  /// The page confirms the web session and mounts the bundle, as `host.js` does.
  Future<void> mountFiles(
    WidgetTester tester, {
    String? household,
    String? account,
  }) async {
    await waitForPage(tester);
    post('session.verify', {
      'accountId': account ?? subject,
      'householdId': household ?? homeId,
    });
    post('ready', {'route': '/'}, id: 2);
    await settle(
      tester,
      done: () => find.textContaining('Opening Files').evaluate().isEmpty,
    );
    await idle(tester);
  }

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  Future<void> openSettings(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Household').evaluate().isNotEmpty,
    );
    await idle(tester);
  }

  testWidgets('Mac Settings opens the checked copy page', (tester) async {
    await open(tester);
    await openSettings(tester);
    final tile = find.text('Checked folder copy');
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, 'Checked folder copy'), findsOneWidget);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  Future<void> openFiles(WidgetTester tester) async {
    await tester.tap(inBar('Files'));
    await idle(tester);
  }

  String nameOfRow(WidgetTester tester, Element line) {
    final row = find.ancestor(
      of: find.byWidget(line.widget),
      matching: find.byType(ModuleBrowserRow),
    );
    return ModuleBrowserRow.nameOf(
      tester.widget<ModuleBrowserRow>(row.first).module,
    );
  }

  /// Settings → Modules: each module's "Mode · Version" line, by the module's name.
  Future<Map<String, String>> modes(WidgetTester tester) async {
    await openSettings(tester);
    await tester.tap(find.text('Modules'));
    await idle(tester);
    return {
      for (final element in find.textContaining(' · Version').evaluate())
        nameOfRow(tester, element): (element.widget as Text).data!,
    };
  }

  Future<void> closeModules(WidgetTester tester) async {
    await tester.pageBack();
    await idle(tester);
  }

  bool opened() =>
      find.byKey(const ValueKey('fake-webview')).evaluate().isNotEmpty;

  testWidgets('calendar opens inside Hub without launching a browser', (
    tester,
  ) async {
    expect(generalOAuthApp.modules, contains('calendar'));
    server.modules[homeId] = [
      navModule('calendar', 'Calendar', icon: 'calendar'),
      navModule('files', 'Files', icon: 'folder'),
    ];
    server.extraManifestModules.add({
      'id': 'calendar',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Calendar', 'icon': 'calendar'},
        'routes': ['/calendar/agenda'],
        'open_with': <Object>[],
      },
      'bundle': {
        'entry': '/ui/modules/calendar/index.js',
        'css': <String>[],
        'contract': '^1.3',
        'runtime': 'shared',
        'windows': {'multi': false},
        'backgrounds': <Object>[],
        'accepts': <String>[],
      },
      'content_reads': <String>[],
    });
    await open(tester);
    await tester.tap(inBar('Calendar'));
    final hosts = platform.controllers.whereType<HostController>();
    await settleOrFail(
      tester,
      done: () =>
          hosts.length == 2 &&
          hosts.every((host) => host.pages.any((page) => page.baseUrl != null)),
      what: 'both hosted apps',
    );
    final calendar = hosts.singleWhere(
      (host) => host.pages.last.html.contains('/ui/modules/calendar/index.js'),
    );
    for (final host in hosts) {
      host.post(
        bridgeChannelName,
        jsonEncode({
          'id': 1,
          'method': 'session.verify',
          'args': {'accountId': subject, 'householdId': homeId},
        }),
      );
      host.post(
        bridgeChannelName,
        jsonEncode({
          'id': 2,
          'method': 'ready',
          'args': {'route': '/'},
        }),
      );
    }
    await idle(tester);
    expect(opened(), isTrue);
    await tester.tap(inBar('Files'));
    await idle(tester);
    await tester.tap(inBar('Calendar'));
    await idle(tester);
    expect(platform.controllers, hasLength(2));
    expect(calendar.pages.last.html, contains('/ui/modules/calendar/index.js'));
    expect(opened(), isTrue);
    expect(launched, isEmpty);
  });

  testWidgets('notes_opens_inside_hub', (tester) async {
    final files = navModule('files', 'Files', icon: 'folder');
    (files['surface']! as Map<String, Object?>)['apps'] = [notesApp];
    server.modules[homeId] = [files];
    server.extraManifestModules.add({
      'id': 'notes',
      'app_of': 'files',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Notes', 'icon': 'file-text'},
        'routes': ['/notes'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': {
        'entry': '/ui/modules/files/index.js',
        'css': <String>[],
        'contract': '^1.3',
        'runtime': 'shared',
        'windows': {'multi': false},
        'backgrounds': <Object>[],
        'accepts': <String>[],
      },
      'content_reads': <String>[],
    });
    await open(tester);
    await tester.tap(inBar('Notes'));
    bool isNotes(HostController host) =>
        host.pages.any((page) => page.html.contains('"id":"notes"'));
    final hosts = platform.controllers.whereType<HostController>();
    await settleOrFail(
      tester,
      done: () => hosts.any(isNotes),
      what: 'Notes in its own page',
    );
    hosts.firstWhere(isNotes)
      ..post(
        bridgeChannelName,
        jsonEncode({
          'id': 1,
          'method': 'session.verify',
          'args': {'accountId': subject, 'householdId': homeId},
        }),
      )
      ..post(
        bridgeChannelName,
        jsonEncode({
          'id': 2,
          'method': 'ready',
          'args': {'route': '/'},
        }),
      );
    await idle(tester);
    expect(opened(), isTrue);
    expect(launched, isEmpty);
  });

  testWidgets('contacts_open_inside_hub', (tester) async {
    expect(generalOAuthApp.modules, contains('contacts'));
    server.modules[homeId] = [
      navModule('contacts', 'Contacts', icon: 'user'),
      navModule('files', 'Files', icon: 'folder'),
    ];
    server.extraManifestModules.add({
      'id': 'contacts',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Contacts', 'icon': 'user'},
        'routes': ['/contacts/cards'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': {
        'entry': '/ui/modules/contacts/index.js',
        'css': <String>[],
        'contract': '^1',
        'runtime': 'shared',
        'windows': {'multi': false},
        'backgrounds': <Object>[],
        'accepts': <String>[],
      },
      'content_reads': <String>[],
    });
    await open(tester);
    final pages = platform.controllers.cast<HostController>();
    await settleOrFail(
      tester,
      done: () =>
          pages.length == 2 &&
          pages.every((p) => p.pages.any((page) => page.baseUrl != null)),
      what: 'both hosted modules',
    );
    for (final host in pages) {
      host.post(
        bridgeChannelName,
        jsonEncode({
          'id': 1,
          'method': 'session.verify',
          'args': {'accountId': subject, 'householdId': homeId},
        }),
      );
      host.post(
        bridgeChannelName,
        jsonEncode({
          'id': 2,
          'method': 'ready',
          'args': {'route': '/'},
        }),
      );
    }
    await idle(tester);
    final contacts = pages.singleWhere(
      (p) => p.pages.last.html.contains('/ui/modules/contacts/index.js'),
    );
    final count = contacts.pages.length;
    for (final tab in ['Contacts', 'Files', 'Contacts']) {
      await tester.tap(inBar(tab));
      await idle(tester);
      expect(opened(), isTrue);
      expect(find.textContaining('Opening $tab'), findsNothing);
    }
    expect(contacts.pages, hasLength(count));
    expect(launched, isEmpty);
    expect(server.handoffs, [homeId, homeId]);
  });

  testWidgets('files_tab_mounts_the_real_bundle_for_the_verified_session', (
    tester,
  ) async {
    await open(tester);
    await waitForPage(tester);

    expect(find.textContaining('Opening Files'), findsOneWidget);
    expect(server.handoffs, [
      homeId,
    ], reason: 'one code, for the active household');
    expect(server.manifestReads, [homeId]);
    expect(page().pages.last.baseUrl, '$home/');

    await mountFiles(tester);

    expect(opened(), isTrue);
    expect(find.textContaining('Opening Files'), findsNothing);
    expect(page().pages.last.html, contains('"scheme":"light"'));
    expect(page().pages.last.html, contains('"route":"/"'));
    expect(cookies.clears, 0, reason: 'opening Files wipes nothing');
  });

  testWidgets('files_webview_stays_mounted_across_tab_changes', (tester) async {
    await open(tester);
    await mountFiles(tester);

    await tester.tap(inBar('Recipes'));
    await idle(tester);
    expect(opened(), isFalse, reason: 'Files is hidden while Recipes is open');
    await openFiles(tester);

    expect(opened(), isTrue);
    expect(find.textContaining('Opening Files'), findsNothing);
    expect(platform.controllers, hasLength(1), reason: 'no second webview');
    expect(server.handoffs, [homeId], reason: 'no second web session');
    expect(page().pages.where((p) => p.baseUrl != null), hasLength(1));
  });

  testWidgets('files_tab_opens_in_the_chosen_language', (tester) async {
    await open(tester, chosen: StubeLanguage.germanFormal);
    await openFiles(tester);
    await waitForPage(tester);

    expect(page().pages.last.html, contains('"locale":"de-x-formal"'));
  });

  testWidgets('files_tab_keeps_the_phones_region_without_a_choice', (
    tester,
  ) async {
    tester.platformDispatcher.localesTestValue = const [Locale('en', 'GB')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await open(tester);
    await openFiles(tester);
    await waitForPage(tester);

    expect(page().pages.last.html, contains('"locale":"en-GB"'));
  });

  testWidgets('files_tab_follows_the_apps_theme', (tester) async {
    await open(tester, dark: true);
    await waitForPage(tester);

    expect(page().pages.last.html, contains('"scheme":"dark"'));
  });

  void setTextSize(WidgetTester tester, double scale) {
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  testWidgets('files_follows_the_text_size_of_an_iphone', (tester) async {
    setTextSize(tester, 1.5);
    await open(tester);
    await mountFiles(tester);
    expect(page().pages.last.html, contains('"textScale":1.5'));

    // The open page hears of a change, with no second page or web session.
    final loads = page().pages.length;
    setTextSize(tester, 1);
    await idle(tester);
    expect(
      page().scripts.lastWhere((s) => s.contains('Push("theme"')),
      contains('"textScale":1.0'),
    );
    expect(page().pages, hasLength(loads));
    expect(server.handoffs, [homeId]);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('files_keeps_still_when_an_iphone_reduces_motion', (
    tester,
  ) async {
    await open(tester);
    await mountFiles(tester);
    expect(page().pages.last.html, contains('"reducedMotion":false'));

    final loads = page().pages.length;
    // An iPhone reports its Reduce Motion apart from disabled animations.
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(reduceMotion: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    await idle(tester);
    expect(
      page().scripts.lastWhere((s) => s.contains('Push("theme"')),
      contains('"reducedMotion":true'),
    );
    expect(page().pages, hasLength(loads));
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('files_keeps_its_text_size_on_android', (tester) async {
    setTextSize(tester, 1.5);
    await open(tester);
    await mountFiles(tester);
    expect(page().pages.last.html, isNot(contains('"textScale"')));
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets('files_tab_shows_a_toast_from_files', (tester) async {
    await open(tester);
    await mountFiles(tester);

    post('toast', {
      'message': 'report.pdf could not be opened.',
      'kind': 'error',
    });
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 200));

    expect(find.text('report.pdf could not be opened.'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Error: report.pdf could not be opened.'),
      findsOneWidget,
    );
  });

  testWidgets('files_tab_opens_links_in_the_platform_browser', (tester) async {
    await open(tester);
    await mountFiles(tester);

    final stays = await page().delegate.navigate(
      'https://elsewhere.example.net/docs',
    );
    await tester.pump();

    expect(stays, NavigationDecision.prevent);
    expect(launched, [Uri.parse('https://elsewhere.example.net/docs')]);
  });

  testWidgets('files_tab_retries_after_a_failed_handoff', (tester) async {
    server.handoffStatus = 503;
    await open(tester);
    await settle(
      tester,
      done: () => find.text("Files couldn't be opened").evaluate().isNotEmpty,
    );

    expect(find.text('Try again'), findsOneWidget);
    expect(find.text('Open in browser'), findsOneWidget);
    expect(
      pageLoaded(),
      isFalse,
      reason: 'nothing loaded without a web session',
    );

    server.handoffStatus = null;
    await tester.tap(find.text('Try again'));
    await tester.pump();
    await mountFiles(tester);

    expect(opened(), isTrue);
    expect(server.handoffs, [homeId]);
  });

  testWidgets('a_page_that_cannot_open_says_so_in_german', (tester) async {
    server.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder', german: 'Dateien'),
    ];
    server.handoffStatus = 503;
    await open(tester, chosen: StubeLanguage.german);
    await settle(
      tester,
      done: () => find
          .text('Die App Dateien konnte nicht geöffnet werden')
          .evaluate()
          .isNotEmpty,
    );

    expect(
      [
        for (final text in tester.widgetList<Text>(find.byType(Text)))
          text.data,
      ],
      unorderedEquals([
        'Die App Dateien konnte nicht geöffnet werden',
        'Prüfe deine Verbindung und versuche es noch einmal.',
        'Noch einmal versuchen',
        'Im Browser öffnen',
        'Start',
        'Dateien',
        'Einstellungen',
      ]),
    );
  });

  testWidgets('a_page_that_cannot_open_has_the_background_of_hub', (
    tester,
  ) async {
    server.filesAuthorized = false;
    await open(tester);
    await settle(
      tester,
      done: () => find.text('No access to Files').evaluate().isNotEmpty,
    );
    final page = tester.element(find.text('No access to Files'));
    expect(Material.of(page).color, Theme.of(page).scaffoldBackgroundColor);
  });

  testWidgets('files_tab_denied_loads_nothing_and_offers_no_browser', (
    tester,
  ) async {
    server.filesAuthorized = false;
    await open(tester);
    await settle(
      tester,
      done: () => find.text('No access to Files').evaluate().isNotEmpty,
    );

    expect(find.textContaining("don't have access to Files"), findsOneWidget);
    expect(find.text('Open in browser'), findsNothing);
    expect(pageLoaded(), isFalse);
    expect(page().pages.where((p) => p.baseUrl != null), isEmpty);
  });

  testWidgets('files_tab_session_of_another_household_loads_nothing', (
    tester,
  ) async {
    await open(tester);
    await waitForPage(tester);

    post('session.verify', {'accountId': subject, 'householdId': cabinId});
    post('failed', {'code': 'session-mismatch', 'message': 'not yours'}, id: 2);
    await settle(
      tester,
      done: () => find.text("Files wasn't opened").evaluate().isNotEmpty,
    );

    expect(find.textContaining('another account or household'), findsOneWidget);
    expect(find.text('Open in browser'), findsNothing);
    expect(cookies.clears, 1, reason: 'the foreign web session is ended');
    expect(page().html.last, ModuleWebViewHandoff.blankPage);

    // A page that skips the verdict cannot mount either.
    post('ready', {'route': '/'}, id: 2);
    await tester.pump();
    expect(opened(), isTrue);
    expect(find.text("Files wasn't opened"), findsOneWidget);
  });

  testWidgets(
    'unsupported_files_bundle_offers_open_in_browser_and_settings_says_browser',
    (tester) async {
      server.filesBundleContract = null;
      await open(tester);
      await settle(
        tester,
        done: () =>
            find.textContaining("isn't available").evaluate().isNotEmpty,
      );

      expect(pageLoaded(), isFalse);
      expect(find.text('Open in browser'), findsOneWidget);
      await tester.tap(find.text('Open in browser'));
      await tester.pump();
      expect(launched, [Uri.parse('$home/app/files')]);

      final labels = await modes(tester);
      expect(labels['Files'], 'Browser · Version 0.1.0');
    },
  );

  testWidgets('a_bundle_that_needs_a_newer_app_is_not_loaded', (tester) async {
    server.filesBundleContract = '^2';
    await open(tester);
    await settle(
      tester,
      done: () =>
          find.textContaining('needs a newer app').evaluate().isNotEmpty,
    );

    expect(find.text('Open in browser'), findsOneWidget);
    expect(pageLoaded(), isFalse);
  });

  testWidgets('modules_returns_to_files_without_reloading', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final original = page();
    post('navigate', {'path': '/docs', 'replace': false}, id: 3);
    await modes(tester);
    expect(find.text('Open in Hub'), findsOneWidget);
    expect(find.text('Open in browser'), findsWidgets);
    final scripts = original.scripts.length;
    final loads = original.html.length;
    await tester.tap(find.text('Open in Hub'));
    await idle(tester);
    expect(opened(), isTrue);
    expect(platform.controllers, hasLength(1));
    expect(original.html, hasLength(loads));
    expect(original.scripts, hasLength(scripts));
    expect(launched, isEmpty);
  });

  testWidgets('submit_module_filter_returns_to_files', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final original = page();
    post('navigate', {'path': '/docs', 'replace': false}, id: 3);
    await modes(tester);
    final loads = original.html.length;
    final scripts = original.scripts.length;
    final field = find.byType(TextField);
    for (final query in ['  ', 'es', 'missing', 'Recipes']) {
      await tester.enterText(field, query);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await idle(tester);
      expect(find.byType(ModulesIndex), findsOneWidget);
      expect(launched, isEmpty);
    }
    await tester.enterText(field, '  FiL ');
    await tester.pump();
    expect(tester.widget<TextField>(field).textInputAction, TextInputAction.go);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await idle(tester);
    expect(opened(), isTrue);
    expect(page(), same(original));
    expect(original.html, hasLength(loads));
    expect(original.scripts, hasLength(scripts));
    expect(launched, isEmpty);
  });

  testWidgets('stale_module_filter_cannot_reopen_files', (tester) async {
    await open(tester);
    await mountFiles(tester);
    await modes(tester);
    final field = find.byType(TextField);
    await tester.enterText(field, 'files');
    await tester.pump();
    final submit = tester.widget<TextField>(field).onSubmitted!;
    server.modules[homeId] = [
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];
    await tester.tap(find.byTooltip('Refresh apps'));
    await settle(
      tester,
      done: () => find.text('No matching modules').evaluate().isNotEmpty,
    );
    submit('files');
    await idle(tester);
    expect(find.byType(ModulesIndex), findsOneWidget);
    expect(launched, isEmpty);
  });

  testWidgets('modules_cannot_reopen_disabled_files', (tester) async {
    await open(tester);
    await mountFiles(tester);
    await modes(tester);
    final action = tester
        .widget<TextButton>(find.widgetWithText(TextButton, 'Open in Hub'))
        .onPressed!;
    server.modules[homeId] = [
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];
    await tester.tap(find.byTooltip('Refresh apps'));
    await settle(tester, done: () => find.text('Files').evaluate().isEmpty);
    expect(find.text('Open in Hub'), findsNothing);
    action();
    await idle(tester);
    expect(find.byType(ModulesIndex), findsOneWidget);
    expect(launched, isEmpty);
  });

  testWidgets('settings_says_web_only_while_files_is_mounted', (tester) async {
    await open(tester);
    await waitForPage(tester);

    var labels = await modes(tester);
    expect(
      labels['Files'],
      'Browser · Version 0.1.0',
      reason: 'not mounted yet',
    );
    expect(labels['Recipes'], 'Browser · Version 0.1.0');
    await closeModules(tester);

    await openFiles(tester);
    await mountFiles(tester);
    labels = await modes(tester);
    expect(labels['Files'], 'Web · Version 0.1.0');
    expect(labels['Recipes'], 'Browser · Version 0.1.0');
  });

  testWidgets('cleanup_that_cannot_finish_loads_nothing_until_it_does', (
    tester,
  ) async {
    cookies.failures = 2;
    await tester.runAsync(cleanup.clear);
    expect(cleanup.pending, isTrue);

    // Two clears are asked for: the shell's own settle on opening and the mount's.
    cookies.failures = 4;
    await open(tester);
    await settle(
      tester,
      done: () => find.text("Files wasn't opened").evaluate().isNotEmpty,
    );

    expect(find.textContaining("couldn't be removed"), findsOneWidget);
    expect(server.handoffs, isEmpty, reason: 'no web session opens first');
    expect(platform.controllers, isEmpty);

    cookies.failures = 0;
    await tester.tap(find.text('Try again'));
    await tester.pump();
    await mountFiles(tester);

    expect(opened(), isTrue);
    expect(cleanup.pending, isFalse);
    expect(server.handoffs, [homeId]);
  });

  testWidgets('a_token_without_a_household_mounts_nothing', (tester) async {
    final bare = (await tester.runAsync(() async {
      final claims = base64Url
          .encode(utf8.encode(jsonEncode({'sub': subject})))
          .replaceAll('=', '');
      final result = await sessions.adopt(
        serverAt(home),
        SignInSucceeded(
          tokens: TokenSet(
            accessToken: 'e30.$claims.sig',
            refreshToken: refreshToken,
            expiresAt: DateTime.now().add(const Duration(hours: 1)),
            scopes: const ['openid', 'core:read'],
          ),
          account: SignedInAccount(
            subject: subject,
            sessionId: 'session-1',
            name: 'Alex',
          ),
        ),
      );
      return (result as SessionAdopted).session;
    }))!;
    expect(bare.tokens.household, isNull);
    final mount = WebModuleMount(
      moduleId: 'files',
      session: bare,
      httpClient: server.client,
      webSession: cleanup,
      loadHostPage: () async => assets,
      openLink: (_) async => true,
      onToast: (_, _) {},
      onAuthenticationFailure: (_) async {},
    );

    await tester.runAsync(mount.start);

    expect(mount.phase, WebMountPhase.unavailable);
    expect(platform.controllers, isEmpty);
    expect(server.handoffs, isEmpty);
  });

  testWidgets('sign_out_ends_and_blanks_files_and_clears_the_store_once', (
    tester,
  ) async {
    await open(tester);
    await mountFiles(tester);
    final files = page();
    expect(
      files.html.where((h) => h == ModuleWebViewHandoff.blankPage),
      isEmpty,
    );

    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    const message = 'Private home report.pdf could not be opened.';
    post('toast', {'message': message, 'kind': 'error'});
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text(message), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    await idle(tester);

    expect(find.text(message), findsNothing);
    expect(signedOut, [null]);
    await pageHasEnded(files);
    files.post(
      bridgeChannelName,
      jsonEncode({
        'id': 9,
        'method': 'toast',
        'args': {'message': 'Late message', 'kind': 'info'},
      }),
    );
    await tester.pump();
    expect(find.text('Late message'), findsNothing);
    expect(
      cookies.clears,
      1,
      reason: 'the sign-out hook clears, the mount does not',
    );
  });

  testWidgets(
    'a_blocked_sign_out_blanks_files_and_the_next_visit_opens_a_new_session',
    (tester) async {
      await open(tester);
      await mountFiles(tester);
      final first = page();
      phone.secrets.failDeletes = true;

      await openSettings(tester);
      await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
      await idle(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settle(
        tester,
        done: () => find.textContaining('Try again').evaluate().isNotEmpty,
      );
      await idle(tester);

      expect(signedOut, isEmpty);
      expect(
        cookies.clears,
        0,
        reason: 'a blocked sign-out leaves the web session',
      );
      expect(first.html.last, ModuleWebViewHandoff.blankPage);

      await openFiles(tester);
      await mountFiles(tester);
      expect(platform.controllers, hasLength(2));
      expect(server.handoffs, [homeId, homeId]);
    },
  );

  testWidgets(
    'household_switch_ends_files_and_the_next_mount_uses_the_new_household',
    (tester) async {
      await open(tester);
      await mountFiles(tester);
      final old = page();

      const message = 'Private home report.pdf could not be opened.';
      post('toast', {'message': message, 'kind': 'error'});
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.text(message), findsOneWidget);

      await openSettings(tester);
      await tester.tap(find.text('Household'));
      await idle(tester);
      await tester.tap(
        find.descendant(
          of: find.byType(StubeSheet),
          matching: find.text('Cabin'),
        ),
      );
      await tester.pump();
      await settle(
        tester,
        done: () =>
            find.textContaining('Switching to').evaluate().isEmpty &&
            find.byType(StubeLoading).evaluate().isEmpty,
      );
      await idle(tester);

      expect(find.text(message), findsNothing);
      await pageHasEnded(old);
      await lateMessageShowsNothing(tester, old);
      expect(cookies.clears, 1, reason: 'the switch clears the store once');

      await openFiles(tester);
      await waitForPage(tester);
      expect(platform.controllers, hasLength(2));
      expect(server.handoffs.last, cabinId);
      expect(server.manifestReads.last, cabinId);

      // The old household's page cannot be verified into the new session.
      post('session.verify', {'accountId': subject, 'householdId': homeId});
      post('failed', {
        'code': 'session-mismatch',
        'message': 'not yours',
      }, id: 2);
      await settle(
        tester,
        done: () => find.text("Files wasn't opened").evaluate().isNotEmpty,
      );
      expect(find.text("Files wasn't opened"), findsOneWidget);
    },
  );

  testWidgets('disabled_files_ends_the_mount', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final files = page();
    server.modules[homeId] = [
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(
      tester,
      done: () => find.text('Files was turned off').evaluate().isNotEmpty,
    );
    await idle(tester);

    expect(inBar('Files'), findsNothing);
    expect(files.html.last, ModuleWebViewHandoff.blankPage);
    await lateMessageShowsNothing(tester, files);
    expect(cookies.clears, 0, reason: 'the household did not change');
  });

  testWidgets('other_modules_stay_browser_only', (tester) async {
    await open(tester);
    await mountFiles(tester);

    await tester.tap(inBar('Recipes'));
    await idle(tester);

    expect(find.text('Open in browser'), findsOneWidget);
    expect(
      platform.controllers,
      hasLength(1),
      reason: 'only Files has a webview',
    );
    expect(server.manifestReads, [homeId]);
  });

  /// What Files' queue posts for a running upload; a null [done] ends the task.
  void filesProgress(
    HostController from,
    int? done, {
    int total = 4194304,
    String label = 'Uploading 2 files',
    int id = 20,
  }) => from.post(
    bridgeChannelName,
    jsonEncode({
      'id': id,
      'method': 'progress',
      'args': {
        'taskId': 'files-upload',
        'state': done == null
            ? null
            : {'label': label, 'done': done, 'total': total},
      },
    }),
  );

  VoidCallback returnToFilesAction(WidgetTester tester) => tester
      .widget<IconButton>(
        find.ancestor(
          of: find.byTooltip('Return to Files'),
          matching: find.byType(IconButton),
        ),
      )
      .onPressed!;

  Finder tray() => find.byType(StubeProgressTray);
  Finder trayRows() => find.descendant(
    of: find.byType(StubeProgressTray),
    matching: find.byType(StubeProgressRow),
  );

  testWidgets(
    'files_upload_progress_survives_switching_tabs_and_clears_on_household_switch',
    (tester) async {
      await open(tester);
      await mountFiles(tester);
      final old = page();

      filesProgress(old, 1048576);
      await tester.pump();

      expect(find.text('Uploading 2 files'), findsOneWidget);
      expect(trayRows(), findsOneWidget);
      expect(
        tester.getBottomLeft(tray()).dy,
        lessThanOrEqualTo(tester.getTopLeft(find.byType(NavigationBar)).dy),
        reason: 'the tray sits above the navigation',
      );

      // The upload keeps running, and stays on screen, in every other tab.
      await tester.tap(inBar('Recipes'));
      await idle(tester);
      expect(opened(), isFalse, reason: 'Files is hidden');
      expect(find.text('Uploading 2 files'), findsOneWidget);
      filesProgress(old, 2097152);
      await tester.pump();
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        0.5,
        reason: 'a hidden Files page still reports',
      );
      await openSettings(tester);
      expect(find.text('Uploading 2 files'), findsOneWidget);
      await openFiles(tester);
      expect(find.text('Uploading 2 files'), findsOneWidget);
      expect(platform.controllers, hasLength(1), reason: 'no second webview');

      // Another household starts with an empty tray; the old page's late reports show nothing.
      await openSettings(tester);
      final oldAction = returnToFilesAction(tester);
      await tester.tap(find.text('Household'));
      await idle(tester);
      await tester.tap(
        find.descendant(
          of: find.byType(StubeSheet),
          matching: find.text('Cabin'),
        ),
      );
      await tester.pump();
      await settle(
        tester,
        done: () =>
            find.textContaining('Switching to').evaluate().isEmpty &&
            find.byType(StubeLoading).evaluate().isEmpty,
      );
      await idle(tester);

      expect(find.text('Uploading 2 files'), findsNothing);
      expect(trayRows(), findsNothing);
      filesProgress(old, 3145728, id: 21);
      await tester.pump();
      expect(find.text('Uploading 2 files'), findsNothing);

      await openFiles(tester);
      await mountFiles(tester, household: cabinId);
      expect(trayRows(), findsNothing, reason: 'nothing carried over');
      filesProgress(old, 3145728, id: 22);
      await tester.pump();
      expect(
        find.text('Uploading 2 files'),
        findsNothing,
        reason: 'the old page still cannot report into the new household',
      );
      filesProgress(page(), 1024, label: 'Uploading 1 file');
      await tester.pump();
      expect(find.text('Uploading 1 file'), findsOneWidget);
      expect(trayRows(), findsOneWidget);
      await openSettings(tester);
      oldAction();
      await idle(tester);
      expect(find.text('Household'), findsOneWidget);
    },
  );

  testWidgets('upload_shortcut_returns_to_the_same_folder', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final original = page();
    post('navigate', {'path': '/docs', 'replace': false}, id: 3);
    post('navigate', {'path': '/docs/2025', 'replace': false}, id: 4);
    filesProgress(original, 100);
    await idle(tester);
    final shortcut = find.byTooltip('Return to Files');
    expect(shortcut, findsNothing);
    await tester.tap(inBar('Recipes'));
    await idle(tester);
    final scripts = original.scripts.length;
    await tester.tap(shortcut);
    await idle(tester);
    expect(opened(), isTrue);
    expect(shortcut, findsNothing);
    expect(trayRows(), findsOneWidget);
    expect(platform.controllers, hasLength(1));
    expect(original.scripts, hasLength(scripts));
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(original.scripts.last, contains('"path":"/docs"'));
  });

  testWidgets('finished_upload_shortcut_cannot_switch_tabs', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final original = page();
    filesProgress(original, 100);
    await openSettings(tester);
    final shortcut = find.byTooltip('Return to Files');
    final action = returnToFilesAction(tester);
    filesProgress(original, null, id: 21);
    await idle(tester);
    expect(shortcut, findsNothing);
    action();
    await idle(tester);
    expect(opened(), isFalse);
    expect(find.text('Household'), findsOneWidget);
  });

  testWidgets('a_finished_upload_leaves_the_tray', (tester) async {
    await open(tester);
    await mountFiles(tester);

    filesProgress(page(), 100, total: 400);
    await tester.pump();
    expect(trayRows(), findsOneWidget);

    filesProgress(page(), 400, total: 400, id: 21);
    await tester.pump();
    expect(trayRows(), findsNothing);

    filesProgress(page(), 10, total: 400, id: 22);
    await tester.pump();
    filesProgress(page(), null, id: 23);
    await tester.pump();
    expect(trayRows(), findsNothing);
  });

  testWidgets('progress_before_the_session_is_verified_shows_nothing', (
    tester,
  ) async {
    await open(tester);
    await waitForPage(tester);

    filesProgress(page(), 1024);
    await tester.pump();
    expect(trayRows(), findsNothing);

    // A page of another household is never verified, so it cannot report either.
    post('session.verify', {'accountId': subject, 'householdId': cabinId});
    post('failed', {'code': 'session-mismatch', 'message': 'not yours'}, id: 2);
    await settle(
      tester,
      done: () => find.text("Files wasn't opened").evaluate().isNotEmpty,
    );
    filesProgress(page(), 1024, id: 21);
    await tester.pump();
    expect(trayRows(), findsNothing);
  });

  testWidgets('a_malformed_progress_report_shows_no_row', (tester) async {
    await open(tester);
    await mountFiles(tester);

    filesProgress(page(), 1024, label: '');
    filesProgress(page(), -1, id: 21);
    filesProgress(page(), 5, total: -2, id: 22);
    await tester.pump();

    expect(trayRows(), findsNothing);
  });

  testWidgets('sign_out_removes_the_progress_rows', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final files = page();
    filesProgress(files, 1024);
    await tester.pump();
    expect(trayRows(), findsOneWidget);

    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    await idle(tester);

    expect(trayRows(), findsNothing);
    filesProgress(files, 2048, id: 21);
    await tester.pump();
    expect(trayRows(), findsNothing);
  });

  testWidgets('a_blocked_sign_out_leaves_no_upload_row_behind', (tester) async {
    await open(tester);
    await mountFiles(tester);
    filesProgress(page(), 1024);
    await tester.pump();
    phone.secrets.failDeletes = true;

    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(
      tester,
      done: () => find.textContaining('Try again').evaluate().isNotEmpty,
    );
    await idle(tester);

    expect(signedOut, isEmpty);
    expect(trayRows(), findsNothing, reason: 'its page is blank');
  });

  testWidgets('disabled_files_removes_its_progress_rows', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final files = page();
    filesProgress(files, 1024);
    await tester.pump();
    expect(trayRows(), findsOneWidget);
    server.modules[homeId] = [
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(
      tester,
      done: () => find.text('Files was turned off').evaluate().isNotEmpty,
    );
    await idle(tester);

    expect(trayRows(), findsNothing);
    filesProgress(files, 2048, id: 21);
    await tester.pump();
    expect(trayRows(), findsNothing);
  });

  testWidgets('closing_the_shell_disposes_the_progress_store', (tester) async {
    await open(tester);
    await mountFiles(tester);
    final files = page();
    filesProgress(files, 1024);
    await tester.pump();

    await tester.pumpWidget(const SizedBox.shrink());
    filesProgress(files, 2048, id: 21);
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(trayRows(), findsNothing);
  });

  testWidgets('files_back_returns_to_the_previous_folder_before_leaving_hub', (
    tester,
  ) async {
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
    await open(tester);
    await mountFiles(tester);
    post('navigate', {'path': '/docs', 'replace': false}, id: 3);
    post('navigate', {'path': '/docs/2024', 'replace': false}, id: 4);
    post('navigate', {'path': '/docs/2025', 'replace': true}, id: 5);
    await tester.pump();

    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(page().scripts.last, contains('/docs'));
    expect(page().scripts.last, isNot(contains('/docs/2025')));
    expect(leftHub, 0);

    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(page().scripts.last, contains('"path":"/"'));
    expect(leftHub, 0);

    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(leftHub, 1, reason: 'with no earlier folder Back leaves Hub');
  });

  testWidgets('replacing_with_the_view_before_is_a_step_back', (tester) async {
    await open(tester);
    await mountFiles(tester);
    for (var id = 3; id < 7; id += 2) {
      post('navigate', {'path': '/form', 'replace': false}, id: id);
      await tester.pump();
      expect(find.byTooltip('Back'), findsOneWidget);
      post('navigate', {'path': '/', 'replace': true}, id: id + 1);
      await tester.pump();
      expect(find.byTooltip('Back'), findsNothing);
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('files_offers_back_in_the_bar_while_there_is_an_earlier_view', (
    tester,
  ) async {
    await open(tester);
    await mountFiles(tester);
    expect(find.byTooltip('Back'), findsNothing);

    post('navigate', {'path': '/file/notes', 'replace': false}, id: 3);
    await tester.pump();
    await tester.tap(find.byTooltip('Back'));
    await tester.pump();

    expect(page().scripts.last, contains('"path":"/"'));
    expect(find.byTooltip('Back'), findsNothing);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  const fileId = 'stube:files:file:0190aa00-0000-7000-8000-000000000003';

  void openObject(HostController from, Object? id, {int callId = 30}) =>
      from.post(
        bridgeChannelName,
        jsonEncode({
          'id': callId,
          'method': 'objects.open',
          'args': {'object': id, 'mime': null, 'newWindow': false},
        }),
      );

  String replyTo(HostController from, int id) => from.scripts.lastWhere(
    (script) => script.startsWith('window.__stubeBridgeReply($id,'),
  );

  Iterable<String> routePushes(HostController from) => from.scripts.where(
    (script) => script.contains('__stubeBridgePush("route"'),
  );

  Future<void> switchToCabin(WidgetTester tester) async {
    await openSettings(tester);
    await tester.tap(find.text('Household'));
    await idle(tester);
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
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

  testWidgets(
    'files_opens_an_object_in_the_viewer_and_back_returns_to_the_folder',
    (tester) async {
      server.objects[homeId] = {fileId: objectSummary(fileId)};
      await open(tester);
      await mountFiles(tester);
      post('navigate', {'path': '/docs', 'replace': false}, id: 3);
      await tester.pump();

      openObject(page(), fileId);
      await settle(
        tester,
        done: () => page().scripts.any((s) => s.contains('"path":"/file/')),
      );

      expect(server.resolves.single.ids, [fileId]);
      expect(
        server.resolves.single.household,
        homeId,
        reason: 'the lookup is the active household\'s',
      );
      expect(replyTo(page(), 30), contains('"result":null'));
      expect(routePushes(page()).last, contains('/file/$fileId'));

      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(page().scripts.last, contains('"path":"/docs"'));
    },
  );

  testWidgets('an_object_the_household_cannot_see_opens_nothing', (
    tester,
  ) async {
    server.objects[cabinId] = {fileId: objectSummary(fileId)};
    await open(tester);
    await mountFiles(tester);
    final before = routePushes(page()).length;

    openObject(page(), fileId);
    await settle(
      tester,
      done: () =>
          page().scripts.any((s) => s.contains('__stubeBridgeReply(30,')),
    );

    expect(server.resolves.single.household, homeId);
    expect(replyTo(page(), 30), contains('"not-found"'));
    expect(routePushes(page()), hasLength(before));
  });

  testWidgets('a_refused_lookup_answers_failed_without_detail', (tester) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.resolveStatus = 403;
    await open(tester);
    await mountFiles(tester);
    final before = routePushes(page()).length;

    openObject(page(), fileId);
    await settle(
      tester,
      done: () =>
          page().scripts.any((s) => s.contains('__stubeBridgeReply(30,')),
    );

    expect(replyTo(page(), 30), contains('"failed"'));
    expect(replyTo(page(), 30), isNot(contains('problem')));
    expect(routePushes(page()), hasLength(before));
  });

  testWidgets('an_object_another_module_shows_is_not_opened_in_files', (
    tester,
  ) async {
    const photoId = 'stube:photos:asset:0190bb00-0000-7000-8000-000000000004';
    server.objects[homeId] = {
      photoId: objectSummary(
        photoId,
        type: 'photos/asset',
        mime: 'image/png',
        deepLink: '/photos/asset/$photoId',
      ),
    };
    await open(tester);
    await mountFiles(tester);
    final before = routePushes(page()).length;

    openObject(page(), photoId);
    await settle(
      tester,
      done: () =>
          page().scripts.any((s) => s.contains('__stubeBridgeReply(30,')),
    );

    expect(replyTo(page(), 30), contains('"unsupported"'));
    expect(routePushes(page()), hasLength(before));
  });

  testWidgets('a_lookup_that_ends_after_a_household_switch_opens_nothing', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    await open(tester);
    await mountFiles(tester);
    final old = page();
    final gate = Completer<void>();
    server.holdNextResolve = gate;

    openObject(old, fileId);
    await settle(tester, done: () => server.resolves.isNotEmpty);
    await switchToCabin(tester);
    gate.complete();
    await settle(tester, done: () => false);

    expect(
      old.scripts.any((s) => s.contains('"path":"/file/')),
      isFalse,
      reason: 'the old household\'s page is not told to open anything',
    );
    // A late request of the old page asks the server nothing.
    final asked = server.resolves.length;
    openObject(old, fileId, callId: 31);
    await tester.pump();
    expect(server.resolves, hasLength(asked));
  });

  testWidgets('a_lookup_that_ends_after_sign_out_opens_nothing', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    await open(tester);
    await mountFiles(tester);
    final files = page();
    final gate = Completer<void>();
    server.holdNextResolve = gate;

    openObject(files, fileId);
    await settle(tester, done: () => server.resolves.isNotEmpty);
    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    gate.complete();
    await settle(tester, done: () => false);

    expect(files.scripts.any((s) => s.contains('"path":"/file/')), isFalse);
    expect(files.html.last, ModuleWebViewHandoff.blankPage);
  });

  /// Changes the household to [name] from Settings, up to the uncovered shell.
  Future<void> switchTo(WidgetTester tester, String name) async {
    await openSettings(tester);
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

  testWidgets(
    'a_page_that_does_not_end_opens_nothing_until_try_again_has_closed_it',
    (tester) async {
      await open(tester);
      await mountFiles(tester);
      final old = page()..staysOpen = true;
      await switchTo(tester, 'Cabin');

      await openFiles(tester);
      expect(find.text('Opening Files…'), findsOneWidget);
      await tester.pump(const Duration(seconds: 5));
      await idle(tester);
      expect(find.text("Files wasn't opened"), findsOneWidget);
      expect(find.textContaining("hasn't closed yet"), findsOneWidget);
      expect(find.textContaining("couldn't be removed"), findsNothing);

      // Try again closes first, so a page that still stays keeps the next one away.
      final asked = old.html.length;
      await tester.tap(find.text('Try again'));
      await tester.pump();
      expect(old.html.length, greaterThan(asked));
      await tester.pump(const Duration(seconds: 5));
      await idle(tester);
      expect(find.text("Files wasn't opened"), findsOneWidget);
      expect(platform.controllers, [old]);
      expect(server.handoffs, [homeId], reason: 'no new web session began');

      old.staysOpen = false;
      await tester.tap(find.text('Try again'));
      await waitForPage(tester);
      await pageHasEnded(old);
      expect(platform.controllers, hasLength(2));
      expect(server.handoffs, [homeId, cabinId]);
    },
  );

  testWidgets('a_page_that_ends_late_holds_the_next_web_session_back', (
    tester,
  ) async {
    await open(tester);
    await mountFiles(tester);
    final old = page()..staysOpen = true;
    await switchTo(tester, 'Cabin');
    await openFiles(tester);
    await tester.pump(const Duration(milliseconds: 500));

    expect(platform.controllers, [old]);
    expect(server.handoffs, [homeId]);

    old.staysOpen = false;
    await settle(tester, done: () => platform.controllers.length == 2);
    await waitForPage(tester);

    await pageHasEnded(old);
    expect(find.text("Files wasn't opened"), findsNothing);
    expect(server.handoffs, [homeId, cabinId]);
  });

  testWidgets('sign_out_does_not_wait_for_a_page_that_does_not_end', (
    tester,
  ) async {
    await open(tester);
    await mountFiles(tester);
    final old = page()..staysOpen = true;
    await switchTo(tester, 'Cabin');
    await openFiles(tester);
    expect(find.text('Opening Files…'), findsOneWidget);

    // The note about the switch lies over the button.
    tester
        .state<ScaffoldMessengerState>(find.byType(ScaffoldMessenger).first)
        .removeCurrentSnackBar();
    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    // The test's clock stands still, so the page never reaches its own time limit: a sign-out that
    // waits for the page never ends. The real time is only a stop.
    final clock = Stopwatch()..start();
    while (signedOut.isEmpty && clock.elapsed < const Duration(seconds: 20)) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }

    expect(signedOut, [null]);
    expect(cookies.clears, 2, reason: 'the switch and the sign-out');
    expect(old.shown, isNot(ModuleWebViewHandoff.blankPage));
    await tester.pump(const Duration(seconds: 6));
    expect(platform.controllers, [old]);
    expect(server.handoffs, [homeId]);
  });

  testWidgets(
    'a_second_switch_while_a_page_ends_opens_only_the_last_household',
    (tester) async {
      await open(tester);
      await mountFiles(tester);
      final old = page()..staysOpen = true;
      await switchTo(tester, 'Cabin');
      await openFiles(tester);
      expect(find.text('Opening Files…'), findsOneWidget);
      await switchTo(tester, 'Flat');
      await openFiles(tester);
      expect(platform.controllers, [old]);

      old.staysOpen = false;
      await settle(tester, done: () => platform.controllers.length == 2);
      await waitForPage(tester);
      await idle(tester);

      expect(platform.controllers, hasLength(2));
      expect(server.handoffs, [
        homeId,
        homeId,
      ], reason: 'never the household left');
    },
  );

  const fileUuid = '0190aa00-0000-7000-8000-000000000003';

  void saveObject(HostController from, Object? object, {int callId = 40}) =>
      from.post(
        bridgeChannelName,
        jsonEncode({
          'id': callId,
          'method': 'objects.save',
          'args': {'object': object},
        }),
      );

  Future<void> saveAnswered(WidgetTester tester) => settle(
    tester,
    done: () => page().scripts.any((s) => s.contains('__stubeBridgeReply(40,')),
  );

  void saveTable(
    HostController from, {
    String name = 'Paperwork.csv',
    String type = 'text/csv',
    String text = '\uFEFF"Name"\r\n',
    int callId = 40,
  }) => from.post(
    bridgeChannelName,
    jsonEncode({
      'id': callId,
      'method': 'objects.saveText',
      'args': {'name': name, 'type': type, 'text': text},
    }),
  );

  void expectNoScratchLeft() => expect(cache.listSync(), isEmpty);

  testWidgets(
    'hub_saves_the_paperwork_table',
    (tester) async {
      const table = '\uFEFF"Name";"Absender"\r\n"Strom.pdf";"Südwerke"\r\n';
      await open(tester, saveDialog: saveSheet());
      await mountFiles(tester);

      expect(page().html.last, contains('"saveText":true'));
      saveTable(page(), text: table);
      await saveAnswered(tester);

      expect(replyTo(page(), 40), contains('"result":{"saved":true}'));
      expect(saved, hasLength(1));
      expect(saved.single.name, 'Paperwork.csv');
      expect(saved.single.body, latin1.decode(utf8.encode(table)));
      expect(server.contentReads, isEmpty);
      expect(server.resolves, isEmpty);
      expect(page().scripts.join().contains('Südwerke'), isFalse);
      expectNoScratchLeft();
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets('hub_on_a_mac_does_not_offer_it', (tester) async {
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    expect(page().html.last, isNot(contains('"saveText":true')));
    saveTable(page());
    await saveAnswered(tester);

    expect(replyTo(page(), 40), contains('"unavailable"'));
    expect(saved, isEmpty);
    expectNoScratchLeft();
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('files_saves_the_file_through_the_platform_dialog', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk, eggs')};
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), {'id': fileId, 'path': '/etc/passwd', 'url': 'x'});
    await saveAnswered(tester);

    expect(offered.single.fileName, isNull);
    expect(File(offered.single.sourceFilePath!).parent.parent.path, cache.path);
    expect(replyTo(page(), 40), contains('"result":{"saved":true}'));
    expect(saved, [(name: 'Report', body: 'Milk, eggs')]);
    expect(server.resolves.single.household, homeId);
    expect(server.contentReads.single.id, fileUuid);
    expect(server.contentReads.single.household, homeId);
    expect(
      server.contentReads.single.bearer,
      isTrue,
      reason: 'the app reads with its own session',
    );
    expect(
      page().scripts.join().contains('Milk'),
      isFalse,
      reason: 'no byte reaches the page',
    );
    expectNoScratchLeft();
  });

  testWidgets('a_calendar_is_read_from_its_export_route', (tester) async {
    const calendarId = 'stube:calendar:calendar:$fileUuid';
    server.objects[homeId] = {
      calendarId: {
        ...objectSummary(calendarId, type: 'calendar/calendar'),
        'title': 'Private calendar',
      },
    };
    server.contents[homeId] = {fileUuid: utf8.encode('BEGIN:VCALENDAR')};
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), calendarId);
    await saveAnswered(tester);

    expect(saved, [(name: 'Private calendar.ics', body: 'BEGIN:VCALENDAR')]);
    expect(
      server.requests,
      contains((
        path: '/api/calendar/v1/calendars/$fileUuid/export',
        household: homeId,
      )),
    );
    expect(server.contentReads.single.bearer, isTrue);
    expectNoScratchLeft();
  });

  testWidgets('cancelling_the_save_dialog_saves_nothing_and_says_so', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk')};
    dialogSaves = false;
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), fileId);
    await saveAnswered(tester);

    expect(replyTo(page(), 40), contains('"result":{"saved":false}'));
    expect(saved, hasLength(1));
    expectNoScratchLeft();
  });

  testWidgets('a_file_the_household_cannot_see_opens_no_save_dialog', (
    tester,
  ) async {
    server.objects[cabinId] = {fileId: objectSummary(fileId)};
    server.contents[cabinId] = {fileUuid: utf8.encode('Milk')};
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), fileId);
    await saveAnswered(tester);

    expect(replyTo(page(), 40), contains('"not-found"'));
    expect(server.contentReads, isEmpty);
    expect(saved, isEmpty);
    expectNoScratchLeft();
  });

  testWidgets('a_forbidden_content_request_opens_no_save_dialog', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk')};
    server.contentStatus = 403;
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), fileId);
    await saveAnswered(tester);

    expect(replyTo(page(), 40), contains('"not-found"'));
    expect(replyTo(page(), 40), isNot(contains('problem')));
    expect(saved, isEmpty);
    expectNoScratchLeft();
  });

  testWidgets('a_failing_download_answers_failed_without_detail', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk')};
    server.contentStatus = 500;
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);

    saveObject(page(), fileId);
    await saveAnswered(tester);

    expect(replyTo(page(), 40), contains('"failed"'));
    expect(replyTo(page(), 40), isNot(contains('problem')));
    expect(saved, isEmpty);
    expectNoScratchLeft();
  });

  const folderUuid = '0190aa00-0000-7000-8000-000000000008';
  const folderId = 'stube:files:folder:$folderUuid';
  Future<void> saveFolder(
    WidgetTester tester, {
    String title = 'Report',
  }) async {
    server.objects[homeId] = {
      folderId: {
        ...objectSummary(folderId, type: 'files/folder', mime: ''),
        'title': title,
      },
    };
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);
    expect(page().html.last, contains('"folderArchives":true'));
    saveObject(page(), {'id': folderId, 'name': 'wrong.zip', 'url': 'ignored'});
    await saveAnswered(tester);
    expect(
      server.requests,
      contains((
        path: '/api/files/v1/folders/$folderUuid/archive',
        household: homeId,
      )),
    );
    expect(server.contentReads.single.bearer, isTrue);
    expect(launched, isEmpty);
    expectNoScratchLeft();
  }

  testWidgets('hub_saves_folder_zip', (tester) async {
    const bytes = 'PK\u0003\u0004\u0000\u00ff';
    server.contents[homeId] = {folderUuid: latin1.encode(bytes)};
    await saveFolder(tester);
    expect(saved, [(name: 'Report.zip', body: bytes)]);
    expect(replyTo(page(), 40), contains('"saved":true'));
    expect(page().scripts.join(), isNot(contains(bytes)));
  });

  testWidgets('hub_long_folder_zip', (tester) async {
    server.contents[homeId] = {
      folderUuid: [1],
    };
    await saveFolder(tester, title: '旅' * 85);
    expect(saved.single.name, '${'旅' * 83}.zip');
  });

  testWidgets('hub_denied_folder_zip', (tester) async {
    server.contentStatus = 404;
    await saveFolder(tester);
    expect(replyTo(page(), 40), contains('"not-found"'));
    expect(offered, isEmpty);
  });

  testWidgets('without_a_save_dialog_the_page_is_told_it_is_unavailable', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    await open(tester);
    await mountFiles(tester);

    saveObject(page(), fileId);
    await saveAnswered(tester);

    expect(page().html.last, isNot(contains('"folderArchives":true')));
    expect(page().html.last, isNot(contains('"saveText":true')));
    expect(replyTo(page(), 40), contains('"unavailable"'));
    expect(server.contentReads, isEmpty);
  });

  testWidgets('a_download_that_ends_after_a_household_switch_saves_nothing', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk')};
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);
    final old = page();
    final gate = Completer<void>();
    server.holdNextContent = gate;

    saveObject(old, fileId);
    await settle(tester, done: () => server.contentReads.isNotEmpty);
    await switchToCabin(tester);
    gate.complete();
    await settle(tester, done: () => false);

    expect(saved, isEmpty, reason: 'no dialog opens for the old household');
    expect(
      old.scripts.any((s) => s.contains('__stubeBridgeReply(40,')),
      isFalse,
    );
    expectNoScratchLeft();
  });

  testWidgets('a_download_that_ends_after_sign_out_saves_nothing', (
    tester,
  ) async {
    server.objects[homeId] = {fileId: objectSummary(fileId)};
    server.contents[homeId] = {fileUuid: utf8.encode('Milk')};
    await open(tester, saveDialog: saveSheet());
    await mountFiles(tester);
    final files = page();
    final gate = Completer<void>();
    server.holdNextContent = gate;

    saveObject(files, fileId);
    await settle(tester, done: () => server.contentReads.isNotEmpty);
    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => signedOut.isNotEmpty);
    gate.complete();
    await settle(tester, done: () => false);

    expect(saved, isEmpty);
    expectNoScratchLeft();
  });

  testWidgets('stale_mount_cannot_clear_the_next_sign_in', (tester) async {
    await tester.runAsync(() async {
      WebModuleMount mountFor() => WebModuleMount(
        moduleId: 'files',
        session: session,
        httpClient: server.client,
        webSession: cleanup,
        loadHostPage: () async => assets,
        openLink: (_) async => true,
        onToast: (_, _) {},
        onAuthenticationFailure: (_) async {},
      );
      final events = <String>[];
      final gate = cookies.hold = Completer<void>();
      final stale = mountFor();
      await stale.start();
      await _until(() => _loaded(platform));
      // The old session's page is not this account's: the host ends it and clears the store.
      platform.page.post(
        bridgeChannelName,
        jsonEncode({
          'id': 1,
          'method': 'session.verify',
          'args': {'accountId': subject, 'householdId': cabinId},
        }),
      );
      platform.page.post(
        bridgeChannelName,
        jsonEncode({
          'id': 2,
          'method': 'failed',
          'args': {'code': 'session-mismatch', 'message': 'not yours'},
        }),
      );
      await _until(() => cookies.clears == 1);

      // The account signs in again while that clear is still running.
      stale.retire();
      final next = mountFor();
      unawaited(next.start().then((_) => events.add('next mount started')));
      final handoffsBefore = server.handoffs.length;
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(
        server.handoffs.length,
        handoffsBefore,
        reason:
            'the next sign-in waits for the stale clear instead of racing it',
      );

      gate.complete();
      await _until(() => server.handoffs.length > handoffsBefore);

      expect(
        cookies.clears,
        1,
        reason: 'the stale mount cleared once and no more',
      );
      expect(next.phase, WebMountPhase.hosted);
      expect(events, isNotEmpty);
      next.retire();
    });
  });
}

bool _loaded(HostWebViewPlatform platform) =>
    platform.controllers.isNotEmpty &&
    platform.page.pages.any((p) => p.baseUrl != null);

Future<void> _until(bool Function() done) async {
  for (var i = 0; i < 200 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
  if (!done()) throw StateError('condition never held');
}

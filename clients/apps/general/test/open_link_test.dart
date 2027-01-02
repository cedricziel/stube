import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/open_link_page.dart';
import 'package:general/private_link.dart';
import 'package:general/shared_link.dart';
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

/// Settings → Open a link, from the real shell with a fake server and a fake webview platform
/// (mobile-apps task 26.1a). The fakes stand where the network and the platform web view are: the
/// link check, the manifest and lookup reads, the Files host and the page's route are real code.
void main() {
  const uuid = '0190aa00-0000-7000-8000-0000000000';
  const folderId = 'stube:files:folder:${uuid}01';
  const fileId = 'stube:files:file:${uuid}02';
  final folderLink = '$home/app/files/folder/$folderId';
  final fileLink = '$home/app/files/file/$fileId';

  late Phone phone;
  late HouseholdServer server;
  late HostWebViewPlatform platform;
  late WebSessionCleanup cleanup;
  late AccountSession session;
  late AccountSessions sessions;
  late List<Uri> launched;
  late HostPageAssets assets;
  var signInAgain = 0;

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
    signInAgain = 0;
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
  });

  tearDown(() => phone.dispose());

  Future<void> openShell(
    WidgetTester tester, {
    double textScale = 1,
    bool hosted = true,
    SharedLinkInbox? shared,
    IncomingLinks? incoming,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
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
          sharedLinks: shared,
          incomingLinks: incoming,
          openInBrowser: (url) async {
            launched.add(url);
            return true;
          },
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settle(
      tester,
      done: () =>
          find.byType(NavigationBar).evaluate().isNotEmpty ||
          find.text('Modules').evaluate().isNotEmpty,
    );
    await leaveHome(tester);
  }

  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  HostController page() => platform.page;

  Future<HostController> mountModule(
    WidgetTester tester, {
    String name = 'Files',
  }) async {
    final pages = platform.controllers.whereType<HostController>().where(
      (c) => c.pages.any(
        (p) =>
            p.baseUrl != null &&
            p.html.contains('/ui/modules/${name.toLowerCase()}/index.js'),
      ),
    );
    await settle(tester, done: () => pages.isNotEmpty);
    pages.last.post(
      bridgeChannelName,
      jsonEncode({
        'id': 1,
        'method': 'session.verify',
        'args': {'accountId': subject, 'householdId': homeId},
      }),
    );
    pages.last.post(
      bridgeChannelName,
      jsonEncode({
        'id': 2,
        'method': 'ready',
        'args': {'route': '/'},
      }),
    );
    await settle(
      tester,
      done: () => find.textContaining('Opening $name').evaluate().isEmpty,
    );
    await idle(tester);
    return pages.last;
  }

  Future<void> mountFiles(WidgetTester tester) async {
    await mountModule(tester);
  }

  Iterable<String> routePushes() => page().scripts.where(
    (script) => script.contains('__stubeBridgePush("route"'),
  );

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  Future<void> openLinkScreen(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Open a link').evaluate().isNotEmpty,
    );
    await tester.ensureVisible(find.text('Open a link'));
    await tester.pump();
    await tester.tap(find.text('Open a link'));
    await idle(tester);
  }

  Future<void> paste(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.pump();
  }

  Future<void> submit(WidgetTester tester) async {
    await tester.tap(find.widgetWithText(FilledButton, 'Open'));
    await tester.pump();
    await settle(tester, done: () => find.text('Opening…').evaluate().isEmpty);
    await idle(tester);
  }

  bool onLinkScreen() =>
      find.text('Open a link').evaluate().length > 1 ||
      find.byType(TextField).evaluate().isNotEmpty;

  bool filesIsOpen() =>
      find.byKey(const ValueKey('fake-webview')).evaluate().isNotEmpty;

  Finder refusal(String text) => find.textContaining(text);

  const track = 'stube:music:track:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10';

  void onlyModule(String id, String name, {bool authorized = true}) {
    server.modules[homeId] = [navModule(id, name, icon: id)];
    server.extraManifestModules.add({
      'id': id,
      'version': '0.1.0',
      'authorized': authorized,
      'surface': {
        'nav': {'name': name, 'icon': id},
        'routes': ['/$id', '/$id/track/{id}'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': {
        'entry': '/ui/modules/$id/index.js',
        'css': <String>[],
        'contract': '^1.3',
        'runtime': 'shared',
        'windows': {'multi': false},
        'backgrounds': <Object>[],
        'accepts': <String>[],
      },
      'content_reads': <String>[],
    });
  }

  void musicOnly({bool authorized = true}) =>
      onlyModule('music', 'Music', authorized: authorized);

  testWidgets('music_track_opens_in_hub', (tester) async {
    musicOnly();
    server.modules[homeId]!.insert(
      0,
      navModule('files', 'Files', icon: 'folder'),
    );
    await openShell(tester);
    final files = await mountModule(tester);
    await openLinkScreen(tester);
    await paste(tester, '$home/app/music/track/$track');
    await submit(tester);
    expect(onLinkScreen(), isFalse);
    await settle(tester, done: () => platform.controllers.length == 2);
    final music = await mountModule(tester, name: 'Music');
    expect(music.scripts.join(), contains('/track/$track'));
    expect(files.scripts.join(), isNot(contains(track)));
    await tester.tap(inBar('Files'));
    await idle(tester);
    expect(filesIsOpen(), isTrue);
    await tester.tap(inBar('Music'));
    await idle(tester);
    expect(platform.controllers, hasLength(2));
    expect(
      music.scripts.where((script) => script.contains('/track/$track')),
      hasLength(2),
      reason: 'Returning to Music must recheck the selected track',
    );
    await tester.tap(inBar('Files'));
    await idle(tester);
    server.modules[homeId]!.removeWhere((module) => module['id'] == 'files');
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester, done: () => inBar('Files').evaluate().isEmpty);
    await idle(tester);
    await tester.tap(inBar('Music'));
    await idle(tester);
    expect(
      music.scripts.where((script) => script.contains('/track/$track')),
      hasLength(3),
    );
    expect(launched, isEmpty);
  });

  for (final authorized in [true, false]) {
    for (final wrapped in [true, false]) {
      testWidgets(
        'music_track_system_link authorized=$authorized wrapped=$wrapped',
        (tester) async {
          musicOnly(authorized: authorized);
          final links = IncomingLinks();
          await openShell(tester, incoming: links);
          if (authorized) {
            await mountModule(tester, name: 'Music');
          } else {
            await settle(
              tester,
              done: () => find.text('No access to Music').evaluate().isNotEmpty,
            );
          }
          await chooseSettings(tester);
          await idle(tester);
          final address = '$home/app/music/track/$track';
          links.offer(
            wrapped ? PrivateLink.shortcut(Uri.parse(address))! : address,
          );
          await idle(tester);
          expect(launched, isEmpty);
          if (authorized) {
            expect(routePushes().last, contains('/track/$track'));
          } else {
            expect(find.text('No access to Music'), findsOneWidget);
            expect(page().pages.where((p) => p.baseUrl != null), isEmpty);
          }
        },
      );
    }
  }

  testWidgets('music_track_denied_loads_no_bundle', (tester) async {
    musicOnly(authorized: false);
    await openShell(tester);
    await settle(
      tester,
      done: () => find.text('No access to Music').evaluate().isNotEmpty,
    );
    await openLinkScreen(tester);
    await paste(tester, '$home/app/music/track/$track');
    await submit(tester);
    await idle(tester);
    expect(find.text('No access to Music'), findsOneWidget);
    expect(find.text('Open in browser'), findsNothing);
    expect(page().pages.where((p) => p.baseUrl != null), isEmpty);
    expect(launched, isEmpty);
  });

  // The fixture's session predates Calendar: it holds no `calendar:read`.
  testWidgets('a_session_older_than_a_module_is_asked_to_sign_in_again', (
    tester,
  ) async {
    onlyModule('calendar', 'Calendar', authorized: false);
    await openShell(tester);
    final again = find.widgetWithText(FilledButton, 'Sign in again');
    await settle(tester, done: () => again.evaluate().isNotEmpty);
    expect(find.text('No access to Calendar'), findsNothing);
    expect(page().pages.where((p) => p.baseUrl != null), isEmpty);
    await tester.tap(again);
    await tester.pump();
    expect(signInAgain, 1);
  });

  testWidgets('music_track_rejects_another_origin', (tester) async {
    musicOnly();
    await openShell(tester);
    await openLinkScreen(tester);
    await paste(tester, 'https://other.example.org/app/music/track/$track');
    await submit(tester);
    expect(onLinkScreen(), isTrue);
    expect(launched, isEmpty);
  });

  testWidgets('copy_files_shortcut_without_opening', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    final reads = server.manifestReads.length;
    final copies = <String>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copies.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    final copy = find.text('Copy shortcut link');
    await paste(tester, folderLink.replaceAll('stube:', 'stube%3A'));
    expect(copies, isEmpty);
    await tester.tap(copy);
    await tester.pump();
    expect(PrivateLink.webUrl(copies.single), folderLink);
    await paste(tester, fileLink);
    await tester.tap(copy);
    await tester.pump();
    expect(copies.map(PrivateLink.webUrl), [folderLink, fileLink]);
    await tester.tap(find.byTooltip('Clear link'));
    await tester.pump();
    expect(copy, findsNothing);
    expect(onLinkScreen(), isTrue);
    expect(server.manifestReads, hasLength(reads));
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('only_offer_shortcuts_for_local_files_links', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    final copy = find.text('Copy shortcut link');
    await paste(tester, fileLink);
    expect(copy, findsOneWidget);
    for (final link in [
      fileLink.replaceFirst(home.toString(), 'https://other.example'),
      '$fileLink?secret=1',
      '$folderLink#fragment',
      '$home/app/files/folder/$fileId',
      '$home/app/missing',
      PrivateLink.shortcut(Uri.parse(fileLink))!,
    ]) {
      await paste(tester, link);
      expect(copy, findsNothing);
      for (final kind in ['file', 'folder']) {
        expect(find.byTooltip('Share Files $kind address'), findsNothing);
        expect(find.byTooltip('Copy Files $kind address'), findsNothing);
      }
    }
    expect(server.resolves, isEmpty);
    server.objects[homeId]!.clear();
    await paste(tester, fileLink);
    await submit(tester);
    expect(onLinkScreen(), isTrue);
    expect(copy, findsNothing);
    expect(find.byTooltip('Share Files file address'), findsNothing);
    expect(find.byTooltip('Copy Files file address'), findsNothing);
  });

  testWidgets('app_address_returns_to_the_running_tab', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    final controller = page();
    final pushes = routePushes().length;
    final reads = server.manifestReads.length;
    await openLinkScreen(tester);
    await paste(tester, '$home/app/files');
    await submit(tester);
    expect(onLinkScreen(), isFalse);
    expect(filesIsOpen(), isTrue);
    expect(page(), same(controller));
    expect(routePushes(), hasLength(pushes));
    expect(server.manifestReads, hasLength(reads));
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('shared_app_address_waits_for_open', (tester) async {
    final inbox = SharedLinkInbox();
    await openShell(tester, shared: inbox);
    await mountFiles(tester);
    await chooseSettings(tester);
    await idle(tester);
    inbox.offer('$home/app/files');
    await idle(tester);
    expect(onLinkScreen(), isTrue);
    expect(filesIsOpen(), isFalse);
    await submit(tester);
    expect(filesIsOpen(), isTrue);
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('reviewed_browser_address_waits_for_browser_confirmation', (
    tester,
  ) async {
    final inbox = SharedLinkInbox();
    await openShell(tester, shared: inbox);
    await mountFiles(tester);
    final reads = server.manifestReads.length;
    inbox.offer('$home/app/recipes');
    await idle(tester);
    expect(onLinkScreen(), isTrue);
    expect(launched, isEmpty);
    await submit(tester);
    expect(onLinkScreen(), isFalse);
    expect(find.text('Opens in your browser.'), findsOneWidget);
    expect(launched, isEmpty);
    await tester.tap(find.text('Open in browser'));
    await idle(tester);
    expect(launched, [Uri.parse('$home/app/recipes')]);
    expect(server.manifestReads, hasLength(reads));
    expect(server.resolves, isEmpty);
  });

  testWidgets('invalid_app_addresses_stay_in_review', (tester) async {
    server.modules[homeId]!.addAll([
      navModule('off', 'Off')..['enabled'] = false,
      navModule('hidden', 'Hidden')..remove('surface'),
    ]);
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    final reads = server.manifestReads.length;
    for (final address in [
      '$home/app/off',
      '$home/app/hidden',
      '$home/app/recipes?token=secret',
      '$home/app/recipes/../recipes',
      '$home/app/recipes/page',
      '$home/app/missing',
      '$home/app/files?x=1',
      '$home/app/files#fragment',
      '$home/app/recipes/../files',
      'https://other.example.org/app/files',
      'https://me@home.example.org/app/files',
    ]) {
      await paste(tester, address);
      await submit(tester);
      expect(onLinkScreen(), isTrue, reason: address);
      expect(filesIsOpen(), isFalse);
    }
    expect(server.manifestReads, hasLength(reads));
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('clear_link_resets_the_field_until_open', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    final clear = find.byTooltip('Clear link');
    expect(clear, findsNothing);
    await paste(tester, 'https://other.example.net/app/files/folder/$folderId');
    await submit(tester);
    expect(refusal('another server'), findsOneWidget);
    final reads = server.manifestReads.length;
    await tester.tap(clear);
    await idle(tester);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.controller!.text, isEmpty);
    expect(field.focusNode!.hasFocus, isTrue);
    expect(clear, findsNothing);
    expect(refusal('another server'), findsNothing);
    expect(server.manifestReads, hasLength(reads));
    expect(server.resolves, isEmpty);

    await paste(tester, folderLink);
    final gate = server.holdNextResolve = Completer<void>();
    await tester.tap(find.widgetWithText(FilledButton, 'Open'));
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    final button = tester.widget<IconButton>(
      find.ancestor(
        of: find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'close'),
        matching: find.byType(IconButton),
      ),
    );
    gate.complete();
    expect(button.onPressed, isNull);
    await idle(tester);
    expect(routePushes().last, contains('/folder/$folderId'));
  });

  testWidgets('escape_from_review_actions_returns_to_link', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    final field = tester.widget<TextField>(find.byType(TextField));
    for (final (address, label) in [
      (folderLink, 'Copy shortcut link'),
      (folderLink, 'Open'),
      (PrivateLink.shortcut(Uri.parse(folderLink))!, 'Review shortcut'),
    ]) {
      await paste(tester, address);
      final action = Focus.of(tester.element(find.text(label)));
      action.requestFocus();
      await tester.pump();
      expect(action.hasPrimaryFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await idle(tester);
      expect(field.controller!.text, isEmpty);
      expect(field.focusNode!.hasFocus, isTrue);
      expect(onLinkScreen(), isTrue);
    }
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('escape_clears_only_the_editable_link', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    await paste(tester, 'https://other.example.net/app/files/folder/$folderId');
    await submit(tester);
    expect(refusal('another server'), findsOneWidget);
    final field = tester.widget<TextField>(find.byType(TextField));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(field.controller!.text, isEmpty);
    expect(field.focusNode!.hasFocus, isTrue);
    expect(refusal('another server'), findsNothing);
    expect(server.resolves, isEmpty);

    await paste(tester, folderLink);
    final gate = server.holdNextResolve = Completer<void>();
    await tester.tap(find.widgetWithText(FilledButton, 'Open'));
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );
    field.focusNode!.requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    gate.complete();
    expect(field.controller!.text, folderLink);
    await idle(tester);
    expect(routePushes().last, contains('/folder/$folderId'));
  });

  testWidgets('a_pasted_folder_link_opens_that_folder_in_files', (
    tester,
  ) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);

    await paste(tester, folderLink);
    await submit(tester);

    expect(onLinkScreen(), isFalse, reason: 'the screen closes once it opened');
    expect(filesIsOpen(), isTrue, reason: 'the Files tab is showing');
    expect(routePushes().last, contains('"path":"/folder/$folderId"'));
    expect(server.resolves.single.ids, [folderId]);
    expect(server.resolves.single.household, homeId);
    expect(server.manifestReads.last, homeId);
    expect(launched, isEmpty, reason: 'nothing was sent to the browser');
  });

  testWidgets('a_pasted_file_link_opens_that_file_in_files', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);

    await paste(tester, '  $fileLink \n');
    await submit(tester);

    expect(routePushes().last, contains('"path":"/file/$fileId"'));
  });

  testWidgets('back_after_an_opened_link_returns_to_where_files_was', (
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
    await openShell(tester);
    await mountFiles(tester);
    page().post(
      bridgeChannelName,
      jsonEncode({
        'id': 3,
        'method': 'navigate',
        'args': {'path': '/docs', 'replace': false},
      }),
    );
    await tester.pump();
    await openLinkScreen(tester);
    await paste(tester, folderLink);
    await submit(tester);

    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(page().scripts.last, contains('"path":"/docs"'));
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(page().scripts.last, contains('"path":"/"'));
    expect(leftHub, 0);
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(leftHub, 1, reason: 'with no earlier folder Back leaves Hub');
  });

  testWidgets('a_link_opened_while_files_is_still_opening_is_not_lost', (
    tester,
  ) async {
    await openShell(tester);
    await openLinkScreen(tester);
    await paste(tester, folderLink);
    await submit(tester);
    await settle(
      tester,
      done: () => page().pages.any((p) => p.baseUrl != null),
    );

    expect(routePushes(), isEmpty, reason: 'the page may have no handler yet');
    await mountFiles(tester);
    expect(routePushes().single, contains('"path":"/folder/$folderId"'));
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(routePushes().last, contains('"path":"/"'));
  });

  group('a link that is not opened says so, next to the text', () {
    Future<void> refused(
      WidgetTester tester,
      String text,
      String message, {
      bool mounts = true,
    }) async {
      await openShell(tester);
      if (mounts) await mountFiles(tester);
      final before = mounts ? routePushes().length : 0;
      await openLinkScreen(tester);
      await paste(tester, text);
      await submit(tester);

      expect(refusal(message), findsOneWidget);
      expect(find.byType(TextField), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        text,
        reason: 'the person can correct what they pasted',
      );
      if (mounts) expect(routePushes(), hasLength(before));
      expect(launched, isEmpty);
    }

    testWidgets('nothing_pasted', (tester) async {
      await refused(tester, '', 'Paste an app address or Files link first.');
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_link_to_another_server_sends_nothing_anywhere', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;
      await openLinkScreen(tester);
      await paste(
        tester,
        'https://other.example.net/app/files/folder/$folderId',
      );
      await submit(tester);

      expect(refusal('another server'), findsOneWidget);
      expect(server.manifestReads, hasLength(manifests));
      expect(server.resolves, isEmpty, reason: 'not even to us');
    });

    testWidgets('a_link_with_a_sign_in_in_it_is_never_echoed_or_sent', (
      tester,
    ) async {
      await openShell(tester);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;
      await openLinkScreen(tester);
      await paste(
        tester,
        'https://alex:hunter2@home.example.org/app/files/folder/$folderId',
      );
      await submit(tester);

      expect(refusal('carries a sign-in'), findsOneWidget);
      expect(
        find.byWidgetPredicate(
          (w) => w is Text && (w.data ?? '').contains('hunter2'),
        ),
        findsNothing,
        reason: 'only the field the person typed holds it',
      );
      expect(server.manifestReads, hasLength(manifests));
      expect(server.resolves, isEmpty);
    });

    testWidgets('another_module_is_not_files', (tester) async {
      await refused(
        tester,
        '$home/app/photos/asset/stube:photos:asset:${uuid}03',
        'Use a Files folder or file link',
      );
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_folder_the_household_cannot_see_is_not_found', (
      tester,
    ) async {
      server.objects[homeId] = {};
      await refused(tester, folderLink, "isn't available in Flat");
      expect(server.resolves.single.ids, [folderId]);
    });

    testWidgets('a_folder_of_another_household_is_not_found_here', (
      tester,
    ) async {
      server.objects[cabinId] = {folderId: server.objects[homeId]![folderId]!};
      server.objects[homeId] = {};
      await refused(tester, folderLink, "isn't available in Flat");
      expect(server.resolves.single.household, homeId);
    });

    testWidgets('files_the_session_may_not_read_is_denied_before_any_lookup', (
      tester,
    ) async {
      server.filesAuthorized = false;
      await refused(
        tester,
        folderLink,
        "You don't have access to Files",
        mounts: false,
      );
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_lookup_the_server_refuses_is_denied', (tester) async {
      server.resolveStatus = 403;
      await refused(tester, folderLink, "You don't have access to Files");
    });

    testWidgets('a_lookup_that_fails_offers_try_again', (tester) async {
      server.resolveStatus = 503;
      await refused(tester, folderLink, "Couldn't check that link");
      server.resolveStatus = null;
      await submit(tester);
      expect(routePushes().last, contains('/folder/$folderId'));
    });

    testWidgets('a_server_whose_files_has_no_bundle_cannot_open_links', (
      tester,
    ) async {
      server.filesBundleContract = null;
      await refused(
        tester,
        folderLink,
        "can't open this link in Hub yet",
        mounts: false,
      );
      expect(server.resolves, isEmpty);
    });
  });

  testWidgets('the_household_that_is_active_decides_what_is_visible', (
    tester,
  ) async {
    server.objects[cabinId] = {};
    await openShell(tester);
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
    await openLinkScreen(tester);
    await paste(tester, folderLink);
    await submit(tester);

    expect(refusal("isn't available in Cabin"), findsOneWidget);
    expect(server.resolves.single.household, cabinId);
    expect(server.manifestReads.last, cabinId);
  });

  testWidgets('an_answer_after_the_screen_closed_opens_nothing', (
    tester,
  ) async {
    await openShell(tester);
    await mountFiles(tester);
    final before = routePushes().length;
    await openLinkScreen(tester);
    await paste(tester, folderLink);
    final gate = server.holdNextResolve = Completer<void>();
    await tester.tap(find.widgetWithText(FilledButton, 'Open'));
    await settleOrFail(
      tester,
      done: () => server.resolves.isNotEmpty,
      what: 'the link to be resolved',
    );

    await tester.pageBack();
    await idle(tester);
    gate.complete();
    await settle(tester);

    expect(routePushes(), hasLength(before));
  });

  testWidgets('browser_only_household_reviews_pasted_address', (tester) async {
    server.modules[homeId] = [
      navModule('recipes', 'Recipes', icon: 'file-text'),
    ];
    await openShell(tester);
    await openLinkScreen(tester);
    expect(find.textContaining('Files'), findsNothing);
    await paste(tester, folderLink);
    expect(find.text('Copy shortcut link'), findsNothing);
    await submit(tester);
    expect(find.textContaining("Files isn't available here"), findsOneWidget);
    await paste(tester, '$home/app/recipes');
    await submit(tester);
    expect(onLinkScreen(), isFalse);
    expect(find.text('Opens in your browser.'), findsOneWidget);
    expect(launched, isEmpty);
    expect(server.resolves, isEmpty);
  });

  for (final (source, link) in [
    ('shared', '$home/app/recipes'),
    ('shortcut', PrivateLink.shortcut(Uri.parse('$home/app/recipes'))!),
  ]) {
    testWidgets(
      '${source}_browser_address_without_files_waits_for_confirmation',
      (tester) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, hosted: false, shared: inbox);
        inbox.offer(link);
        await idle(tester);
        expect(onLinkScreen(), isTrue);
        expect(launched, isEmpty);
        await submit(tester);
        expect(onLinkScreen(), isFalse);
        expect(launched, isEmpty);
        await tester.tap(find.text('Open in browser'));
        await idle(tester);
        expect(launched, [Uri.parse('$home/app/recipes')]);
        expect(server.resolves, isEmpty);
      },
    );
  }

  testWidgets('paste_title_and_link_on_separate_lines', (tester) async {
    await openShell(tester, hosted: false);
    await openLinkScreen(tester);
    const message = 'Shopping list\n$home/app/recipes';
    await paste(tester, message);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.controller!.text, message);
    await tester.tap(find.text('Use link only'));
    await idle(tester);
    expect(field.controller!.text, '$home/app/recipes');
    expect(onLinkScreen(), isTrue);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await idle(tester);
    expect(find.text('Open in browser'), findsOneWidget);
    expect(launched, isEmpty);
  });

  testWidgets('never_join_a_split_address', (tester) async {
    await openShell(tester);
    await mountFiles(tester);
    await openLinkScreen(tester);
    await paste(tester, folderLink.replaceFirst('/folder/', '/fol\nder/'));
    expect(find.text('Use link only'), findsNothing);
    expect(find.text('Copy shortcut link'), findsNothing);
    await submit(tester);
    expect(onLinkScreen(), isTrue);
    expect(server.resolves, isEmpty);
    expect(launched, isEmpty);
  });

  testWidgets('keep_app_address_without_files', (tester) async {
    final inbox = SharedLinkInbox();
    await openShell(tester, hosted: false, shared: inbox);
    const message = 'Shopping list\n$home/app/recipes';
    inbox.offer(message);
    await idle(tester);
    final field = tester.widget<TextField>(find.byType(TextField));
    expect(field.controller!.text, message);
    await tester.tap(find.text('Use link only'));
    await idle(tester);
    expect(field.controller!.text, '$home/app/recipes');
    expect(field.focusNode!.hasFocus, isTrue);
    expect(onLinkScreen(), isTrue);
    expect(find.text('Use link only'), findsNothing);
    expect(launched, isEmpty);
    await submit(tester);
    expect(launched, isEmpty);
    await tester.tap(find.text('Open in browser'));
    await idle(tester);
    expect(launched, [Uri.parse('$home/app/recipes')]);
    expect(server.resolves, isEmpty);
  });

  testWidgets('reject_unavailable_app_messages', (tester) async {
    final inbox = SharedLinkInbox();
    await openShell(tester, hosted: false, shared: inbox);
    for (final message in [
      'Visit $home/app/missing',
      'Visit $home/app/recipes?secret=1',
      'Visit https://other.example/app/recipes',
      'Visit $home/app/recipes $folderLink',
      'Visit $folderLink',
    ]) {
      inbox.offer(message);
      await idle(tester);
      expect(onLinkScreen(), isFalse);
    }
    expect(launched, isEmpty);
    expect(server.resolves, isEmpty);
  });

  testWidgets('no_tab_has_no_link_action', (tester) async {
    server.modules[homeId] = [];
    await openShell(tester, hosted: false);
    expect(find.text('Modules'), findsOneWidget);
    expect(find.text('Open a link'), findsNothing);
  });

  testWidgets('pasting_is_the_persons_own_act_and_reads_no_clipboard', (
    tester,
  ) async {
    final clipboardReads = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        // `hasStrings` is the framework's yes/no probe for its paste button.
        if (call.method == 'Clipboard.getData') clipboardReads.add(call.method);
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
    await openLinkScreen(tester);

    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      isEmpty,
      reason: 'the field starts empty',
    );
    await paste(tester, folderLink);
    await submit(tester);

    expect(clipboardReads, isEmpty);
  });

  testWidgets('the_screen_is_usable_by_name_target_size_and_large_text', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await openShell(tester, textScale: 2);
    await mountFiles(tester);
    await openLinkScreen(tester);
    await paste(tester, 'https://other.example.net/app/files/folder/$folderId');
    await submit(tester);

    expect(tester.takeException(), isNull, reason: 'no overflow at 200 % text');
    final field = tester.getSemantics(find.byType(TextField));
    expect(field.label, contains('Link'));
    expect(field.hint, contains('another server'));
    expect(
      tester.getSize(find.widgetWithText(FilledButton, 'Open')).height,
      greaterThanOrEqualTo(48),
    );
    handle.dispose();
  });

  /// A link shared from another app (task 26.1b): the same screen, check and opener as a pasted
  /// link, with the text already in the field and nothing opened until the person says so.
  group('a link shared from another app', () {
    String fieldText(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField)).controller!.text;

    Finder reviewScreen() => find.byType(OpenLinkPage);

    testWidgets(
      'a_shared_link_is_reviewed_and_opens_only_when_the_person_says_so',
      (tester) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, shared: inbox);
        await mountFiles(tester);
        final manifests = server.manifestReads.length;
        final pushes = routePushes().length;

        inbox.offer(folderLink);
        await idle(tester);

        expect(reviewScreen(), findsOneWidget);
        expect(fieldText(tester), folderLink);
        expect(find.text('Copy shortcut link'), findsOneWidget);
        expect(find.textContaining('Another app shared this'), findsOneWidget);
        expect(
          server.manifestReads,
          hasLength(manifests),
          reason: 'no check yet',
        );
        expect(server.resolves, isEmpty);
        expect(routePushes(), hasLength(pushes), reason: 'Files has not moved');

        await submit(tester);

        expect(routePushes().last, contains('/folder/$folderId'));
        expect(server.resolves.single.ids, [folderId]);
        expect(reviewScreen(), findsNothing);
        expect(inbox.hasPending, isFalse);
      },
    );

    testWidgets(
      'a_link_shared_before_the_modules_load_is_reviewed_once_they_have',
      (tester) async {
        final inbox = SharedLinkInbox()..offer(fileLink);
        final gate = server.holdNextModules = Completer<void>();
        tester.view.physicalSize = const Size(390, 844);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: ModuleShell(
              session: session,
              sessions: sessions,
              httpClient: server.client,
              webSession: cleanup,
              loadHostPage: () async => assets,
              sharedLinks: inbox,
              onSignInAgain: () {},
              onSignedOut: (_, _) {},
            ),
          ),
        );
        await idle(tester);
        expect(
          reviewScreen(),
          findsNothing,
          reason: 'the household is unknown',
        );
        expect(inbox.hasPending, isFalse, reason: 'the shell holds it now');

        gate.complete();
        await settle(tester, done: () => reviewScreen().evaluate().isNotEmpty);

        expect(fieldText(tester), fileLink);
        expect(server.resolves, isEmpty);
      },
    );

    testWidgets('closing_the_review_opens_nothing_and_nothing_comes_back', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final pushes = routePushes().length;
      inbox.offer(folderLink);
      await idle(tester);

      await tester.pageBack();
      await idle(tester);
      // The app goes away and returns, as when it is switched back to.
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
      await idle(tester);

      expect(reviewScreen(), findsNothing);
      expect(routePushes(), hasLength(pushes));
      expect(server.resolves, isEmpty);
      expect(inbox.hasPending, isFalse);
    });

    testWidgets('a_newer_share_replaces_the_review_of_an_older_one', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);

      inbox.offer(folderLink);
      await idle(tester);
      inbox.offer(fileLink);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));

      expect(reviewScreen(), findsOneWidget);
      expect(fieldText(tester), fileLink);
      await tester.pageBack();
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      expect(reviewScreen(), findsNothing, reason: 'one screen, not a pile');
    });

    testWidgets(
      'a_shared_link_to_another_server_sends_nothing_and_is_not_echoed',
      (tester) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, shared: inbox);
        await mountFiles(tester);
        final manifests = server.manifestReads.length;
        final other = 'https://other.example.net/app/files/folder/$folderId';

        inbox.offer(other);
        await idle(tester);
        await submit(tester);

        expect(refusal('another server'), findsOneWidget);
        expect(
          find.byWidgetPredicate(
            (w) => w is Text && (w.data ?? '').contains('other.example.net'),
          ),
          findsNothing,
          reason: 'only the field holds it',
        );
        expect(server.manifestReads, hasLength(manifests));
        expect(server.resolves, isEmpty);
      },
    );

    for (final share in ['', folderLink.padRight(2049)]) {
      testWidgets('a_long_share_cannot_become_a_valid_link_${share.length}', (
        tester,
      ) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, shared: inbox);
        await mountFiles(tester);
        inbox.offer(share);
        await idle(tester);
        expect(find.textContaining('too long'), findsOneWidget);
        await submit(tester);
        expect(server.resolves, isEmpty);
        expect(routePushes().where((p) => p.contains(folderId)), isEmpty);
      });
    }
    testWidgets('keep_one_files_link_for_review', (tester) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final reads = server.manifestReads.length;
      inbox.offer('Holiday plans\n$folderLink\nFor tomorrow');
      await idle(tester);
      expect(fieldText(tester), startsWith('Holiday plans'));
      await submit(tester);
      expect(refusal("isn't a web link"), findsOneWidget);
      await tester.tap(find.text('Use link only'));
      await idle(tester);
      expect(fieldText(tester), folderLink);
      expect(
        tester.widget<TextField>(find.byType(TextField)).focusNode!.hasFocus,
        isTrue,
      );
      expect(find.text('Use link only'), findsNothing);
      expect(refusal("isn't a web link"), findsNothing);
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(onLinkScreen(), isTrue);
      await submit(tester);
      expect(routePushes().last, contains('/folder/$folderId'));
    });

    testWidgets('never_guess_between_links', (tester) async {
      await openShell(tester);
      await mountFiles(tester);
      await openLinkScreen(tester);
      for (final message in [
        folderLink,
        '$folderLink $fileLink',
        'https://other.example $folderLink',
        'See ${folderLink.replaceFirst(home, "https://other.example")}',
        'See $folderLink?secret=1',
        'See ${PrivateLink.shortcut(Uri.parse(folderLink))}',
        'See $folderLink'.padRight(2049),
      ]) {
        await paste(tester, message);
        expect(find.text('Use link only'), findsNothing);
      }
      expect(server.resolves, isEmpty);
    });

    testWidgets(
      'shared_text_that_is_not_one_link_is_refused_and_can_be_corrected',
      (tester) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, shared: inbox);
        await mountFiles(tester);

        inbox.offer('Look at this\n$folderLink');
        await idle(tester);
        await submit(tester);

        expect(refusal("isn't a web link"), findsOneWidget);
        expect(server.resolves, isEmpty);
        expect(routePushes().where((p) => p.contains(folderId)), isEmpty);

        await tester.tap(find.byTooltip('Clear link'));
        await idle(tester);
        expect(fieldText(tester), isEmpty);
        expect(refusal("isn't a web link"), findsNothing);
        expect(server.resolves, isEmpty);

        // Paste just the link and open it.
        await paste(tester, folderLink);
        await submit(tester);
        expect(routePushes().last, contains('/folder/$folderId'));
      },
    );

    testWidgets(
      'a_link_the_household_cannot_see_is_not_found_after_a_share_too',
      (tester) async {
        final inbox = SharedLinkInbox();
        server.objects[homeId]!.remove(folderId);
        await openShell(tester, shared: inbox);
        await mountFiles(tester);
        final pushes = routePushes().length;

        inbox.offer(folderLink);
        await idle(tester);
        await submit(tester);

        expect(refusal("isn't available in"), findsOneWidget);
        expect(routePushes(), hasLength(pushes));
      },
    );

    testWidgets('a_share_is_dropped_for_good_when_the_modules_cannot_be_read', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      server.modulesStatus = 503;
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server.client,
            webSession: cleanup,
            loadHostPage: () async => assets,
            sharedLinks: inbox,
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
          ),
        ),
      );
      await idle(tester);
      inbox.offer(folderLink);
      await idle(tester);

      // The server recovers and the app is brought back to the front.
      server.modulesStatus = null;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );
      await idle(tester);

      expect(reviewScreen(), findsNothing, reason: 'it is not kept for later');
      expect(server.resolves, isEmpty);
    });

    testWidgets(
      'a_share_during_a_household_switch_is_dropped_and_never_shown',
      (tester) async {
        final inbox = SharedLinkInbox();
        await openShell(tester, shared: inbox);
        await mountFiles(tester);
        await chooseSettings(tester);
        await settle(
          tester,
          done: () => find.text('Household').evaluate().isNotEmpty,
        );
        await tester.pumpAndSettle();
        final gate = server.holdExchange = Completer<void>();
        await tester.tap(find.text('Household'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.descendant(
            of: find.byType(StubeSheet),
            matching: find.text('Cabin'),
          ),
        );
        await settle(
          tester,
          done: () => find.text('Switching to Cabin…').evaluate().isNotEmpty,
        );

        inbox.offer(folderLink);
        await tester.pump();
        gate.complete();
        await settle(
          tester,
          done: () => find.text('Switched to Cabin').evaluate().isNotEmpty,
        );
        await idle(tester);

        expect(reviewScreen(), findsNothing);
        expect(inbox.hasPending, isFalse);
        expect(server.resolves, isEmpty);
      },
    );

    testWidgets('without_hosted_files_a_share_says_so_and_opens_nothing', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, hosted: false, shared: inbox);

      inbox.offer(folderLink);
      await idle(tester);

      expect(reviewScreen(), findsNothing);
      expect(find.textContaining("Files isn't available here"), findsOneWidget);
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty, reason: 'a link never goes to the browser');
    });

    testWidgets('the_shared_screen_is_usable_at_large_text', (tester) async {
      final handle = tester.ensureSemantics();
      final inbox = SharedLinkInbox();
      await openShell(tester, textScale: 2, shared: inbox);
      await mountFiles(tester);

      inbox.offer(folderLink);
      await idle(tester);

      expect(
        tester.takeException(),
        isNull,
        reason: 'no overflow at 200 % text',
      );
      expect(find.bySemanticsLabel('Link'), findsOneWidget);
      expect(
        tester.getSize(find.widgetWithText(FilledButton, 'Open')).height,
        greaterThanOrEqualTo(48),
      );
      handle.dispose();
    });
  });

  // The app's own scheme link (task 26.1c) reaches the inbox as the shared text does; these are
  // the journeys behind it, against the same screen and check.
  group('a link another tool built with the app scheme', () {
    String fieldText(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField)).controller!.text;

    String wrap(String url) =>
        'dev.stube.general:/open?url=${Uri.encodeComponent(url)}';

    Finder reviewScreen() => find.byType(OpenLinkPage);

    Future<void> startReview(WidgetTester tester) async {
      await openShell(tester);
      await mountFiles(tester);
      await openLinkScreen(tester);
    }

    Future<void> inspect(WidgetTester tester) async {
      await tester.tap(find.widgetWithText(FilledButton, 'Review shortcut'));
      await idle(tester);
    }

    (List<String>, List<String>) recordActions(
      WidgetTester tester, {
      bool failFirst = false,
    }) {
      const channel = MethodChannel('dev.fluttercommunity.plus/share');
      final messenger = tester.binding.defaultBinaryMessenger;
      final shared = <String>[];
      final copies = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        shared.add((call.arguments as Map)['text'] as String);
        if (failFirst && shared.length == 1) {
          throw PlatformException(code: 'denied');
        }
        return '';
      });
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copies.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        messenger.setMockMethodCallHandler(SystemChannels.platform, null);
      });
      return (shared, copies);
    }

    testWidgets('share_reviewed_app_address', (tester) async {
      server.modules[homeId] = [
        navModule('recipes', 'Recipes', icon: 'file-text'),
      ];
      await openShell(tester);
      await openLinkScreen(tester);
      final reads = server.manifestReads.length;
      final web = '$home/app/recipes';
      final share = find.byTooltip('Share Recipes address');
      final (shared, copies) = recordActions(tester);
      await paste(tester, wrap(web));
      expect(share, findsNothing);
      await inspect(tester);
      await tester.tap(share);
      await tester.pump();
      await tester.tap(find.byTooltip('Copy Recipes address'));
      await tester.pump();
      await tester.tap(find.text('Copy shortcut link'));
      await tester.pump();
      expect(shared, [web]);
      expect(copies, [web, wrap(web)]);
      for (final invalid in [
        'https://other.example/app/recipes',
        '$web?secret=1',
        '$web#x',
        '$web/page',
        '$home/app/files',
      ]) {
        await paste(tester, invalid);
        expect(share, findsNothing);
        expect(find.text('Copy shortcut link'), findsNothing);
      }
      expect(onLinkScreen(), isTrue);
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('share_reviewed_files_address_without_opening', (tester) async {
      await startReview(tester);
      final reads = server.manifestReads.length;
      final (shared, copies) = recordActions(tester, failFirst: true);
      final share = find.byTooltip('Share Files folder address');
      final copy = find.byTooltip('Copy Files folder address');
      await paste(tester, wrap(folderLink.replaceAll('stube:', 'stube%3A')));
      expect(share, findsNothing);
      expect(copy, findsNothing);
      await inspect(tester);
      expect(shared, isEmpty);
      expect(copies, isEmpty);
      await tester.tap(copy);
      await tester.pump();
      expect(copies, [folderLink]);
      await tester.tap(share);
      await tester.pump();
      final error = find.text("Couldn't open the share sheet. Try again.");
      expect(error, findsOneWidget);
      await tester.tap(share);
      await tester.pump();
      expect(error, findsNothing);
      expect(shared, [folderLink, folderLink]);
      await paste(tester, fileLink);
      await tester.tap(find.byTooltip('Share Files file address'));
      await tester.pump();
      expect(shared.last, fileLink);
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
      expect(onLinkScreen(), isTrue);
    });

    testWidgets('review_pasted_shortcut_before_lookup', (tester) async {
      await startReview(tester);
      final reads = server.manifestReads.length;
      await paste(tester, wrap(folderLink));
      await inspect(tester);
      expect(fieldText(tester), folderLink);
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
      await submit(tester);
      expect(server.resolves.single.ids, [folderId]);
      expect(routePushes().last, contains('/folder/$folderId'));
    });

    testWidgets('review_shortcut_replacing_shared_text', (tester) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      inbox.offer(fileLink);
      await idle(tester);
      final reads = server.manifestReads.length;
      await tester.tap(find.byTooltip('Clear link'));
      await tester.pump();
      await paste(tester, wrap(folderLink));
      await inspect(tester);
      expect(fieldText(tester), folderLink);
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
      await submit(tester);
      expect(server.resolves.single.ids, [folderId]);
    });

    testWidgets('untouched_shared_shortcut_is_not_decoded_twice', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      inbox.offer(wrap(wrap(folderLink)));
      await idle(tester);
      expect(fieldText(tester), wrap(folderLink));
      expect(find.text('Review shortcut'), findsNothing);
      await submit(tester);
      expect(fieldText(tester), wrap(folderLink));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('keyboard_review_uses_the_edited_address', (tester) async {
      await startReview(tester);
      await paste(
        tester,
        PrivateLink.shortcut(Uri.parse('$home/app/recipes'))!,
      );
      await tester.testTextInput.receiveAction(TextInputAction.go);
      await idle(tester);
      expect(fieldText(tester), '$home/app/recipes');
      expect(launched, isEmpty);
      await paste(tester, 'https://other.example.net/app/recipes');
      await submit(tester);
      expect(reviewScreen(), findsOneWidget);
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
      await paste(tester, '$home/app/recipes');
      await submit(tester);
      expect(find.text('Opens in your browser.'), findsOneWidget);
      expect(launched, isEmpty);
    });

    testWidgets('reject_nested_and_malformed_shortcuts', (tester) async {
      await startReview(tester);
      final reads = server.manifestReads.length;
      for (final raw in [
        wrap(wrap(folderLink)),
        wrap('file:///tmp/x'),
        '${wrap(folderLink)}&url=x',
        'dev.stube.general:/open?url=%zz',
      ]) {
        await paste(tester, raw);
        await inspect(tester);
        expect(fieldText(tester), raw);
        expect(
          find.text(const EnglishHubTexts().linkNotForHub),
          findsOneWidget,
        );
      }
      expect(server.manifestReads, hasLength(reads));
      expect(server.resolves, isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('the_web_address_is_reviewed_and_opens_only_on_open', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;
      final pushes = routePushes().length;

      inbox.offer(wrap(folderLink));
      await idle(tester);

      expect(reviewScreen(), findsOneWidget);
      expect(
        fieldText(tester),
        folderLink,
        reason: 'the person sees the address',
      );
      expect(
        server.manifestReads,
        hasLength(manifests),
        reason: 'no check yet',
      );
      expect(server.resolves, isEmpty);
      expect(routePushes(), hasLength(pushes));

      await submit(tester);

      expect(routePushes().last, contains('/folder/$folderId'));
      expect(server.resolves.single.ids, [folderId]);
    });

    testWidgets('a_link_to_another_server_sends_nothing_and_is_not_echoed', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;

      inbox.offer(wrap('https://other.example.net/app/files/folder/$folderId'));
      await idle(tester);
      await submit(tester);

      expect(refusal('another server'), findsOneWidget);
      expect(
        find.byWidgetPredicate(
          (w) => w is Text && (w.data ?? '').contains('other.example.net'),
        ),
        findsNothing,
      );
      expect(server.manifestReads, hasLength(manifests));
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_folder_the_household_cannot_see_is_not_found', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      server.objects[homeId]!.remove(folderId);
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final pushes = routePushes().length;

      inbox.offer(wrap(folderLink));
      await idle(tester);
      await submit(tester);

      expect(refusal("isn't available in"), findsOneWidget);
      expect(routePushes(), hasLength(pushes));
    });

    testWidgets('a_wrapper_that_is_not_the_exact_shape_shows_nothing', (
      tester,
    ) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      await mountFiles(tester);
      final manifests = server.manifestReads.length;

      for (final bad in [
        'dev.stube.general://evil/open?url=${Uri.encodeComponent(folderLink)}',
        '${wrap(folderLink)}&url=${Uri.encodeComponent(fileLink)}',
        'dev.stube.general:/open?url=$folderLink',
      ]) {
        inbox.offer(bad);
        await idle(tester);
      }

      expect(reviewScreen(), findsNothing);
      expect(inbox.hasPending, isFalse);
      expect(server.manifestReads, hasLength(manifests));
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_refused_wrapper_does_not_leave_an_older_share_waiting', (
      tester,
    ) async {
      final inbox = SharedLinkInbox()
        ..offer(folderLink)
        ..offer('dev.stube.general:/open?url=%zz');

      expect(inbox.hasPending, isFalse);
      expect(inbox.take(), isNull);
    });
  });
  group('a Files link tapped on the app-link domain', () {
    // Android hands the whole tapped address to the same inbox as a share (26.1e).
    String fieldText(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField)).controller!.text;

    Finder reviewScreen() => find.byType(OpenLinkPage);

    Future<SharedLinkInbox> tapped(
      WidgetTester tester,
      String link, {
      bool mounts = true,
    }) async {
      final inbox = SharedLinkInbox();
      await openShell(tester, shared: inbox);
      if (mounts) await mountFiles(tester);
      inbox.offer(link);
      await idle(tester);
      return inbox;
    }

    testWidgets(
      'a_tapped_folder_and_file_link_open_only_when_the_person_says_so',
      (tester) async {
        for (final (link, route) in [
          (folderLink, '/folder/$folderId'),
          (fileLink, '/file/$fileId'),
        ]) {
          await tapped(tester, link);
          final pushes = routePushes().length;

          expect(reviewScreen(), findsOneWidget);
          expect(fieldText(tester), link);
          expect(
            server.resolves,
            isEmpty,
            reason: 'nothing is checked on arrival',
          );

          await submit(tester);

          expect(routePushes().skip(pushes).single, contains(route));
          server.resolves.clear();
          await tester.pumpWidget(const SizedBox());
          platform.controllers.clear();
        }
      },
    );

    testWidgets(
      'a_link_of_the_app_link_domain_for_another_server_opens_nothing',
      (tester) async {
        await tapped(
          tester,
          'https://stube.58lab.org/app/files/folder/$folderId',
        );
        final manifests = server.manifestReads.length;
        final pushes = routePushes().length;

        await submit(tester);

        expect(refusal('another server'), findsOneWidget);
        expect(server.manifestReads, hasLength(manifests));
        expect(server.resolves, isEmpty, reason: 'not even to us');
        expect(routePushes(), hasLength(pushes));
      },
    );

    for (final (name, link, message) in [
      (
        'a_query',
        '$folderLink?next=https://evil.example',
        "isn't a Files folder",
      ),
      ('a_fragment', '$folderLink#x', "isn't a Files folder"),
      (
        'an_encoded_separator',
        '$home/app/files/folder/$folderId%2F..%2F..',
        "isn't a Files folder",
      ),
      (
        'another_kind_of_id',
        '$home/app/files/file/$folderId',
        "isn't a Files folder",
      ),
      (
        'a_sign_in_in_it',
        'https://alex:hunter2@home.example.org/app/files/folder/$folderId',
        'carries a sign-in',
      ),
    ]) {
      testWidgets('a_malformed_link_with_${name}_opens_nothing', (
        tester,
      ) async {
        await tapped(tester, link);
        final manifests = server.manifestReads.length;
        final pushes = routePushes().length;

        await submit(tester);

        expect(refusal(message), findsOneWidget);
        expect(
          find.byWidgetPredicate(
            (w) => w is Text && (w.data ?? '').contains('hunter2'),
          ),
          findsNothing,
        );
        expect(server.manifestReads, hasLength(manifests));
        expect(server.resolves, isEmpty);
        expect(routePushes(), hasLength(pushes));
      });
    }

    testWidgets('files_the_session_may_not_read_is_denied_before_any_lookup', (
      tester,
    ) async {
      server.filesAuthorized = false;
      await tapped(tester, folderLink, mounts: false);

      await submit(tester);

      expect(refusal("You don't have access to Files"), findsOneWidget);
      expect(server.resolves, isEmpty);
    });

    testWidgets('a_folder_the_household_cannot_see_is_not_found', (
      tester,
    ) async {
      server.objects[homeId] = {};
      await tapped(tester, folderLink);
      final pushes = routePushes().length;

      await submit(tester);

      expect(refusal("isn't available in Flat"), findsOneWidget);
      expect(routePushes(), hasLength(pushes));
    });

    testWidgets('an_answer_after_the_review_closed_opens_nothing', (
      tester,
    ) async {
      await tapped(tester, folderLink);
      final before = routePushes().length;
      final gate = server.holdNextResolve = Completer<void>();
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await settleOrFail(
        tester,
        done: () => server.resolves.isNotEmpty,
        what: 'the link to be resolved',
      );

      await tester.pageBack();
      await idle(tester);
      gate.complete();
      await settle(tester);

      expect(routePushes(), hasLength(before));
    });
  });

  for (final (language, intro, denied) in [
    (
      StubeLanguage.german,
      'Füge eine Adresse aus Einstellungen → Apps oder einen Link zu einem '
          'Ordner oder einer Datei auf home.example.org ein.',
      'Dieser Ordner oder diese Datei ist im Haushalt „Flat“ nicht verfügbar. '
          'Vielleicht wurde der Inhalt gelöscht oder nicht mit dir geteilt, '
          'oder er gehört zu einem anderen Haushalt.',
    ),
    (
      StubeLanguage.germanFormal,
      'Fügen Sie eine Adresse aus Einstellungen → Apps oder einen Link zu '
          'einem Ordner oder einer Datei auf home.example.org ein.',
      'Dieser Ordner oder diese Datei ist im Haushalt „Flat“ nicht verfügbar. '
          'Vielleicht wurde der Inhalt gelöscht oder nicht mit Ihnen geteilt, '
          'oder er gehört zu einem anderen Haushalt.',
    ),
  ]) {
    testWidgets('the_page_for_a_link_is_in_${language.name}', (tester) async {
      server.objects[homeId] = {};
      await openShell(tester, language: language, textScale: 2);
      await chooseSettings(tester);
      final row = find.text('Link öffnen');
      await settle(tester, done: () => row.evaluate().isNotEmpty);
      await tester.ensureVisible(row);
      await tester.pump();
      await tester.tap(row);
      await idle(tester);

      Iterable<String?> said() => tester
          .widgetList<Text>(
            find.descendant(
              of: find.byType(OpenLinkPage),
              matching: find.byType(Text),
            ),
          )
          .map((text) => text.data);
      expect(
        said(),
        unorderedEquals([
          'Link öffnen',
          intro,
          'Link',
          'https://home.example.org/app/…',
          'Öffnen',
        ]),
      );

      await paste(tester, 'Schau mal: $folderLink');
      expect(said(), contains('Nur den Link verwenden'));
      expect(find.byTooltip('Link leeren'), findsOneWidget);
      await paste(tester, folderLink);
      await tester.ensureVisible(find.widgetWithText(FilledButton, 'Öffnen'));
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Öffnen'));
      await settle(tester, done: () => find.text(denied).evaluate().isNotEmpty);
      expect(find.text(denied), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }
}

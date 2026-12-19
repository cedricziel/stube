import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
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
      navModule('notes', 'Notes', icon: 'file-text'),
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
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: cleanup,
          loadHostPage: hosted ? () async => assets : null,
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
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
    );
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

  Iterable<String> routePushes() => page().scripts.where(
    (script) => script.contains('__stubeBridgePush("route"'),
  );

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  Future<void> openLinkScreen(WidgetTester tester) async {
    await tester.tap(inBar('Settings'));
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
      await refused(tester, '', 'Paste a Files link first.');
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
        'Only Files folder and file links',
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
    await tester.tap(inBar('Settings'));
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
    await settle(tester, done: () => server.resolves.isNotEmpty);

    await tester.pageBack();
    await idle(tester);
    gate.complete();
    await settle(tester);

    expect(routePushes(), hasLength(before));
  });

  testWidgets('the_action_is_absent_when_the_app_does_not_host_files', (
    tester,
  ) async {
    await openShell(tester, hosted: false);
    await tester.tap(inBar('Settings'));
    await settle(
      tester,
      done: () => find.text('Household').evaluate().isNotEmpty,
    );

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
}

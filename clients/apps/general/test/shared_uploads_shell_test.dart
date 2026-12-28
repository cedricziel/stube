// A PDF shared to Hub reaches the hosted Files page as upload claims (mobile-apps task 26.2e,
// amendment A19). The shell, the hosted-page host, the bridge and the share review are real; the
// server, the platform web view and the platform's share are fakes. The host's own rules are in
// `hosted_uploads_host_test.dart`.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/sharing/shared_files.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'share_review_test.dart' show FakeSource, filesTarget, pdf;
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

void main() {
  group('from the real shell', () {
    late Phone phone;
    late HouseholdServer server;
    late HostWebViewPlatform platform;
    late WebSessionCleanup cleanup;
    late AccountSession session;
    late AccountSessions sessions;
    late HostPageAssets assets;
    late Directory temp;
    late FakeSource source;
    late SharedFilesInbox inbox;
    late DateTime clock;
    var uploads = <String>[];
    Future<void>? gate;
    var nextId = 1;

    /// What a page's close guards answer when the app asks to replace it.
    var guardAllows = true;

    setUp(() async {
      platform = HostWebViewPlatform();
      WebViewPlatform.instance = platform;
      phone = await Phone.create();
      server = HouseholdServer()
        ..filesShareTargets = [filesTarget]
        ..filesBundleContract = '^1.3';
      cleanup = WebSessionCleanup(FakeCookieStore());
      final signedIn = await signInTo(
        phone,
        server.client,
        hooks: cleanup.hooks,
        signOutLockTimeout: const Duration(milliseconds: 150),
      );
      session = signedIn.session;
      sessions = signedIn.sessions;
      temp = Directory.systemTemp.createTempSync('share-host');
      source = FakeSource(temp, [pdf('one')]);
      inbox = SharedFilesInbox(hasHost: () => true);
      clock = DateTime.now().toUtc();
      uploads = [];
      gate = null;
      guardAllows = true;
      nextId = 1;
      platform.onCreate = (controller) => controller.onScript = (script) {
        const push = 'window.__stubeBridgePush("beforeClose", ';
        if (!script.startsWith(push)) return;
        final payload = jsonDecode(
          script.substring(push.length, script.length - 1),
        ) as Map<String, Object?>;
        controller.post(
          bridgeChannelName,
          jsonEncode({
            'id': 9000 + nextId++,
            'method': 'beforeClose.answer',
            'args': {'token': payload['token'], 'allow': guardAllows},
          }),
        );
      };
      const folder = '../../packages/stube_module/assets/host';
      assets = HostPageAssets(
        template: File('$folder/host.html').readAsStringSync(),
        bridge: File('$folder/host.js').readAsStringSync(),
      );
    });

    tearDown(() async {
      inbox.dispose();
      await phone.dispose();
      temp.deleteSync(recursive: true);
    });

    Future<UploadResult> upload({
      required String itemKey,
      required String blake3,
      required int size,
      required UploadSource source,
      Future<void>? cancel,
    }) async {
      uploads.add(itemKey);
      await gate;
      return UploadCompleted(
        BlobUploadCompletion(
          blake3: blake3,
          claimExpiresAt: clock.add(const Duration(minutes: 30)),
          sha256: 'aa' * 32,
          size: size,
          uploadId: 'upload-secret',
        ),
      );
    }

    Future<void> openShell(WidgetTester tester, {bool hosted = true}) async {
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
            loadHostPage: hosted ? () async => assets : null,
            sharedFiles: inbox,
            shareUpload: upload,
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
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

    HostController page() => platform.page;

    void post(String method, [Map<String, Object?> args = const {}]) =>
        page().post(
          bridgeChannelName,
          jsonEncode({'id': nextId++, 'method': method, 'args': args}),
        );

    /// The answer to the call with [id] on the newest page.
    Map<String, Object?>? answer(int id) {
      final prefix = 'window.__stubeBridgeReply($id, ';
      final scripts = page().scripts.where((s) => s.startsWith(prefix));
      if (scripts.isEmpty) return null;
      final body = scripts.last.substring(prefix.length);
      return jsonDecode(body.substring(0, body.length - 1))
          as Map<String, Object?>;
    }

    Future<void> idle(WidgetTester tester) async {
      for (var i = 0; i < 4; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    /// The Files page of the newest host reaches `ready`, as the bundle does.
    Future<void> mount(WidgetTester tester) async {
      await settle(
        tester,
        done: () =>
            platform.controllers.isNotEmpty &&
            page().pages.any((p) => p.baseUrl != null),
      );
      post('session.verify', {'accountId': subject, 'householdId': homeId});
      await idle(tester);
    }

    Future<void> ready(WidgetTester tester, {String route = '/'}) async {
      post('ready', {'route': route});
      await settle(
        tester,
        done: () => find.textContaining('Opening Files').evaluate().isEmpty,
      );
      await idle(tester);
    }

    Future<void> share(WidgetTester tester) async {
      await real(tester, () => inbox.receive(source));
      await tester.pumpAndSettle();
    }

    Finder button(String label) => find.widgetWithText(FilledButton, label);

    Future<void> send(WidgetTester tester) async {
      await tester.tap(button('Send'));
      await settle(tester, done: () => uploads.isNotEmpty);
      await settle(tester);
      await idle(tester);
    }

    /// The newest page asks for the claims as the bundle does, and is told what they are.
    Future<Map<String, Object?>?> take(WidgetTester tester) async {
      final id = nextId;
      post('uploads.take');
      await idle(tester);
      return answer(id);
    }

    int pageCount() => platform.controllers.length;

    testWidgets('pdf_share_uploads_and_opens_files_with_share_intent', (
      tester,
    ) async {
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      final before = pageCount();

      await share(tester);
      expect(find.text('It goes to Files.'), findsOneWidget);
      await send(tester);

      expect(uploads, hasLength(1), reason: 'the file is uploaded once');
      expect(
        pageCount(),
        before + 1,
        reason: 'a new Files page takes the share',
      );
      expect(find.text('Share to Stube'), findsNothing);
      final html = page().pages.last.html;
      expect(html, contains('"uploads":"pending"'));
      expect(
        html,
        isNot(contains('report.pdf')),
        reason: 'no claim in the page',
      );
      expect(html, isNot(contains('upload-secret')));

      await mount(tester);
      final reply = await take(tester);
      final claims =
          (reply!['result']! as Map<String, Object?>)['uploads']
              as List<Object?>;
      final claim = claims.single! as Map<String, Object?>;
      expect(claim.keys, {'name', 'type', 'blake3', 'size', 'claimExpiresAt'});
      expect(claim['name'], 'report.pdf');
      expect(claim['type'], 'application/pdf');
      expect(jsonEncode(reply), isNot(contains('upload-secret')));
      await ready(tester, route: '/save');
      expect(find.text('Share to Stube'), findsNothing);
      expect(source.copies, 0);
    });

    testWidgets('the_claims_are_given_once_and_never_replayed', (tester) async {
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      await share(tester);
      await send(tester);
      await mount(tester);

      expect((await take(tester))!['result'], isNotNull);
      final again = await take(tester);
      expect(again!['error'], isNotNull, reason: 'a second take is refused');
      expect(uploads, hasLength(1));
    });

    testWidgets(
      'a_share_while_another_tab_is_open_shows_files_with_the_claims',
      (tester) async {
        server.modules[homeId] = [
          navModule('archive', 'Archive', icon: 'file-text'),
          navModule('files', 'Files', icon: 'folder'),
        ];
        await openShell(tester);
        int selected() => tester
            .widget<NavigationBar>(find.byType(NavigationBar))
            .selectedIndex;
        expect(selected(), 1, reason: 'Archive is open, not Files');
        await mount(tester);
        await ready(tester);

        await share(tester);
        await send(tester);

        expect(selected(), 2, reason: 'Files is shown');
        await mount(tester);
        expect(page().pages.last.html, contains('"uploads":"pending"'));
        expect((await take(tester))!['result'], isNotNull);
      },
    );

    testWidgets('an_older_files_bundle_uploads_nothing_and_says_so', (
      tester,
    ) async {
      server.filesBundleContract = '^1';
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      final before = pageCount();
      await share(tester);

      expect(find.text('No module accepts this type.'), findsOneWidget);
      expect(uploads, isEmpty);
      expect(source.stages, 0);
      expect(pageCount(), before);
    });

    testWidgets('an_app_without_hosted_files_drops_the_share_unread', (
      tester,
    ) async {
      await openShell(tester, hosted: false);
      await real(tester, () => inbox.receive(source));
      await tester.pumpAndSettle();
      expect(find.text('Share to Stube'), findsNothing);
      expect(uploads, isEmpty);
    });

    testWidgets('a_household_that_changed_during_the_upload_gets_nothing', (
      tester,
    ) async {
      final release = Completer<void>();
      gate = release.future;
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      await share(tester);
      await tester.tap(button('Send'));
      await settle(tester, done: () => uploads.isNotEmpty);

      await real(tester, () => session.tokens.switchHousehold(cabinId));
      release.complete();
      await settle(tester);
      await idle(tester);

      for (final controller
          in platform.controllers.whereType<HostController>()) {
        for (final page in controller.pages) {
          expect(page.html, isNot(contains('"uploads":"pending"')));
        }
      }
      expect(find.text('Share to Stube'), findsNothing);
      expect(source.copies, 0);
    });

    testWidgets('a_session_that_is_revoked_during_the_upload_gets_nothing', (
      tester,
    ) async {
      final release = Completer<void>();
      gate = release.future;
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      await share(tester);
      await tester.tap(button('Send'));
      await settle(tester, done: () => uploads.isNotEmpty);

      server.left = true;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await settle(
        tester,
        done: () => find.text('Share to Stube').evaluate().isEmpty,
      );
      final pages = pageCount();
      release.complete();
      await settle(tester);
      await idle(tester);

      expect(pageCount(), pages, reason: 'no Files page was opened for it');
      for (final controller
          in platform.controllers.whereType<HostController>()) {
        for (final page in controller.pages) {
          expect(page.html, isNot(contains('"uploads":"pending"')));
        }
      }
      expect(source.copies, 0);
    });

    testWidgets('the_claims_never_name_the_upload_a_path_or_the_bytes', (
      tester,
    ) async {
      await openShell(tester);
      await mount(tester);
      await ready(tester);
      await share(tester);
      await send(tester);
      await mount(tester);
      await take(tester);

      final everything = [
        for (final controller
            in platform.controllers.whereType<HostController>())
          ...controller.scripts,
        for (final controller
            in platform.controllers.whereType<HostController>())
          for (final page in controller.pages) page.html,
      ].join('\n');
      expect(everything, isNot(contains('upload-secret')));
      expect(everything, isNot(contains(temp.path)));
      expect(everything, isNot(contains('%PDF')));
    });

    group('a Files page that is busy', () {
      Future<void> busyWithAnUpload(WidgetTester tester) async {
        post('progress', {
          'taskId': 'u1',
          'state': {'label': 'Uploading scan.pdf', 'done': 1, 'total': 3},
        });
        await idle(tester);
      }

      testWidgets('is_kept_and_the_finished_upload_is_handed_over_on_retry', (
        tester,
      ) async {
        await openShell(tester);
        await mount(tester);
        await ready(tester);
        await busyWithAnUpload(tester);
        final busyPage = page();
        final before = pageCount();

        await share(tester);
        await send(tester);

        expect(pageCount(), before, reason: 'the busy page is not replaced');
        expect(identical(page(), busyPage), isTrue);
        expect(
          find.textContaining("couldn't take them"),
          findsOneWidget,
          reason: 'the person is told and may try again',
        );
        expect(find.text('Share to Stube'), findsOneWidget);

        // The module finishes its own upload; the same finished share goes over.
        post('progress', {'taskId': 'u1', 'state': null});
        await idle(tester);
        await tester.tap(button('Send'));
        await settle(tester);
        await idle(tester);

        expect(uploads, hasLength(1), reason: 'a retry never uploads again');
        expect(pageCount(), before + 1);
        await mount(tester);
        expect((await take(tester))!['result'], isNotNull);
      });

      testWidgets('is_kept_when_the_page_says_the_person_should_stay', (
        tester,
      ) async {
        await openShell(tester);
        await mount(tester);
        await ready(tester);
        final busyPage = page();
        final before = pageCount();
        guardAllows = false;

        await share(tester);
        await send(tester);

        expect(pageCount(), before, reason: 'the page was not replaced');
        expect(identical(page(), busyPage), isTrue);
        expect(find.textContaining("couldn't take them"), findsOneWidget);

        guardAllows = true;
        await tester.tap(button('Send'));
        await settle(tester);
        await idle(tester);

        expect(uploads, hasLength(1));
        expect(pageCount(), before + 1);
      });
    });
  });
}

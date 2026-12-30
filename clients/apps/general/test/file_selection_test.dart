import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/file_selection.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_android/webview_flutter_android.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart'
    as platform_interface;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

FileSelectorParams params({
  FileSelectorMode mode = FileSelectorMode.open,
  List<String> accept = const [],
  bool capture = false,
}) => FileSelectorParams(
  isCaptureEnabled: capture,
  acceptTypes: accept,
  mode: mode,
);

class FakePicker implements DocumentPicker {
  final calls = <({bool multiple, List<String> mimeTypes})>[];
  Future<List<String>> Function() answer = () async => ['content://docs/1'];

  @override
  Future<List<String>> pick({
    required bool multiple,
    required List<String> mimeTypes,
  }) {
    calls.add((multiple: multiple, mimeTypes: mimeTypes));
    return answer();
  }
}

void main() {
  group('the selection', () {
    late FakePicker picker;
    var current = true;
    late FileSelection selection;

    setUp(() {
      picker = FakePicker();
      current = true;
      selection = FileSelection(isCurrent: () => current, picker: picker);
    });

    test('a_single_choice_asks_for_one_document_and_returns_its_uri', () async {
      picker.answer = () async => ['content://docs/1', 'content://docs/2'];

      final chosen = await selection.select(params());

      expect(picker.calls.single.multiple, isFalse);
      expect(chosen, ['content://docs/1']);
    });

    test('multiple_mode_asks_for_several_documents', () async {
      picker.answer = () async => ['content://docs/1', 'content://docs/2'];

      final chosen = await selection.select(
        params(mode: FileSelectorMode.openMultiple),
      );

      expect(picker.calls.single.multiple, isTrue);
      expect(chosen, ['content://docs/1', 'content://docs/2']);
    });

    test('only_well_formed_mime_types_reach_the_picker', () async {
      await selection.select(
        params(
          accept: [
            'Image/PNG',
            ' application/pdf ',
            'image/png',
            'image/*',
            '.pdf',
            'text/plain, text/html',
            'a/b/c',
            'javascript:alert(1)',
            '',
          ],
        ),
      );

      expect(picker.calls.single.mimeTypes, [
        'image/png',
        'application/pdf',
        'image/*',
      ]);
    });

    test('an_accept_list_without_mime_types_asks_for_any_type', () async {
      for (final accept in [
        <String>[],
        ['.pdf', '.docx'],
        ['image/png', '*/*'],
      ]) {
        await selection.select(params(accept: accept));
      }

      expect(picker.calls.map((c) => c.mimeTypes), <List<String>>[[], [], []]);
    });

    test('the_list_of_types_is_bounded', () async {
      await selection.select(
        params(accept: [for (var i = 0; i < 40; i++) 'application/x-t$i']),
      );

      expect(picker.calls.single.mimeTypes, hasLength(16));
    });

    test('cancel_returns_nothing', () async {
      picker.answer = () async => [];

      expect(await selection.select(params()), isEmpty);
    });

    test('capture_save_and_unknown_modes_select_nothing', () async {
      expect(await selection.select(params(capture: true)), isEmpty);
      expect(
        await selection.select(params(mode: FileSelectorMode.save)),
        isEmpty,
      );
      expect(picker.calls, isEmpty, reason: 'no picker, camera or save');
    });

    test('only_content_uris_come_back', () async {
      picker.answer = () async => [
        'file:///data/user/0/app/secret.db',
        '/sdcard/x.txt',
        'https://home.example.org/x',
        'content://docs/1',
      ];

      expect(
        await selection.select(params(mode: FileSelectorMode.openMultiple)),
        ['content://docs/1'],
      );
    });

    test('a_picker_failure_returns_nothing_and_names_nothing', () async {
      picker.answer = () async =>
          throw PlatformException(code: 'busy', message: 'content://docs/1');

      expect(await selection.select(params()), isEmpty);
      picker.answer = () async => ['content://docs/1'];
      expect(await selection.select(params()), [
        'content://docs/1',
      ], reason: 'a failure does not block the next request');
    });

    test('a_second_request_while_one_is_open_returns_nothing', () async {
      final open = Completer<List<String>>();
      picker.answer = () => open.future;

      final first = selection.select(params());
      expect(await selection.select(params()), isEmpty);
      open.complete(['content://docs/1']);

      expect(await first, ['content://docs/1']);
      expect(picker.calls, hasLength(1));
    });

    test('a_page_that_is_no_longer_current_opens_no_picker', () async {
      current = false;

      expect(await selection.select(params()), isEmpty);
      expect(picker.calls, isEmpty);
    });

    test('a_selection_that_returns_after_the_page_stopped_being_current_is_dropped', () async {
      final open = Completer<List<String>>();
      picker.answer = () => open.future;

      final chosen = selection.select(params());
      current = false;
      open.complete(['content://docs/1']);

      expect(await chosen, isEmpty);
    });

    test('other_platforms_register_no_selector', () {
      final platform = FakeWebViewPlatform();
      WebViewPlatform.instance = platform;

      expect(
        () => attachFileSelection(WebViewController(), selection),
        returnsNormally,
      );
    });
  });

  group('the mac side', () {
    late TestDefaultBinaryMessenger messenger;
    late List<MethodCall> sent;

    setUp(() {
      messenger =
          TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
      sent = [];
      messenger.setMockMethodCallHandler(MacFileChooser.channel, (call) async {
        sent.add(call);
        return true;
      });
    });
    tearDown(
      () => messenger.setMockMethodCallHandler(MacFileChooser.channel, null),
    );

    /// What the native side hears when it asks for the page in [view].
    Future<Object?> mayChoose(int view, [String method = 'mayChoose']) async {
      const codec = StandardMethodCodec();
      final reply = await messenger.handlePlatformMessage(
        MacFileChooser.channel.name,
        codec.encodeMethodCall(MethodCall(method, view)),
        null,
      );
      return codec.decodeEnvelope(reply!);
    }

    test('a_page_may_choose_only_while_it_is_the_verified_one', () async {
      var current = false;
      final end = MacFileChooser.attach(7, () => current);
      addTearDown(end);
      expect(sent.single.method, 'attach');
      expect(sent.single.arguments, 7);

      expect(await mayChoose(7), isFalse);
      current = true;
      expect(await mayChoose(7), isTrue);
      expect(await mayChoose(7, 'other'), isFalse);
      current = false;
      expect(await mayChoose(7), isFalse);
    });

    test('a_page_answers_only_for_itself_and_until_it_ends', () async {
      final endFirst = MacFileChooser.attach(7, () => true);
      final endSecond = MacFileChooser.attach(8, () => false);
      addTearDown(endSecond);

      expect(await mayChoose(7), isTrue);
      expect(await mayChoose(8), isFalse);
      expect(await mayChoose(9), isFalse);
      endFirst();
      expect(await mayChoose(7), isFalse);
    });
  });

  group('the android side', () {
    final kotlin = File(
      'android/app/src/main/kotlin/dev/stube/general/DocumentPicker.kt',
    ).readAsStringSync();
    final manifest = File('android/app/src/main/AndroidManifest.xml')
        .readAsStringSync();

    test('the_picker_asks_for_one_read_only_selection', () {
      expect(kotlin, contains('Intent.ACTION_OPEN_DOCUMENT'));
      expect(kotlin, contains('Intent.CATEGORY_OPENABLE'));
      for (final broad in [
        'PERSISTABLE',
        'FLAG_GRANT_WRITE',
        'takePersistableUriPermission',
        'ACTION_CREATE_DOCUMENT',
        'ACTION_GET_CONTENT',
        'MediaStore',
        'IMAGE_CAPTURE',
        'Log.',
        'println',
      ]) {
        expect(kotlin, isNot(contains(broad)), reason: broad);
      }
      expect(kotlin, contains('startsWith("content://")'));
    });

    test('the_manifest_asks_for_no_storage_or_camera_permission', () {
      expect(manifest, isNot(contains('STORAGE')));
      expect(manifest, isNot(contains('READ_MEDIA')));
      expect(manifest, isNot(contains('CAMERA')));
    });
  });

  group('in the shell', () {
    late Phone phone;
    late HouseholdServer server;
    late AndroidHostPlatform platform;
    late FakeCookieStore cookies;
    late WebSessionCleanup cleanup;
    late AccountSession session;
    late AccountSessions sessions;
    late HostPageAssets assets;
    late List<MethodCall> picks;
    Future<Object?> Function() answer = () async => <String>[];
    final signedOut = <String?>[];

    void only(String id, String name) {
      for (final household in [homeId, cabinId]) {
        server.modules[household] = [navModule(id, name, icon: 'folder')];
      }
    }

    /// The same for a module that the server lists with its own page.
    void bundled(
      String id,
      String name, {
      required String icon,
      required String route,
    }) {
      only(id, name);
      server.extraManifestModules.add({
        'id': id,
        'version': '0.1.0',
        'authorized': true,
        'surface': {
          'nav': {'name': name, 'icon': icon},
          'routes': [route],
          'open_with': <Object>[],
          'share_targets': <Object>[],
        },
        'bundle': {
          'entry': '/ui/modules/$id/index.js',
          'css': <String>[],
          'contract': '^1',
          'runtime': 'shared',
          'windows': {'multi': false},
          'backgrounds': <Object>[],
          'accepts': <String>[],
        },
        'content_reads': <String>[],
      });
    }

    setUp(() async {
      platform = AndroidHostPlatform();
      WebViewPlatform.instance = platform;
      phone = await Phone.create();
      server = HouseholdServer();
      only('files', 'Files');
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
      signedOut.clear();
      picks = [];
      answer = () async => ['content://docs/1', 'content://docs/2'];
      const folder = '../../packages/stube_module/assets/host';
      assets = HostPageAssets(
        template: File('$folder/host.html').readAsStringSync(),
        bridge: File('$folder/host.js').readAsStringSync(),
      );
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(PlatformDocumentPicker.channel, (
            call,
          ) async {
            picks.add(call);
            return answer();
          });
    });

    tearDown(() async {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(PlatformDocumentPicker.channel, null);
      await phone.dispose();
    });

    Future<void> open(WidgetTester tester) async {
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
            openInBrowser: (url) async => true,
            onSignInAgain: () {},
            onSignedOut: (_, notice) => signedOut.add(notice),
          ),
        ),
      );
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );
      await settle(
        tester,
        done: () =>
            platform.controllers.isNotEmpty &&
            platform.page.pages.any((p) => p.baseUrl != null),
      );
    }

    Future<void> mount(WidgetTester tester, [String name = 'Files']) async {
      platform.page.post(
        bridgeChannelName,
        '{"id":1,"method":"session.verify","args":'
        '{"accountId":"$subject","householdId":"$homeId"}}',
      );
      platform.page.post(
        bridgeChannelName,
        '{"id":2,"method":"ready","args":{"route":"/"}}',
      );
      await settle(
        tester,
        done: () => find.textContaining('Opening $name').evaluate().isEmpty,
      );
    }

    Future<List<String>> ask([FileSelectorParams? request]) => platform.chooser(
      request ??
          params(
            mode: FileSelectorMode.openMultiple,
            accept: ['image/*', '.pdf'],
          ),
    );

    testWidgets('files_upload_picker_opens_for_the_mounted_page', (
      tester,
    ) async {
      await open(tester);
      await mount(tester);

      final chosen = await ask();

      expect(chosen, ['content://docs/1', 'content://docs/2']);
      expect(picks.single.method, 'pick');
      expect(picks.single.arguments, {
        'multiple': true,
        'mimeTypes': ['image/*'],
      });
    });

    testWidgets('contact_photo_picker_opens_for_one_picture', (tester) async {
      bundled('contacts', 'Contacts', icon: 'user', route: '/contacts/cards');
      await open(tester);
      await mount(tester, 'Contacts');

      final chosen = await ask(
        params(mode: FileSelectorMode.open, accept: ['image/*']),
      );

      expect(chosen, ['content://docs/1']);
      expect(picks.single.arguments, {
        'multiple': false,
        'mimeTypes': ['image/*'],
      });
    });

    testWidgets('calendar_file_picker_opens_for_one_file_of_any_type', (
      tester,
    ) async {
      bundled('calendar', 'Calendar', icon: 'calendar', route: '/calendar');
      await open(tester);
      await mount(tester, 'Calendar');

      final chosen = await ask(
        params(mode: FileSelectorMode.open, accept: ['.ics']),
      );

      expect(chosen, ['content://docs/1']);
      // A phone does not know the type of every .ics file, and would refuse the others.
      expect(picks.single.arguments, {
        'multiple': false,
        'mimeTypes': <String>[],
      });
    });

    testWidgets('a_mount_that_is_not_mounted_yet_opens_no_picker', (
      tester,
    ) async {
      await open(tester);

      expect(await ask(), isEmpty);
      expect(picks, isEmpty);
    });

    testWidgets('sign_out_while_the_picker_is_open_drops_the_selection', (
      tester,
    ) async {
      await open(tester);
      await mount(tester);
      final open_ = Completer<Object?>();
      answer = () => open_.future;

      final pending = ask();
      await tester.pump();
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Settings'),
        ),
      );
      await settle(
        tester,
        done: () => find
            .widgetWithText(OutlinedButton, 'Sign out')
            .evaluate()
            .isNotEmpty,
      );
      await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
      await tester.pump(const Duration(milliseconds: 300));
      await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
      await settle(tester, done: () => signedOut.isNotEmpty);
      open_.complete(['content://docs/1']);

      expect(await pending, isEmpty);
      expect(await ask(), isEmpty, reason: 'no new picker either');
      expect(picks, hasLength(1));
    });

    testWidgets(
      'household_switch_while_the_picker_is_open_drops_the_selection',
      (tester) async {
        await open(tester);
        await mount(tester);
        final open_ = Completer<Object?>();
        answer = () => open_.future;

        final pending = ask();
        await tester.pump();
        await tester.tap(
          find.descendant(
            of: find.byType(NavigationBar),
            matching: find.text('Settings'),
          ),
        );
        await settle(
          tester,
          done: () => find.text('Household').evaluate().isNotEmpty,
        );
        await tester.tap(find.text('Household'));
        for (var i = 0; i < 4; i++) {
          await tester.pump(const Duration(milliseconds: 100));
        }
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
        open_.complete(['content://docs/1']);

        expect(await pending, isEmpty);
        expect(picks, hasLength(1));
      },
    );
  });
}

/// A webview platform whose controller is shaped like Android's, so the app's registration of a
/// file selector can be seen. The chooser is what the WebView calls when "Upload files" is tapped.
class AndroidHostPlatform extends HostWebViewPlatform {
  Future<List<String>> Function(FileSelectorParams) get chooser =>
      (page as AndroidHostController).selector!;

  @override
  platform_interface.PlatformWebViewController createPlatformWebViewController(
    platform_interface.PlatformWebViewControllerCreationParams params,
  ) {
    final controller = AndroidHostController(params);
    controller.onLoad = (request) => answerLoad(controller, request);
    controllers.add(controller);
    return controller;
  }
}

class AndroidHostController extends HostController
    implements AndroidWebViewController {
  AndroidHostController(super.params);

  Future<List<String>> Function(FileSelectorParams)? selector;

  @override
  Future<void> setOnShowFileSelector(
    Future<List<String>> Function(FileSelectorParams params)?
    onShowFileSelector,
  ) async => selector = onShowFileSelector;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

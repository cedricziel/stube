import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/connect_phone_page.dart';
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

/// From the button in the hosted Calendar to the phone setup, through the real shell and bridge
/// with a synthetic server.
void main() {
  late Phone phone;
  late HouseholdServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late HostWebViewPlatform platform;
  late HostPageAssets assets;
  late List<String?> copied;

  setUp(() async {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    phone = await Phone.create();
    server = HouseholdServer()
      ..modules[homeId] = [navModule('calendar', 'Calendar')]
      ..extraManifestModules.add({
        'id': 'calendar',
        'version': '0.1.0',
        'authorized': true,
        'surface': {
          'nav': {'name': 'Calendar', 'icon': 'calendar'},
          'routes': ['/calendar'],
          'open_with': <Object>[],
          'share_targets': <Object>[],
        },
        'bundle': {
          'entry': '/ui/modules/calendar/index.js',
          'css': <String>[],
          'contract': '^1',
          'runtime': 'shared',
          'windows': {'multi': false},
          'backgrounds': <Object>[],
          'accepts': <String>[],
        },
        'content_reads': <String>[],
      });
    server.appPasswords.addAll([
      appPassword(
        '1',
        'Kitchen phone',
        'calendar',
        used: '2026-12-20T09:30:00Z',
      ),
      appPassword('2', 'Spare phone', 'calendar'),
      appPassword('3', 'Address phone', 'contacts'),
      appPassword('4', 'Cabin phone', 'calendar', household: cabinId),
    ]);
    final signedIn = await signInTo(phone, server.client, revokes: true);
    session = signedIn.session;
    sessions = signedIn.sessions;
    const folder = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$folder/host.html').readAsStringSync(),
      bridge: File('$folder/host.js').readAsStringSync(),
    );
    copied = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(SystemChannels.platform, (call) async {
          if (call.method == 'Clipboard.setData') {
            copied.add((call.arguments as Map)['text'] as String?);
          }
          return null;
        });
  });

  tearDown(() => phone.dispose());

  void post(String method, Map<String, Object?> args, {int id = 1}) =>
      platform.page.post(
        bridgeChannelName,
        jsonEncode({'id': id, 'method': method, 'args': args}),
      );

  Future<void> ask(WidgetTester tester, String module, String? path) async {
    post('openModule', {'moduleId': module, 'path': path}, id: 7);
    for (var i = 0; i < 5; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens the hosted Calendar.
  Future<void> openCalendar(WidgetTester tester, {double textScale = 1}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server.client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          loadHostPage: () async => assets,
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          platform.controllers.isNotEmpty &&
          platform.page.pages.any((p) => p.baseUrl != null),
      what: 'the Calendar page',
    );
    post('session.verify', {'accountId': subject, 'householdId': homeId});
    post('ready', {'route': '/'}, id: 2);
    await settle(
      tester,
      done: () => find.textContaining('Opening Calendar').evaluate().isEmpty,
    );
  }

  /// Opens the page the button in Calendar leads to.
  Future<void> connect(WidgetTester tester, {double textScale = 1}) async {
    await openCalendar(tester, textScale: textScale);
    await ask(tester, 'system:settings', '/app-passwords?connect=calendar');
    await settleOrFail(
      tester,
      done: () => find.text('Username').evaluate().isNotEmpty,
      what: 'the phone setup',
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
    await tester.tap(finder);
    await tester.pump();
    await settleOrFail(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the answer',
    );
    await tester.pumpAndSettle();
  }

  testWidgets('shows_values_steps_and_only_this_apps_phones', (tester) async {
    await connect(tester);
    expect(find.text('Connect a phone to Calendar'), findsOneWidget);
    await tap(tester, find.byTooltip('Copy server address'));
    await tap(tester, find.byTooltip('Copy username'));
    expect(copied, ['$home/dav/calendar/', 'alex']);
    expect(find.text('Kitchen phone'), findsOneWidget);
    expect(find.textContaining('Last used'), findsOneWidget);
    expect(find.text('Never used'), findsOneWidget);
    expect(find.text('Address phone'), findsNothing);
    expect(find.text('Cabin phone'), findsNothing);

    await tap(tester, find.text('iPhone'));
    expect(find.textContaining('Add CalDAV Account'), findsOneWidget);
    await tap(tester, find.text('Android'));
    expect(find.textContaining('needs an extra app'), findsOneWidget);
  });

  testWidgets('hub_opens_only_the_setup_of_the_asking_module', (tester) async {
    await openCalendar(tester);
    for (final (module, path) in [
      ('system:settings', '/app-passwords?connect=contacts'),
      ('system:settings', '/app-passwords'),
      ('system:admin', '/app-passwords?connect=calendar'),
      ('files', null),
    ]) {
      platform.page.scripts.clear();
      await ask(tester, module, path);
      expect(platform.page.scripts.single, contains('unavailable'));
      expect(find.byType(ConnectPhonePage), findsNothing);
    }
  });

  testWidgets('disconnects_one_phone_after_a_confirmation', (tester) async {
    server.revokePasswordStatus = 403;
    await connect(tester);
    await tap(tester, find.bySemanticsLabel('Disconnect Kitchen phone'));
    await tap(tester, find.text('Cancel'));
    expect(server.appPasswords, hasLength(4));

    await tap(tester, find.bySemanticsLabel('Disconnect Kitchen phone'));
    await tap(tester, find.text('Disconnect phone'));
    expect(find.byType(StubeMessageBlock), findsOneWidget);
    expect(find.text('Kitchen phone'), findsOneWidget);

    server.revokePasswordStatus = null;
    await tap(tester, find.text('Disconnect phone'));
    expect(find.text('Kitchen phone'), findsNothing);
    expect(find.text('Kitchen phone can no longer sign in.'), findsOneWidget);
    expect(server.appPasswords.map((row) => row['id']), ['2', '3', '4']);
  });

  testWidgets('fits_large_text', (tester) async {
    await connect(tester, textScale: 2);
    expect(find.text('Connected phones'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}

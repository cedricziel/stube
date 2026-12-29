// Opt-in host captures of the production General shell. See the guide's "Regenerate" section in
// docs/general-modules.md. Routine test runs skip this file and write nothing.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';

const _screens = {'files-page', 'modules', 'search', 'upload-progress'};
const _size = Size(393, 852);
const _pixelRatio = 3.0;
const _key = ValueKey('general-screen-capture');

void main() {
  final output = Platform.environment['GENERAL_SCREEN_EXPORT_DIR'];
  const screen = String.fromEnvironment('GENERAL_SCREEN');

  setUp(() async {
    await loadBundledFont();
    final flutterRoot = Platform.environment['FLUTTER_ROOT'];
    if (flutterRoot == null) {
      fail('Run this exporter through flutter so FLUTTER_ROOT is set.');
    }
    final icons = await File(
      '$flutterRoot/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ).readAsBytes();
    await (FontLoader(
      'MaterialIcons',
    )..addFont(Future.value(ByteData.sublistView(icons)))).load();
  });

  testWidgets('exports a settled production General screen', (tester) async {
    expect(_screens, contains(screen));
    final phone = await real(tester, Phone.create);
    addTearDown(() => real(tester, phone.dispose));
    final upload = screen == 'upload-progress';
    final search = screen == 'search';
    final hosted = upload || search || screen == 'modules';
    // Four results need no whole phone.
    final size = search ? const Size(393, 472) : _size;
    // The upload capture runs the real Files host over a fake web view, so the tray shows the
    // rows the page's own `ctx.progress` messages put there.
    final platform = HostWebViewPlatform();
    if (hosted) WebViewPlatform.instance = platform;
    final household = HouseholdServer();
    household.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
      navModule('music', 'Music', icon: 'music'),
      if (search) navModule('contacts', 'Contacts', icon: 'user'),
      if (search) navModule('calendar', 'Calendar', icon: 'calendar'),
    ];
    final signedIn = hosted
        ? await real(tester, () => signInTo(phone, household.client))
        : null;
    final session = hosted
        ? signedIn!.session
        : (await real(tester, phone.seed))!;
    final list = ModuleList()
      ..items = [
        module('files', name: 'Files'),
        module('photos', name: 'Photos', icon: 'photos'),
        module('music', name: 'Music', icon: 'music'),
        module('backups', nav: false),
      ];
    tester.view.physicalSize = size * _pixelRatio;
    tester.view.devicePixelRatio = _pixelRatio;
    tester.platformDispatcher.textScaleFactorTestValue = 1;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    await tester.pumpWidget(
      RepaintBoundary(
        key: _key,
        child: MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: StubeTheme.light().copyWith(
            splashFactory: NoSplash.splashFactory,
          ),
          darkTheme: StubeTheme.dark(),
          themeMode: ThemeMode.light,
          home: ModuleShell(
            session: session,
            sessions: hosted ? signedIn!.sessions : phone.sessions(),
            httpClient: search
                ? _finding(household.client)
                : hosted
                ? household.client
                : list.client,
            loadHostPage: hosted ? () async => _hostPage() : null,
            webSession: WebSessionCleanup(FakeCookieStore()),
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
            openInBrowser: (_) async => true,
          ),
        ),
      ),
    );
    // The search is Hub's own screen, so no page of an app has to be ready.
    if (hosted && !search) {
      await settle(
        tester,
        done: () =>
            platform.controllers.isNotEmpty &&
            platform.page.pages.any((p) => p.baseUrl != null),
      );
      for (final (id, method, args) in [
        (1, 'session.verify', {'accountId': subject, 'householdId': homeId}),
        (2, 'ready', {'route': '/'}),
        if (upload)
          (
            3,
            'progress',
            {
              'taskId': 'files-upload',
              'state': {'label': 'Uploading 3 photos', 'done': 1, 'total': 3},
            },
          ),
      ]) {
        platform.page.post(
          bridgeChannelName,
          jsonEncode({'id': id, 'method': method, 'args': args}),
        );
      }
    }
    if (upload) {
      await settle(
        tester,
        done: () => find.byType(StubeProgressTray).evaluate().isNotEmpty,
      );
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Settings'),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
    } else {
      await tester.pumpAndSettle();
    }
    if (screen == 'modules') {
      await tester.tap(find.text('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Modules'));
      await tester.pumpAndSettle();
      expect(find.text('Open in Hub'), findsOneWidget);
    }
    if (search) {
      await tester.ensureVisible(find.text('Search'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Search'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'dentist');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await tester.pumpAndSettle();
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expect(find.text('Contacts · Dental Practice · Household'), findsOne);
      expect(find.textContaining('Calendar · Tue 23 Mar 2027'), findsOne);
    }
    expect(find.byType(StubeLoading), findsNothing);
    if (upload) expect(find.byType(StubeProgressTray), findsOneWidget);
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byKey(_key)), size);

    final directory = Directory(output!);
    await tester.runAsync(() => directory.create(recursive: true));
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(_key),
    );
    final image = await boundary.toImage(pixelRatio: _pixelRatio);
    final data = await tester.runAsync(
      () => image.toByteData(format: ui.ImageByteFormat.png),
    );
    await tester.runAsync(
      () =>
          File('${directory.path}/$screen.png')
              .writeAsBytes(data!.buffer.asUint8List()),
    );
    image.dispose();
  }, skip: output == null || screen.isEmpty);
}

/// [server] with an answer to every search. All of it is made up.
http.Client _finding(http.Client server) => MockClient((request) async {
  if (request.url.path != '/api/v1/search') {
    final sent = http.Request(request.method, request.url)
      ..headers.addAll(request.headers)
      ..bodyBytes = request.bodyBytes;
    return http.Response.fromStream(await server.send(sent));
  }
  Map<String, Object?> hit(String id, String title, [String? subtitle]) {
    final [_, module, kind, _] = id.split(':');
    return {
      'id': id,
      'type': '$module/$kind',
      'title': title,
      'subtitle': ?subtitle,
      'deep_link': '/$module/$kind/$id',
      'score': 1.0,
      'icon': 'file',
      'snippet': '',
      'updated_at': '2026-01-01T00:00:00Z',
    };
  }

  const uuid = '0190aa00-0000-7000-8000-00000000000';
  return http.Response.bytes(
    utf8.encode(
      jsonEncode({
        'facets': <Object>[],
        'facets_exact': true,
        'items': [
          hit(
            'stube:contacts:card:${uuid}1',
            'Dr. Robin Example',
            'Dental Practice · Household',
          ),
          hit(
            'stube:contacts:card:${uuid}2',
            'Kim Sample',
            '+1 202 555 0177 · Private',
          ),
          hit(
            'stube:calendar:event:${uuid}4',
            'Dentist',
            'Tue 23 Mar 2027, 10:00 · Private',
          ),
          hit('stube:files:file:${uuid}3', 'Dentist bill 2026.pdf'),
        ],
      }),
    ),
    200,
    headers: {'content-type': 'application/json'},
    request: request,
  );
});

HostPageAssets _hostPage() {
  const folder = '../../packages/stube_module/assets/host';
  return HostPageAssets(
    template: File('$folder/host.html').readAsStringSync(),
    bridge: File('$folder/host.js').readAsStringSync(),
  );
}

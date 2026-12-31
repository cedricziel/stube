import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart' show RenderRepaintBoundary;
import 'package:flutter/services.dart' show ByteData, FontLoader;
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'bundled_font.dart';
import 'cookie_store.dart';
import 'fixture.dart';
import 'household_server.dart';
import 'webview_platform.dart';

/// A phone and a window of the size a Mac opens Hub with.
const phoneSize = Size(390, 844);
const macSize = Size(1300, 850);

/// Where the opt-in pictures of the pages go; null writes none.
final picturesTo = Platform.environment['HUB_WINDOW_EXPORT_DIR'];

/// The apps Hub shows as web pages here, and those it shows itself.
const webApps = {'files', 'notes', 'music', 'contacts'};

const _apps = [
  ('files', 'Files', 'Dateien', 'folder'),
  ('photos', 'Photos', 'Fotos', 'photos'),
  ('music', 'Music', 'Musik', 'music'),
  ('notes', 'Notes', 'Notizen', 'file-text'),
  ('contacts', 'Contacts', 'Kontakte', 'user'),
  ('calendar', 'Calendar', 'Kalender', 'calendar'),
  ('tasks', 'Tasks', 'Aufgaben', 'list'),
];

/// A household with every app, a shopping list and a backup report. All of it is made up.
class HubWindow extends http.BaseClient {
  final households = HouseholdServer();
  final platform = HostWebViewPlatform();

  /// Whether the server refuses the pages of the web apps.
  bool refusesPages = false;

  /// Whether the account may read Tasks.
  bool readsTasks = true;

  /// How many things are on the shopping list.
  int shopping = 4;

  late Phone _phone;
  late AccountSession _session;
  late AccountSessions _sessions;

  final _bundles = <String, Object?>{};

  static const _groceries = ['Milk', 'Bread', 'Apples', 'Rice'];

  Future<void> setUp() async {
    await loadBundledFont();
    final icons = await File(
      '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ).readAsBytes();
    await (FontLoader(
      'MaterialIcons',
    )..addFont(Future.value(ByteData.sublistView(icons)))).load();
    WebViewPlatform.instance = platform..onCreate = _runPage;
    households.modules[homeId] = [
      for (final (id, name, german, icon) in _apps)
        navModule(id, name, icon: icon, german: german),
    ];
    for (final (id, name, _, icon) in _apps.skip(1)) {
      households.extraManifestModules.add({
        ...(households.manifestFor(homeId)['modules']! as List).first
            as Map<String, Object?>,
        'id': id,
        'surface': {
          'nav': {'name': name, 'icon': icon},
          'routes': ['/$id'],
          'open_with': <Object>[],
          'share_targets': <Object>[],
        },
        // The server has no page for Calendar, so it opens in the browser.
        if (!webApps.contains(id)) 'bundle': null,
      });
    }
    _phone = await Phone.create();
    final signedIn = await signInTo(_phone, this);
    _session = signedIn.session;
    _sessions = signedIn.sessions;
  }

  /// Whether the server offers Hub a page of the app [id], from its next start on.
  void offersPage(String id, {required bool offers}) {
    final app = households.extraManifestModules.singleWhere(
      (app) => app['id'] == id,
    );
    _bundles[id] ??= app['bundle'];
    app['bundle'] = offers ? _bundles[id] : null;
  }

  /// Lets every web page start as soon as it is loaded.
  void _runPage(HostController page) {
    final kept = page.onLoadHtml;
    page.onLoadHtml = (html) {
      kept(html);
      if (!page.channels.containsKey(bridgeChannelName)) return;
      for (final (id, method, args) in [
        (1, 'session.verify', {'accountId': subject, 'householdId': homeId}),
        (2, 'ready', {'route': '/'}),
      ]) {
        scheduleMicrotask(
          () => page.post(
            bridgeChannelName,
            jsonEncode({'id': id, 'method': method, 'args': args}),
          ),
        );
      }
    };
  }

  Future<void> tearDown() => _phone.dispose();

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    http.StreamedResponse json(Object? body, [int status = 200]) =>
        http.StreamedResponse(
          Stream.value(utf8.encode(jsonEncode(body))),
          status,
          headers: {
            'content-type': status == 200
                ? 'application/json'
                : 'application/problem+json',
          },
          request: request,
        );
    Object page(List<Object?> items) => {'items': items, 'next_cursor': null};
    final path = request.url.path;
    if (refusesPages && path == '/bff/handoff') {
      return json({'type': 'urn:stube:problem:unavailable'}, 503);
    }
    if (!readsTasks && path.startsWith('/api/tasks/')) {
      return json({'type': 'urn:stube:problem:forbidden', 'status': 403}, 403);
    }
    return switch (path) {
      '/api/v1/me' => json({'instance_admin': true}),
      '/api/v1/me/session' => json({
        'account_id': subject,
        'household_id': homeId,
        'role': 'member',
        'client_id': 'stube-app',
        'kind': 'user',
        'scopes': ['tasks:read', 'tasks:write', 'photos:read'],
      }),
      '/api/v1/system/backup' => json({
        'backup': {
          'last_attempt_at': '2026-01-21T09:00:00Z',
          'last_success_at': '2026-01-21T09:00:00Z',
          'last_outcome': 'ok',
        },
        'alert': null,
        'last_update': {
          'at': '2026-01-20T09:00:00Z',
          'outcome': 'no_step',
          'reason': null,
        },
      }),
      '/api/v1/search' => json({
        'facets': <Object>[],
        'facets_exact': true,
        'items': [
          for (final (i, name) in ['Lease.pdf', 'Packing list.md'].indexed)
            {
              'id': 'stube:files:file:0190a000-0000-7000-8000-00000000000$i',
              'type': 'files/file',
              'title': name,
              'subtitle': 'Home › Papers',
              'icon': 'file-text',
              'updated_at': '2026-03-19T09:00:00Z',
              'deep_link': '/files/file/$i',
              'snippet': '',
              'score': 0.0,
            },
        ],
      }),
      '/api/photos/v1/timeline/buckets' => json({'buckets': <Object>[]}),
      '/api/tasks/v1/lists' => json(
        page([
          {
            'id': 'home',
            'name': 'Shopping',
            'revision': 1,
            'legacy': 'shopping',
            'kind': 'shared',
            'deletable': false,
          },
        ]),
      ),
      '/api/tasks/v1/shopping' => json(
        page([
          for (var i = 0; i < shopping; i++)
            {
              'id': 'item$i',
              'label': _groceries[i % 4],
              'checked': i == 3,
              'revision': 1,
            },
        ]),
      ),
      '/api/tasks/v1/chores' => json(page([])),
      _ => await households.client.send(request),
    };
  }

  /// Opens Hub on Home.
  Future<void> open(
    WidgetTester tester, {
    Size size = macSize,
    bool dark = false,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const host = '../../packages/stube_module/assets/host';
    final page = HostPageAssets(
      template: File('$host/host.html').readAsStringSync(),
      bridge: File('$host/host.js').readAsStringSync(),
    );
    await tester.pumpWidget(
      RepaintBoundary(
        key: _picture,
        child: MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: dark ? StubeTheme.dark() : StubeTheme.light(),
          builder: (context, child) => StubeLanguageScope(
            language: language,
            chosen: language,
            child: child!,
          ),
          home: ModuleShell(
            session: _session,
            sessions: _sessions,
            httpClient: this,
            webSession: WebSessionCleanup(FakeCookieStore()),
            loadHostPage: () async => page,
            now: () => DateTime(2026, 3, 20, 9),
            openInBrowser: (_) async => true,
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byKey(const ValueKey('home-tile-search')).evaluate().isNotEmpty,
      what: 'Home',
    );
    await tester.pump(const Duration(seconds: 1));
  }

  /// Opens the destination [id] and waits until its page is there.
  Future<void> show(WidgetTester tester, String id) async {
    final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
    frame.onSelected(frame.destinations.indexWhere((d) => d.id == id));
    await tester.pump();
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
  }

  static const _picture = ValueKey('hub-window');

  /// Saves what is on screen as [name], when pictures were asked for.
  Future<void> picture(WidgetTester tester, String name) async {
    if (picturesTo == null) return;
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(_picture),
    );
    final image = await boundary.toImage(pixelRatio: 2);
    final data = await tester.runAsync(
      () => image.toByteData(format: ui.ImageByteFormat.png),
    );
    await tester.runAsync(() async {
      final file = File('$picturesTo/$name.png');
      await file.parent.create(recursive: true);
      await file.writeAsBytes(data!.buffer.asUint8List());
    });
    image.dispose();
  }
}

/// Runs [body] as on a Mac, where Settings has rows of its own.
Future<void> onMac(Future<void> Function() body) async {
  debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
  try {
    await body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

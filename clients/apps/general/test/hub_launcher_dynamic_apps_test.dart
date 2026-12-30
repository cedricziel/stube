import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/dynamic_apps.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';

const _uuid = '0190aa00-0000-7000-8000-000000000001';

Map<String, Object?> _appEntry(
  String name, {
  String id = 'stube:tables:app:$_uuid',
}) => {'id': id, 'name': name, 'icon': 'grid'};

Map<String, Object?> _provider(String id, String name, {bool dynamic = true}) {
  final item = navModule(id, name, icon: 'grid');
  if (dynamic) {
    (item['surface']! as Map<String, Object?>)['dynamic_apps'] = true;
  }
  return item;
}

http.Response _apps(List<Map<String, Object?>> items) => http.Response(
  jsonEncode({'items': items}),
  200,
  headers: {'content-type': 'application/json'},
);

http.Response _appsProblem() => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:unavailable',
    'title': 'Unavailable',
    'status': 500,
  }),
  500,
  headers: {'content-type': 'application/problem+json'},
);

/// HouseholdServer with the Tables apps endpoint answered by the test.
class _AppsServer extends http.BaseClient {
  _AppsServer(this._inner);

  final http.Client _inner;
  final calls = <String?>[];
  Future<http.Response> Function(int call, String? household)? onApps;

  static String? _householdOf(http.BaseRequest request) {
    final bearer = request.headers['authorization']?.split(' ').last ?? '';
    final parts = bearer.split('.');
    if (parts.length != 3) return null;
    final payload = jsonDecode(
      utf8.decode(base64Url.decode(base64Url.normalize(parts[1]))),
    );
    return payload is Map ? payload['hh'] as String? : null;
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.method == 'GET' && request.url.path == '/api/tables/v1/apps') {
      final household = _householdOf(request);
      final call = calls.length + 1;
      calls.add(household);
      final response =
          await (onApps?.call(call, household) ??
              Future.value(_apps(const [])));
      return http.StreamedResponse(
        Stream.value(response.bodyBytes),
        response.statusCode,
        headers: response.headers,
        request: request,
      );
    }
    return _inner.send(request);
  }
}

void main() {
  late Phone phone;
  late HouseholdServer server;
  late _AppsServer client;
  late AccountSession session;
  late AccountSessions sessions;
  var signInAgain = 0;
  var signedOut = 0;

  setUp(() async {
    phone = await Phone.create();
    server = HouseholdServer();
    server.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      _provider('tables', 'Tables'),
    ];
    server.modules[cabinId] = [navModule('files', 'Files', icon: 'folder')];
    client = _AppsServer(server.client);
    final signedIn = await signInTo(
      phone,
      client,
      moreScopes: const ['tables:read', 'tables:write'],
    );
    session = signedIn.session;
    sessions = signedIn.sessions;
    signInAgain = 0;
    signedOut = 0;
  });

  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester tester, {
    Future<bool> Function(Uri url)? openInBrowser,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: StubeLanguage.english, child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: client,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: const {},
          openInBrowser: openInBrowser ?? (_) async => true,
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> waitUntil(WidgetTester tester, bool Function() done) async {
    final clock = Stopwatch()..start();
    while (!done() && clock.elapsed < const Duration(seconds: 5)) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 20));
    }
    expect(done(), isTrue, reason: 'timed out waiting for the launcher');
  }

  Future<void> resume(WidgetTester tester) async {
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
    await tester.pump();
  }

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  test('hub_dynamic_app_names_count_unicode_scalars', () {
    final atLimit = '😀' * 80;
    final overLimit = '😀' * 81;
    final parsed = parseDynamicApps('tables', {
      'items': [
        _appEntry(atLimit),
        _appEntry(
          overLimit,
          id: 'stube:tables:app:0190aa00-0000-7000-8000-000000000002',
        ),
      ],
    });

    expect(parsed?.map((entry) => entry.name), [atLimit]);
  });

  testWidgets('hub_dynamic_app_open_fails_closed_without_a_mount', (
    tester,
  ) async {
    final launched = <Uri>[];
    client.onApps = (call, _) async =>
        call == 1 ? _apps([_appEntry('Home Inventory')]) : _apps(const []);
    await open(
      tester,
      openInBrowser: (url) async {
        launched.add(url);
        return true;
      },
    );

    expect(find.text('Home Inventory'), findsOneWidget);
    await tester.tap(find.text('Home Inventory'));
    await waitUntil(
      tester,
      () =>
          client.calls.length >= 2 &&
          find.text("Home Inventory couldn't be opened").evaluate().isNotEmpty,
    );
    await tester.pump();

    expect(launched, isEmpty);
    expect(find.text('Home Inventory'), findsNothing);
    expect(inBar('Files'), findsOneWidget);
  });

  testWidgets('hub_static_module_launch_still_opens_the_browser', (
    tester,
  ) async {
    final launched = <Uri>[];
    await open(
      tester,
      openInBrowser: (url) async {
        launched.add(url);
        return true;
      },
    );

    await tester.tap(inBar('Files'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open in browser'));
    await waitUntil(tester, () => launched.isNotEmpty);

    expect(launched.single.path, '/app/files');
  });

  testWidgets('hub_dynamic_apps_clear_on_switch_or_failure', (tester) async {
    final late = Completer<http.Response>();
    client.onApps = (call, household) {
      if (household == cabinId) return Future.value(_apps(const []));
      return switch (call) {
        1 => Future.value(_apps([_appEntry('Home Inventory')])),
        2 => Future.value(_appsProblem()),
        3 => Future.value(_apps([_appEntry('Home Inventory')])),
        _ => late.future,
      };
    };
    await open(tester);

    expect(find.text('Home Inventory'), findsOneWidget);
    expect(inBar('Files'), findsOneWidget);
    expect(client.calls, [homeId]);

    await resume(tester);
    await waitUntil(
      tester,
      () =>
          client.calls.length >= 2 &&
          find.text('Home Inventory').evaluate().isEmpty,
    );
    expect(find.text('Home Inventory'), findsNothing);
    expect(inBar('Files'), findsOneWidget);

    await resume(tester);
    await waitUntil(
      tester,
      () =>
          client.calls.length >= 3 &&
          find.text('Home Inventory').evaluate().isNotEmpty,
    );

    await resume(tester);
    await waitUntil(tester, () => client.calls.length >= 4);

    await tester.tap(find.byTooltip('Switch household'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cabin').last);
    await settle(
      tester,
      done: () => find.text('Switched to Cabin').evaluate().isNotEmpty,
    );
    late.complete(_apps([_appEntry('Home Inventory')]));
    await settle(tester);

    expect(find.text('Home Inventory'), findsNothing);
    expect(inBar('Files'), findsOneWidget);
    await tester.tap(inBar('Files'));
    await tester.pumpAndSettle();
    expect(find.text('Open in browser'), findsOneWidget);
  });

  testWidgets('hub_invalid_dynamic_targets_are_ignored', (tester) async {
    final invalid = [
      _appEntry('Wrong Module', id: 'stube:photos:album:$_uuid'),
      _appEntry('Remote Target', id: 'https://evil.example/app'),
      _appEntry('Malformed Target', id: 'stube:tables:app:not-a-uuid'),
      _appEntry(
        'Version Four',
        id: 'stube:tables:app:0190aa00-0000-4000-8000-000000000004',
      ),
      _appEntry('Wrong Type', id: 'stube:tables:table:$_uuid'),
    ];
    client.onApps = (_, _) async =>
        _apps([_appEntry('Home Inventory'), ...invalid]);
    await open(tester);

    expect(find.text('Home Inventory'), findsOneWidget);
    for (final app in invalid) {
      expect(find.text(app['name']! as String), findsNothing);
    }
    expect(inBar('Files'), findsOneWidget);
  });

  for (final (name, provider) in [
    (
      'hub_opt_out_provider_is_not_fetched',
      _provider('tables', 'Tables', dynamic: false),
    ),
    (
      'hub_disabled_provider_is_not_fetched',
      () {
        final item = _provider('tables', 'Tables');
        item['enabled'] = false;
        item.remove('surface');
        return item;
      }(),
    ),
  ]) {
    testWidgets(name, (tester) async {
      server.modules[homeId] = [
        navModule('files', 'Files', icon: 'folder'),
        provider,
      ];
      client.onApps = (_, _) async => _apps([_appEntry('Home Inventory')]);
      await open(tester);
      await settle(tester);

      expect(client.calls, isEmpty);
      expect(find.text('Home Inventory'), findsNothing);
      expect(inBar('Files'), findsOneWidget);
    });
  }
}

// A refused sign-in that has not ended keeps what is on screen, marked as possibly out of date.
// A 403, a 404, an ended sign-in or another household removes it.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/refusing_client.dart';
import 'support/webview_platform.dart';

const _stale = 'Couldn’t refresh. This may be out of date.';
const _file = 'stube:files:file:0190a000-0000-7000-8000-000000000001';
const _app = 'stube:tables:app:0190bb00-0000-7000-8000-000000000001';

final _onePixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

/// [NativeServer] with one household app of Tables.
class _Apps extends http.BaseClient {
  _Apps(this.inner);

  final http.BaseClient inner;

  /// The person administers the server, which has a good backup.
  var admin = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final body = switch (request.url.path) {
      '/api/tables/v1/apps' => {
        'items': [
          {'id': _app, 'name': 'Pantry', 'icon': 'grid'},
        ],
      },
      '/api/v1/me' when admin => {'username': 'alex', 'instance_admin': true},
      '/api/v1/system/backup' when admin => {
        'backup': {
          'last_attempt_at': '2026-03-19T09:00:00Z',
          'last_success_at': '2026-03-19T09:00:00Z',
          'last_outcome': 'ok',
        },
        'alert': null,
      },
      _ => null,
    };
    if (body == null) return inner.send(request);
    return http.StreamedResponse(
      Stream.value(utf8.encode(jsonEncode(body))),
      200,
      headers: {'content-type': 'application/json'},
    );
  }
}

bool _recent(String path) => path == '/api/v1/search';
bool _albums(String path) => path.startsWith('/api/photos/v1/albums');
bool _apps(String path) => path == '/api/tables/v1/apps';
bool _mine(String path) => path == '/api/v1/me/households';
bool _report(String path) => path == '/api/v1/system/backup';

void main() {
  late Phone phone;
  late HouseholdServer households;
  late NativeServer native;
  late RefusingClient server;
  late _Apps apps;
  late AccountSession session;
  late AccountSessions sessions;
  var signedOut = 0;

  setUp(() async {
    WebViewPlatform.instance = HostWebViewPlatform();
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
      navModule('tables', 'Tables')
        ..['surface'] = {
          ...navModule('tables', 'Tables')['surface']! as Map<String, Object?>,
          'dynamic_apps': true,
        },
    ];
    households.modules[cabinId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    native = NativeServer(households)
      ..preview = _onePixel
      ..tripHits = [
        {
          'id': _file,
          'type': 'files/file',
          'title': 'Lease.pdf',
          'subtitle': 'Home \u203a Contracts',
          'icon': 'file-text',
          'updated_at': '2026-03-19T10:00:00Z',
          'deep_link': '/files/file/$_file',
          'snippet': '',
          'score': 0.0,
        },
      ]
      ..newShared = [
        {
          'id': 'stube:photos:album:$albumUuid',
          'owner': 'stube:identity:account:sam',
          'role': 'viewer',
          'title': 'Summer',
          'description': '',
          'count': 30,
          'shared': true,
          'new_count': 1,
          'never_opened': false,
          'updated_at': '2026-03-20T07:00:00Z',
        },
      ]
      ..newItems = [
        {
          'id': photosAsset,
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'kind': 'photo',
          'taken_local': '2026-03-19T10:00:00',
          'thumb_v': 'v1',
          'new': true,
          'added_by': null,
        },
      ];
    server = RefusingClient(apps = _Apps(native));
    final signed = await signInTo(
      phone,
      server,
      moreScopes: const ['tables:read'],
    );
    session = signed.session;
    sessions = signed.sessions;
    signedOut = 0;
  });

  tearDown(() => phone.dispose());

  /// Waits until no request has arrived for two seconds of real time: a refused read refreshes
  /// the token over real files and asks once more, which a busy machine draws out.
  Future<void> answered(WidgetTester tester) async {
    final still = Stopwatch()..start();
    for (var more = 0; still.elapsed < const Duration(seconds: 2);) {
      final before = server.asked.length;
      await tester.pump(const Duration(milliseconds: 500));
      await settle(tester);
      if (server.asked.length != before) {
        expect(++more, lessThan(40), reason: 'the requests never stop');
        still.reset();
      }
    }
  }

  /// Waits for the answer to show, however long the token takes to renew on a busy machine.
  Future<void> shown(WidgetTester tester, Finder finder) => settleOrFail(
    tester,
    done: () => finder.evaluate().isNotEmpty,
    what: 'the expected widget',
  );

  Future<void> left(WidgetTester tester, Finder finder) => settleOrFail(
    tester,
    done: () => finder.evaluate().isEmpty,
    what: 'the widget to go',
  );

  Future<void> start(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(390, 1400)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const host = '../../packages/stube_module/assets/host';
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) => StubeLanguageHost(child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          now: () => DateTime(2026, 3, 20, 9),
          loadHostPage: () async => HostPageAssets(
            template: File('$host/host.html').readAsStringSync(),
            bridge: File('$host/host.js').readAsStringSync(),
          ),
          openInBrowser: (_) async => true,
          onSignInAgain: () {},
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byKey(const ValueKey('home-tile-search')).evaluate().isNotEmpty,
      what: 'Home',
    );
    await answered(tester);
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
    await answered(tester);
  }

  /// An ended sign-in refuses every read, and signing out takes real work.
  Future<void> end(WidgetTester tester, Future<void> Function() read) async {
    server
      ..ended = true
      ..refuses = (path) => path.startsWith('/api/');
    await read();
    await settleOrFail(tester, done: () => signedOut > 0, what: 'sign-out');
  }

  final lease = find.text('Lease.pdf');
  final card = find.byKey(const ValueKey('home-new-photos'));
  final tile = find.byKey(const ValueKey('home-tile-$_app'));

  group('Home', () {
    final parts = [
      (name: 'recent files', reads: _recent, shown: lease),
      (name: 'the photos card', reads: _albums, shown: card),
      (name: 'household apps', reads: _apps, shown: tile),
    ];
    for (final part in parts) {
      testWidgets('${part.name} stay while a refused sign-in has not ended', (
        tester,
      ) async {
        await start(tester);
        expect(part.shown, findsOneWidget);
        expect(find.text(_stale), findsNothing);

        server.refuses = part.reads;
        await resume(tester);
        await shown(tester, find.text(_stale));
        await shown(tester, part.shown);
        expect(part.shown, findsOneWidget);
        expect(find.text(_stale), findsOneWidget);

        server.refuses = (_) => false;
        await tester.tap(find.text('Retry'));
        await answered(tester);
        await left(tester, find.text(_stale));
        await shown(tester, part.shown);
        expect(part.shown, findsOneWidget);
        expect(find.text(_stale), findsNothing);
        expect(signedOut, 0);
      });

      for (final status in [403, 404]) {
        testWidgets('${part.name} go at once on $status', (tester) async {
          await start(tester);
          server.refuses = part.reads;
          await resume(tester);
          await shown(tester, find.text(_stale));
          server.refuses = (_) => false;
          if (status == 403) {
            server.forbids = part.reads;
          } else {
            server.misses = part.reads;
          }
          await resume(tester);
          await left(tester, part.shown);
          expect(part.shown, findsNothing);
          expect(find.text(_stale), findsNothing);
        });
      }

      testWidgets('${part.name} go when the sign-in has ended', (tester) async {
        await start(tester);
        await end(tester, () => resume(tester));
        expect(signedOut, greaterThan(0));
        expect(part.shown, findsNothing);
      });
    }

    testWidgets('nothing kept shows after switching household, in any frame', (
      tester,
    ) async {
      await start(tester);
      server.refuses = (path) => _recent(path) || _albums(path) || _apps(path);
      await resume(tester);
      await shown(tester, find.text(_stale));
      for (final part in [lease, card, tile]) {
        await shown(tester, part);
        expect(part, findsOneWidget);
      }

      // The cabin's own reads are refused too, so nothing new could hide the old.
      server.household = cabinId;
      await tester.tap(find.byTooltip('Switch household'));
      await settle(tester);
      await tester.tap(find.text('Cabin').last);
      for (var frame = 0; frame < 80; frame++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump(const Duration(milliseconds: 16));
        for (final part in [lease, card, tile, find.text(_stale)]) {
          expect(part, findsNothing, reason: 'frame $frame');
        }
      }
      // Nor once everything the switch asked for has been answered.
      await answered(tester);
      expect(lease, findsNothing);
      expect(card, findsNothing);
      expect(tile, findsNothing);
      expect(find.text(_stale), findsNothing);
    });
  });

  group('search', () {
    Future<void> search(WidgetTester tester, [String words = 'lease']) async {
      await tester.enterText(find.byType(TextField), words);
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await answered(tester);
    }

    Future<void> open(WidgetTester tester) async {
      await start(tester);
      await tester.tap(find.byKey(const ValueKey('home-tile-search')));
      await answered(tester);
      await search(tester);
      expect(lease, findsWidgets);
    }

    Finder result() => find.widgetWithText(StubeValueTile, 'Lease.pdf');

    testWidgets('results stay for the same words while refused', (
      tester,
    ) async {
      await open(tester);
      server.refuses = _recent;
      await resume(tester);
      expect(result(), findsOneWidget);
      await shown(tester, find.text(_stale));
      expect(find.text(_stale), findsOneWidget);
      await search(tester);
      expect(result(), findsOneWidget);

      server.refuses = (_) => false;
      await tester.tap(find.text('Retry'));
      await answered(tester);
      await left(tester, find.text(_stale));
      await shown(tester, result());
      expect(result(), findsOneWidget);
      expect(find.text(_stale), findsNothing);
    });

    testWidgets('no old results under new words', (tester) async {
      await open(tester);
      server.refuses = _recent;
      await search(tester, 'garden');
      expect(result(), findsNothing);
      expect(find.text(_stale), findsNothing);
      await search(tester);
      expect(result(), findsNothing);
    });

    for (final status in [403, 404]) {
      testWidgets('kept results go at once on $status', (tester) async {
        await open(tester);
        server.refuses = _recent;
        await resume(tester);
        await shown(tester, find.text(_stale));
        server.refuses = (_) => false;
        if (status == 403) {
          server.forbids = _recent;
        } else {
          server.misses = _recent;
        }
        await tester.tap(find.text('Retry'));
        await answered(tester);
        await left(tester, result());
        expect(result(), findsNothing);
        expect(find.text(_stale), findsNothing);
      });
    }

    testWidgets('results go when the sign-in has ended', (tester) async {
      await open(tester);
      await end(tester, () => resume(tester));
      expect(signedOut, greaterThan(0));
      expect(result(), findsNothing);
    });
  });

  group('households', () {
    const row = 'Flat';
    final reload = find.byTooltip('Refresh households');

    Future<void> open(WidgetTester tester) async {
      await start(tester);
      await chooseSettings(tester);
      await answered(tester);
      expect(find.widgetWithText(StubeValueTile, row), findsOneWidget);
    }

    Future<void> again(WidgetTester tester) async {
      await tester.tap(reload);
      await answered(tester);
    }

    testWidgets('stay while refused, and switching is off', (tester) async {
      await open(tester);
      server.refuses = _mine;
      await again(tester);
      expect(find.widgetWithText(StubeValueTile, row), findsOneWidget);
      await shown(tester, find.text(_stale));
      expect(find.text(_stale), findsOneWidget);
      await tester.tap(find.widgetWithText(StubeValueTile, row));
      await answered(tester);
      expect(find.text('Cabin'), findsNothing);

      server.refuses = (_) => false;
      await tester.tap(find.text('Retry'));
      await answered(tester);
      await left(tester, find.text(_stale));
      expect(find.text(_stale), findsNothing);
      await tester.tap(find.widgetWithText(StubeValueTile, row));
      await answered(tester);
      expect(find.text('Cabin'), findsOneWidget);
    });

    for (final status in [403, 404]) {
      testWidgets('go at once on $status', (tester) async {
        await open(tester);
        server.refuses = _mine;
        await again(tester);
        await shown(tester, find.text(_stale));
        server.refuses = (_) => false;
        if (status == 403) {
          server.forbids = _mine;
        } else {
          server.misses = _mine;
        }
        await again(tester);
        await left(tester, find.widgetWithText(StubeValueTile, row));
        expect(find.widgetWithText(StubeValueTile, row), findsNothing);
        expect(find.text(_stale), findsNothing);
      });
    }

    testWidgets('an ended sign-in signs out', (tester) async {
      await open(tester);
      await end(tester, () => again(tester));
      expect(signedOut, greaterThan(0));
    });
  });

  group('the backup card', () {
    final last = find.textContaining('Last good backup');
    final again = find.text('Check again');

    Future<void> open(WidgetTester tester) async {
      apps.admin = true;
      await start(tester);
      await chooseSettings(tester);
      await answered(tester);
      await shown(tester, last);
    }

    Future<void> press(WidgetTester tester, Finder finder) async {
      await tester.ensureVisible(finder);
      await tester.tap(finder);
      await answered(tester);
    }

    Future<void> refused(WidgetTester tester) async {
      server.refuses = _report;
      await press(tester, again);
      await shown(tester, find.text(_stale));
    }

    testWidgets('stays, marked as possibly out of date', (tester) async {
      await open(tester);
      await refused(tester);
      expect(last, findsOneWidget);

      server.refuses = (_) => false;
      await press(tester, find.text('Retry'));
      await shown(tester, last);
      expect(find.text(_stale), findsNothing);
    });

    for (final status in [403, 404]) {
      testWidgets('goes at once on $status', (tester) async {
        await open(tester);
        await refused(tester);
        server.refuses = (_) => false;
        status == 403 ? server.forbids = _report : server.misses = _report;
        await press(tester, find.text('Retry'));
        await left(tester, last);
        expect(find.text(_stale), findsNothing);
      });
    }

    testWidgets('goes when the sign-in has ended', (tester) async {
      await open(tester);
      await end(tester, () => press(tester, again));
      expect(signedOut, greaterThan(0));
      expect(last, findsNothing);
    });
  });
}

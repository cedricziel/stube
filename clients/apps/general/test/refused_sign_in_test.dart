// A server that refuses even a fresh token has not ended the sign-in: Hub says so where the person
// is and keeps them signed in. A sign-in the server ended, or a phone without its token, signs out.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/webview_platform.dart';
import 'tables_fixture.dart';

const _signIn = 'Sign in again';
const _refusal = "The server didn't accept your sign-in.";
const _host = '../../packages/stube_module/assets/host';

/// The Hub server, until told to refuse some paths even with a fresh token.
class _Refusing extends http.BaseClient {
  _Refusing(this.server);

  final http.BaseClient server;
  bool Function(String path) refuses = (_) => false;

  /// The server ended the sign-in: a refresh answers `invalid_grant`.
  var ended = false;

  /// Paths the server no longer lets this person read.
  bool Function(String path) forbids = (_) => false;

  /// Runs before each refusal.
  void Function()? onRefused;

  final asked = <String>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    asked.add(path);
    if (path == '/oauth/token' &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      return ended
          ? _json(400, {'error': 'invalid_grant'})
          : _json(200, {
              'access_token': accessFor(homeId),
              'refresh_token': 'refresh-SECRET-2',
              'expires_in': 3600,
            });
    }
    if (forbids(path)) {
      return _json(403, {
        'type': 'urn:stube:problem:forbidden',
        'title': 'Forbidden',
        'status': 403,
      }, 'application/problem+json');
    }
    if (refuses(path)) {
      onRefused?.call();
      return _json(401, {
        'type': 'urn:stube:problem:unauthenticated',
        'title': 'Unauthenticated',
        'status': 401,
      }, 'application/problem+json');
    }
    return server.send(request);
  }

  static http.StreamedResponse _json(
    int status,
    Object body, [
    String type = 'application/json',
  ]) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    status,
    headers: {'content-type': type},
  );
}

/// A page of Hub: how a person gets there, and what its own reads are.
typedef _Page = ({
  String name,
  bool Function(String path) reads,
  Future<void> Function(WidgetTester tester) open,
  // Read as Hub starts, ahead of the person opening the page.
  bool early,
});

void main() {
  late Phone phone;
  late HouseholdServer households;
  late _Refusing server;
  late AccountSession session;
  late AccountSessions sessions;
  late ServerRegistry registry;
  var signedOut = 0;
  var signInAgain = 0;

  setUp(() async {
    WebViewPlatform.instance = HostWebViewPlatform();
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('tables', 'Tables'),
    ];
    households.extraManifestModules.add({
      'id': 'tables',
      'version': '0.1.0',
      'authorized': true,
      'surface': {
        'nav': {'name': 'Tables', 'icon': 'grid'},
        'routes': ['/tables', '/tables/table/{id}'],
        'open_with': <Object>[],
        'share_targets': <Object>[],
      },
      'bundle': null,
      'content_reads': <String>[],
    });
    server = _Refusing(TablesServer(households)..notifications = true);
    final signed = await signInTo(
      phone,
      server,
      moreScopes: const ['tables:read', 'tables:write'],
    );
    session = signed.session;
    sessions = signed.sessions;
    registry = ServerRegistry.release(
      httpClient: server,
      storage: FileServerStorage(File('${phone.root.path}/servers.json')),
    );
    await registry.load();
    signedOut = 0;
    signInAgain = 0;
  });

  tearDown(() => phone.dispose());

  /// Lets a refused request refresh its token, which reads and writes real files, and ask again.
  Future<void> answered(WidgetTester tester) async {
    for (var round = 0; round < 6; round++) {
      await tester.pump(const Duration(milliseconds: 500));
      await settle(tester);
    }
  }

  /// Waits for the answers still on their way: each refused read refreshes the token once, over
  /// real files, and asks once more, which a busy machine draws out. Something that keeps asking
  /// never falls quiet and fails here.
  Future<void> quiet(WidgetTester tester) async {
    var still = 0;
    for (var round = 0; still < 3; round++) {
      expect(round, lessThan(20), reason: 'the requests never stop');
      final before = server.asked.length;
      await answered(tester);
      still = server.asked.length == before ? still + 1 : 0;
    }
  }

  /// Starts Hub and waits for the shell, or for [until] where there is no shell to come.
  Future<void> start(WidgetTester tester, {Finder? until}) async {
    tester.view
      ..physicalSize = const Size(390, 844)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) => StubeLanguageHost(child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubModulesFor(registry),
          discovery: () => DiscoveryAvailability(registry: registry),
          notifications:
              (
                context, {
                required isCurrent,
                required onAuthenticationFailure,
              }) => NotificationsClient(
                session: session,
                httpClient: server,
                isCurrent: isCurrent,
                onAuthenticationFailure: onAuthenticationFailure,
                language: () => 'en',
              ),
          openInBrowser: (_) async => true,
          loadHostPage: () async => HostPageAssets(
            template: File('$_host/host.html').readAsStringSync(),
            bridge: File('$_host/host.js').readAsStringSync(),
          ),
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, _) => signedOut++,
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          signedOut > 0 ||
          (until ?? find.byType(NavigationBar)).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await answered(tester);
  }

  Future<void> destination(WidgetTester tester, String label) async {
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text(label),
      ),
    );
    await answered(tester);
  }

  Future<void> setting(WidgetTester tester, String title) async {
    await chooseSettings(tester);
    await answered(tester);
    await tester.ensureVisible(find.text(title));
    await tester.tap(find.text(title));
    await answered(tester);
  }

  Future<void> backgroundAndBack(WidgetTester tester) async {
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

  final pages = <_Page>[
    (
      name: 'the app list',
      reads: (path) => path == '/api/v1/household/modules',
      open: backgroundAndBack,
      early: false,
    ),
    (
      name: 'Home',
      reads: (path) =>
          path.startsWith('/api/') && path != '/api/v1/household/modules',
      open: (tester) async {
        await destination(tester, 'Files');
        await destination(tester, 'Home');
        await backgroundAndBack(tester);
      },
      early: false,
    ),
    (
      name: 'Files',
      reads: (path) => path == '/bff/handoff' || path == '/api/v1/ui/manifest',
      open: (tester) => destination(tester, 'Files'),
      early: true,
    ),
    (
      name: 'Tables',
      reads: (path) => path.startsWith('/api/tables/'),
      open: (tester) => destination(tester, 'Tables'),
      early: false,
    ),
    (
      name: 'members',
      reads: (path) => path.startsWith('/api/v1/household/members'),
      open: (tester) => setting(tester, 'Household members'),
      early: false,
    ),
    (
      name: 'sessions',
      reads: (path) => path.startsWith('/api/v1/me/sessions'),
      open: (tester) => setting(tester, 'Sessions and devices'),
      early: false,
    ),
    (
      name: 'notifications',
      reads: (path) => path.startsWith('/api/v1/notifications'),
      open: (tester) async {
        await tester.tap(find.byType(NotificationsBell));
        await answered(tester);
      },
      early: false,
    ),
  ];

  /// Every button that leads to the sign-in page, whichever kind draws it.
  final signInButtons = find.ancestor(
    of: find.text(_signIn),
    matching: find.bySubtype<ButtonStyleButton>(),
  );

  final tryAgain = find.ancestor(
    of: find.text('Try again'),
    matching: find.bySubtype<ButtonStyleButton>(),
  );

  Future<void> bannerShows(WidgetTester tester) => settleOrFail(
    tester,
    done: () => find.byType(MaterialBanner).evaluate().isNotEmpty,
    what: 'the banner',
  );

  Future<void> refuse(
    WidgetTester tester,
    bool Function(String) refuses,
  ) async {
    server.refuses = refuses;
    await backgroundAndBack(tester);
    await bannerShows(tester);
    await quiet(tester);
  }

  testWidgets('a refused app list keeps the tabs and the open page', (
    tester,
  ) async {
    await start(tester);
    await destination(tester, 'Tables');
    await refuse(tester, (path) => path == '/api/v1/household/modules');

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('Tables'), findsWidgets);
    expect(find.byType(MaterialBanner), findsOneWidget);
    expect(signInButtons, findsOneWidget);
  });

  testWidgets('without an app list the page offers it, without a banner', (
    tester,
  ) async {
    server.refuses = (path) => path == '/api/v1/household/modules';
    await start(tester, until: find.byType(FilledButton));
    await quiet(tester);

    expect(find.byType(NavigationBar), findsNothing);
    expect(find.byType(MaterialBanner), findsNothing);
    expect(find.widgetWithText(FilledButton, _signIn), findsOneWidget);
    expect(signInButtons, findsOneWidget);
  });

  testWidgets('a tab that never loaded has Try again under the banner', (
    tester,
  ) async {
    await start(tester);
    server.refuses = (path) => path == '/api/v1/ui/manifest';
    await destination(tester, 'Tables');
    await bannerShows(tester);
    await quiet(tester);

    expect(find.byType(MaterialBanner), findsOneWidget);
    expect(signInButtons, findsOneWidget);
    expect(tryAgain, findsOneWidget);

    server.refuses = (_) => false;
    await tester.tap(tryAgain);
    await quiet(tester);
    expect(tryAgain, findsNothing);
    expect(signedOut, 0);
  });

  final close = find.widgetWithText(TextButton, 'Close');

  /// A read nobody asked for, as the watch makes it, is refused without bringing the banner back.
  Future<void> refusedInTheBackground(WidgetTester tester) async {
    await quiet(tester);
    expect(find.byType(MaterialBanner), findsNothing);
    final before = server.asked.length;
    unawaited(
      tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'dev.stube.general/watch',
        const StandardMethodCodec().encodeMethodCall(
          const MethodCall('shopping', {'list': 'today'}),
        ),
        (_) {},
      ),
    );
    await quiet(tester);
    expect(server.asked.length, greaterThan(before));
    expect(find.byType(MaterialBanner), findsNothing);
  }

  final ios = TargetPlatformVariant.only(TargetPlatform.iOS);

  testWidgets(
    'after Close the banner returns only once the person does something',
    (tester) async {
      await start(tester);
      await refuse(tester, (path) => path.startsWith('/api/'));
      await tester.tap(close);
      await refusedInTheBackground(tester);

      await destination(tester, 'Tables');
      await quiet(tester);
      expect(find.byType(MaterialBanner), findsOneWidget);
    },
    variant: ios,
  );

  testWidgets('Close with the keyboard keeps the banner away', (tester) async {
    await start(tester);
    await refuse(tester, (path) => path.startsWith('/api/'));
    Focus.of(tester.element(find.text('Close'))).requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await refusedInTheBackground(tester);
  }, variant: ios);

  testWidgets('Close with a screen reader keeps the banner away', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await start(tester);
    await refuse(tester, (path) => path.startsWith('/api/'));
    final node = tester.getSemantics(close).id;
    final elsewhere = tester.getSemantics(find.byType(NavigationBar)).id;
    for (final (type, id) in [
      (SemanticsAction.tap, node),
      (SemanticsAction.didLoseAccessibilityFocus, node),
      (SemanticsAction.didGainAccessibilityFocus, elsewhere),
    ]) {
      tester.binding.platformDispatcher.onSemanticsActionEvent!(
        SemanticsActionEvent(
          type: type,
          viewId: tester.view.viewId,
          nodeId: id,
        ),
      );
      await tester.pump();
    }
    await refusedInTheBackground(tester);
    semantics.dispose();
  }, variant: ios);

  testWidgets('an app list that loads again takes the banner with it', (
    tester,
  ) async {
    await start(tester);
    await destination(tester, 'Tables');
    await refuse(tester, (path) => path == '/api/v1/household/modules');

    server.refuses = (_) => false;
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => find.byType(MaterialBanner).evaluate().isEmpty,
      what: 'the banner to go',
    );
    expect(find.byType(NavigationBar), findsOneWidget);

    await refuse(tester, (path) => path == '/api/v1/household/modules');
    expect(find.byType(MaterialBanner), findsOneWidget);
  });

  testWidgets('a refusal the server has since answered shows no banner', (
    tester,
  ) async {
    await start(tester);
    var refusals = 0;
    server
      ..refuses = ((path) => path == '/api/v1/household/modules')
      // The refusal after the refresh: Hub then looks for the token before it says anything.
      ..onRefused = () {
        if (++refusals == 2) phone.secrets.holdReads = Completer();
      };
    await backgroundAndBack(tester);
    await settleOrFail(
      tester,
      done: () => phone.secrets.holdReads != null,
      what: 'the refusal after the refresh',
    );
    final held = phone.secrets.holdReads!;
    phone.secrets.holdReads = null;

    server.refuses = (_) => false;
    await backgroundAndBack(tester);
    await quiet(tester);
    held.complete();
    await quiet(tester);

    expect(find.byType(MaterialBanner), findsNothing);
  });

  testWidgets('the banner stays while a page is still refused', (tester) async {
    await start(tester);
    server.refuses = (path) => path.startsWith('/api/tables/');
    await destination(tester, 'Tables');
    await bannerShows(tester);
    await quiet(tester);
    expect(find.byType(MaterialBanner), findsOneWidget);

    // The app list loads, which says nothing about Tables.
    await backgroundAndBack(tester);
    await quiet(tester);
    expect(find.byType(MaterialBanner), findsOneWidget);

    server.refuses = (_) => false;
    await tester.tap(find.text('Retry'));
    await settleOrFail(
      tester,
      done: () => find.byType(MaterialBanner).evaluate().isEmpty,
      what: 'the banner to go',
    );
    expect(signedOut, 0);
  });

  testWidgets('a forbidden app list still takes the pages away', (
    tester,
  ) async {
    await start(tester);
    await destination(tester, 'Tables');
    server.forbids = (path) => path == '/api/v1/household/modules';
    await backgroundAndBack(tester);
    await quiet(tester);

    expect(find.byType(NavigationBar), findsNothing);
  });

  testWidgets('the refused app list says why in German', (tester) async {
    tester.platformDispatcher
      ..localeTestValue = const Locale('de')
      ..localesTestValue = const [Locale('de')];
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    server.refuses = pages.first.reads;
    await start(tester, until: find.byType(FilledButton));
    await quiet(tester);

    expect(find.text('Melde dich noch einmal an'), findsOneWidget);
    expect(
      find.text('Der Server hat deine Anmeldung nicht angenommen.'),
      findsOneWidget,
    );
  });

  for (final page in pages) {
    testWidgets('a refused fresh token on ${page.name} keeps the sign-in', (
      tester,
    ) async {
      if (page.early) server.refuses = page.reads;
      await start(tester);
      server.refuses = page.reads;
      await page.open(tester);
      final button = find.widgetWithText(TextButton, _signIn);
      await settleOrFail(
        tester,
        done: () => button.evaluate().isNotEmpty,
        what: 'the offer to sign in again',
      );
      await answered(tester);

      expect(server.asked.where(page.reads), isNotEmpty);
      expect(signedOut, 0);
      expect(phone.secrets.values, isNotEmpty);
      expect(find.byType(StubeLoading), findsNothing);
      expect(find.textContaining('Unauthenticated'), findsNothing);
      expect(find.textContaining('no longer signed in'), findsNothing);
      if (const ['Tables', 'notifications'].contains(page.name)) {
        expect(find.textContaining(_refusal), findsOneWidget);
      }
      expect(button, findsOneWidget);
      await quiet(tester);
      final asked = server.asked.length;
      await answered(tester);
      expect(server.asked.length, asked, reason: 'nothing asks in a loop');
      expect(signInAgain, 0, reason: 'no sign-in page opens by itself');

      await tester.tap(button);
      await tester.pump();
      expect(signInAgain, 1);
    });

    testWidgets('a sign-in the server ended signs out on ${page.name}', (
      tester,
    ) async {
      void end() => server
        ..refuses = page.reads
        ..ended = true;
      if (page.early) end();
      await start(tester);
      end();
      if (signedOut == 0) await page.open(tester);
      await settleOrFail(
        tester,
        done: () => signedOut > 0,
        what: 'the sign-out',
      );
      expect(phone.secrets.values, isEmpty);
    });

    testWidgets('a phone that keeps no token signs out on ${page.name}', (
      tester,
    ) async {
      void lose() => server
        ..refuses = page.reads
        // A refusal that follows a refresh.
        ..onRefused = () {
          if (server.asked.contains('/oauth/token')) {
            phone.secrets.values.clear();
          }
        };
      if (page.early) lose();
      await start(tester);
      if (!page.early) lose();
      if (signedOut == 0) await page.open(tester);
      await settleOrFail(
        tester,
        done: () => signedOut > 0,
        what: 'the sign-out',
      );
    });
  }
}

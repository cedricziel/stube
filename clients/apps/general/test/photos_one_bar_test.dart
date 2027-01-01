// The Photos tab of a phone has one bar, the Library's own, with one magnifying glass that searches
// photos. Hub's household search stays on Home and the other tabs.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

void main() {
  late Phone phone;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late ServerRegistry registry;

  setUp(() async {
    phone = await Phone.create();
    final households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    server = NativeServer(households)..notifications = true;
    final signed = await signInTo(
      phone,
      server,
      moreScopes: const ['photos:read'],
    );
    session = signed.session;
    sessions = signed.sessions;
    registry = ServerRegistry.release(
      httpClient: server,
      storage: FileServerStorage(File('${phone.root.path}/servers.json')),
    );
    await registry.load();
  });

  tearDown(() => phone.dispose());

  final glass = find.byWidgetPredicate(
    (widget) => widget is StubeIcon && widget.name == 'search',
  );
  final bell = find.byType(NotificationsBell);
  Finder tab(String name) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(name),
  );

  Future<void> open(WidgetTester tester, Size size, {double text = 1}) async {
    tester.platformDispatcher.textScaleFactorTestValue = text;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1
      ..padding = const FakeViewPadding(top: 47)
      ..viewPadding = const FakeViewPadding(top: 47);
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
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byType(NavigationBar).evaluate().isNotEmpty ||
          find.byType(NavigationRail).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);
  }

  Future<void> photos(WidgetTester tester, Finder item) async {
    await tester.tap(item);
    await settleOrFail(
      tester,
      done: () =>
          find.byType(StubeMediaTile).evaluate().isNotEmpty &&
          find.byTooltip('Search').evaluate().isNotEmpty &&
          bell.evaluate().isNotEmpty,
      what: 'the library',
    );
    await settle(tester);
  }

  testWidgets('the Photos tab has one bar and one magnifying glass', (
    tester,
  ) async {
    await open(tester, const Size(390, 844));
    await photos(tester, tab('Photos'));

    expect(find.byType(AppBar), findsNothing);
    expect(glass, findsOneWidget);
    expect(find.byTooltip('Search household'), findsNothing);
    expect(bell, findsOneWidget);
    // The row stands where the bar did: below the status bar, in one line.
    final search = tester.getRect(find.byTooltip('Search'));
    expect(search.top, greaterThanOrEqualTo(47));
    expect(search.top, lessThan(47 + kToolbarHeight));
    expect(tester.getCenter(bell).dy, search.center.dy);

    await tester.tap(find.byTooltip('Search'));
    await settleOrFail(
      tester,
      done: () => find.text('Search photos').evaluate().isNotEmpty,
      what: 'the photo search',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(tab('Files'));
    await settle(tester);
    expect(find.byTooltip('Search household'), findsOneWidget);
    expect(find.byType(AppBar), findsOneWidget);
  });

  testWidgets('the row holds its buttons at 320 and twice the text size', (
    tester,
  ) async {
    await open(tester, const Size(320, 700), text: 2);
    await photos(tester, tab('Photos'));

    expect(tester.takeException(), isNull);
    expect(tester.getRect(bell).right, lessThanOrEqualTo(320));
    expect(tester.getRect(find.byTooltip('Search')).left, greaterThan(0));
  });

  testWidgets('a wide window keeps its bar above the Library', (tester) async {
    await open(tester, const Size(900, 844));
    await photos(
      tester,
      find.descendant(
        of: find.byType(NavigationRail),
        matching: find.text('Photos'),
      ),
    );

    expect(find.byType(AppBar), findsOneWidget);
    expect(glass, findsOneWidget);
    expect(bell, findsOneWidget);
  });
}

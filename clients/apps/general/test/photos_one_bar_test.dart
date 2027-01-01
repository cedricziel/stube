// The Photos tab of a phone has one bar, the Library's own, with one magnifying glass that searches
// photos. Hub's household search stays on Home and the other tabs.

import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';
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

  // Enough photos to scroll the month's heading away.
  void september() => server
    ..libraryMonth = '2026-09'
    ..libraryIds = [
      for (var i = 10; i < 70; i++)
        'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4$i',
    ];

  Future<void> german(WidgetTester tester, Size size) async {
    september();
    await tester.runAsync(loadBundledFont);
    tester.platformDispatcher.localesTestValue = const [Locale('de')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await open(tester, size);
    await tester.tap(
      size.width < 600
          ? tab('Photos')
          : find.descendant(
              of: find.byType(NavigationRail),
              matching: find.text('Photos'),
            ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
      what: 'the library',
    );
    await settle(tester);
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -400));
    await tester.pumpAndSettle();
  }

  final month = find.byWidgetPredicate(
    (widget) => widget is Text && widget.semanticsLabel == 'September 2026',
  );

  testWidgets('a narrow row shortens the month instead of cutting it', (
    tester,
  ) async {
    await german(tester, const Size(320, 700));

    expect(tester.widget<Text>(month).data, isNot('September 2026'));
    expect(tester.widget<Text>(month).data, startsWith('Sept'));
    final drawn = find.descendant(of: month, matching: find.byType(RichText));
    expect(
      tester.renderObject<RenderParagraph>(drawn).didExceedMaxLines,
      isFalse,
    );
  });

  testWidgets('a row with room names the month in full', (tester) async {
    await german(tester, const Size(900, 844));

    expect(tester.widget<Text>(month).data, 'September 2026');
  });

  // In large text the month's Select button has a line of its own.
  for (final text in [1.0, 2.0]) {
    testWidgets('selecting photos at $text times the text moves none of them', (
      tester,
    ) async {
      september();
      await tester.runAsync(loadBundledFont);
      await open(tester, const Size(320, 700), text: text);
      await photos(tester, tab('Photos'));
      await tester.pumpAndSettle();
      final tile = find.byType(StubeMediaTile).first;
      final before = tester.getRect(tile);
      final name = find.text('September 2026');
      final heading = tester.getRect(name);

      await tester.longPressAt(before.topLeft + const Offset(8, 8));
      await tester.pumpAndSettle();

      expect(find.byType(StubeSelectionBar), findsOneWidget);
      expect(tester.getRect(tile), before);
      expect(tester.getRect(name), heading);
      expect(find.text('Select'), findsNothing);
    });
  }

  testWidgets('selecting photos puts the row away for the selection bar', (
    tester,
  ) async {
    september();
    await tester.runAsync(loadBundledFont);
    await open(tester, const Size(320, 700));
    await photos(tester, tab('Photos'));
    await tester.pumpAndSettle();
    final tile = find.byType(StubeMediaTile).first;
    final before = tester.getRect(tile);

    // The corner: the fake sends no picture, so a retry button fills the middle.
    await tester.longPressAt(before.topLeft + const Offset(8, 8));
    await tester.pumpAndSettle();
    expect(find.byType(StubeSelectionBar), findsOneWidget);

    expect(find.text('Albums'), findsNothing);
    expect(find.byTooltip('Search'), findsNothing);
    expect(find.byType(NavigationBar), findsNothing);
    final bar = tester.getRect(find.byType(StubeSelectionBar));
    expect(bar.top, 0);
    expect(bar.height, 47 + kToolbarHeight);
    expect(tester.getRect(tile).top, before.top);

    await tester.tap(find.byTooltip('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Search'), findsOneWidget);
    expect(tester.getRect(tile).top, before.top);
  });

  testWidgets('the Library below the row keeps no room for the status bar', (
    tester,
  ) async {
    await open(tester, const Size(320, 700));
    await photos(tester, tab('Photos'));

    final list = tester.element(find.byType(CustomScrollView));
    expect(MediaQuery.paddingOf(list).top, 0);
  });
}

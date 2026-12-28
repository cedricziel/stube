import 'package:flutter_test/flutter_test.dart';
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

void main() {
  late Phone phone;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late IncomingLinks links;
  var now = DateTime(2026, 3, 20, 9);

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
      navModule('notes', 'Notes', icon: 'file-text'),
    ];
    households.modules[cabinId] = [navModule('files', 'Files', icon: 'folder')];
    server = NativeServer(households);
    final signedIn = await signInTo(phone, server);
    session = signedIn.session;
    sessions = signedIn.sessions;
    links = IncomingLinks();
    now = DateTime(2026, 3, 20, 9);
  });

  tearDown(() async {
    links.dispose();
    await phone.dispose();
  });

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    ThemeData? theme,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: theme ?? StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          incomingLinks: links,
          now: () => now,
          openInBrowser: (_) async => true,
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () =>
          find.byKey(const ValueKey('home-tile-search')).evaluate().isNotEmpty,
      what: 'Home',
    );
  }

  Finder tile(String id) => find.byKey(ValueKey('home-tile-$id'));

  testWidgets('hub_opens_on_home', (tester) async {
    await open(tester);
    await settle(tester);
    final name = session.record.name?.trim() ?? '';
    expect(
      find.text(name.isEmpty ? 'Good morning' : 'Good morning, $name'),
      findsOneWidget,
    );
    expect(find.text('Friday, March 20, 2026'), findsOneWidget);
    expect(find.text('Home'), findsWidgets);
    expect(find.byTooltip('Account and settings'), findsOneWidget);
    final bar = tester.widget<NavigationBar>(find.byType(NavigationBar));
    expect(bar.selectedIndex, 0);
    expect((bar.destinations.first as NavigationDestination).label, 'Home');
    expect(server.libraryReads(), 0, reason: 'no app is opened at start');
    await tester.tap(find.byTooltip('Account and settings'));
    await settle(tester);
    expect(find.text('Sessions and devices'), findsOneWidget);
  });

  testWidgets('a_tile_opens_its_app_and_an_app_that_is_off_has_none', (
    tester,
  ) async {
    await open(tester);
    expect(tile('files'), findsOneWidget);
    expect(tile('photos'), findsOneWidget);
    expect(tile('music'), findsNothing);
    await tester.tap(tile('notes'));
    await settle(tester);
    expect(find.text('Open in browser'), findsOneWidget);
    expect(find.textContaining('Good morning'), findsNothing);
  });

  testWidgets('a_link_still_goes_to_its_target', (tester) async {
    links.offer('${session.server.origin}/app/notes');
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          incomingLinks: links,
          openInBrowser: (_) async => true,
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.text('Open in browser').evaluate().isNotEmpty,
      what: 'the linked app',
    );
  });

  testWidgets('a_household_with_no_apps_still_has_home', (tester) async {
    households.modules[homeId] = [];
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find
          .text('No apps are turned on for this household.')
          .evaluate()
          .isNotEmpty,
      what: 'Home without apps',
    );
    expect(find.byType(NavigationBar), findsOneWidget);
  });

  testWidgets('switching_on_home_stays_on_home', (tester) async {
    await open(tester);
    await settleOrFail(
      tester,
      done: () => find.byTooltip('Switch household').evaluate().isNotEmpty,
      what: 'the household chooser',
    );
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    await tester.tap(find.text('Cabin').last);
    await settleOrFail(
      tester,
      done: () =>
          tile('files').evaluate().isNotEmpty &&
          tile('photos').evaluate().isEmpty,
      what: 'the other household',
    );
    expect(find.textContaining('Good morning'), findsOneWidget);
  });

  for (final (name, size, scale, dark) in [
    ('small', const Size(320, 640), 2.0, false),
    ('large', const Size(834, 1194), 1.0, true),
    ('large text', const Size(834, 1194), 2.0, false),
  ]) {
    testWidgets('home_fits_small_wide_large_and_dark ($name)', (tester) async {
      await open(
        tester,
        size: size,
        textScale: scale,
        theme: dark ? StubeTheme.dark() : null,
      );
      await settle(tester);
      expect(tester.takeException(), isNull);
      await tester.ensureVisible(tile('search'));
      await tester.pump();
      expect(tile('search').hitTestable(), findsOneWidget);
    });
  }

  testWidgets('home_tiles_are_named_and_large_enough', (tester) async {
    final semantics = tester.ensureSemantics();
    await open(tester, size: const Size(320, 640));
    await settle(tester);
    for (final (id, label) in [('files', 'Files'), ('search', 'Search')]) {
      expect(
        tester.getSemantics(tile(id)),
        matchesSemantics(
          label: label,
          isButton: true,
          hasTapAction: true,
          hasFocusAction: true,
          isFocusable: true,
        ),
      );
      final size = tester.getSize(tile(id));
      expect(size.width, greaterThanOrEqualTo(48));
      expect(size.height, greaterThanOrEqualTo(48));
    }
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    semantics.dispose();
  });
}

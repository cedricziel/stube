import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/household_search_page.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/notifications/notifications_controller.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'support/bundled_font.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/notices.dart';
import 'support/webview_platform.dart';

void main() {
  late Phone phone;
  late ServerRegistry registry;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late FakeNotices notices;
  final launched = <Uri>[];
  var now = DateTime(2026, 3, 20);

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    households.objects[homeId] = {
      noticeAlbum: objectSummary(
        noticeAlbum,
        type: 'photos/album',
        deepLink: '/photos/album/$noticeAlbum',
      ),
    };
    server = NativeServer(households)..notifications = true;
    final signedIn = await signInTo(phone, server);
    registry = ServerRegistry.release(
      httpClient: server,
      storage: FileServerStorage(File('${phone.root.path}/servers.json')),
    );
    await registry.load();
    session = signedIn.session;
    sessions = signedIn.sessions;
    notices = FakeNotices();
    launched.clear();
    now = DateTime(2026, 3, 20);
  });

  tearDown(() => phone.dispose());

  HostPageAssets? assets;
  setUp(() => assets = null);

  /// Hub can show Files itself.
  void hostFiles() {
    WebViewPlatform.instance = HostWebViewPlatform();
    const host = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$host/host.html').readAsStringSync(),
      bridge: File('$host/host.js').readAsStringSync(),
    );
  }

  Future<void> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
    ValueListenable<StubeLanguage>? shown,
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery.withClampedTextScaling(
          minScaleFactor: textScale,
          maxScaleFactor: textScale,
          child: ValueListenableBuilder(
            valueListenable: shown ?? ValueNotifier(language),
            builder: (context, language, _) =>
                StubeLanguageScope(language: language, child: child!),
          ),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          discovery: () => DiscoveryAvailability(registry: registry),
          notifications: (
            _, {
            required isCurrent,
            required onAuthenticationFailure,
          }) => notices,
          now: () => now,
          loadHostPage: assets == null ? null : () async => assets!,
          openInBrowser: (url) async {
            launched.add(url);
            return true;
          },
          onSignInAgain: () {},
          onSignedOut: (_, _) {},
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
      what: 'the signed-in shell',
    );
    await leaveHome(tester);
  }

  Finder bell([String label = 'Notifications']) => find.byTooltip(label);

  Future<void> waitFor(WidgetTester tester, Finder finder) => settleOrFail(
    tester,
    done: () => finder.evaluate().isNotEmpty,
    what: '$finder',
  );

  Future<void> openList(WidgetTester tester, String label) async {
    await waitFor(tester, bell(label));
    await tester.tap(bell(label));
    await settle(tester);
  }

  Future<void> leaveAndReturn(WidgetTester tester) async {
    // A return within two seconds shares the last discovery read.
    await real(tester, () => Future<void>.delayed(const Duration(seconds: 3)));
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
    await settle(tester);
  }

  final search = find.byTooltip('Search household');

  /// The whole target that a finger can hit.
  Rect target(WidgetTester tester, Finder tooltip) => tester.getRect(
    find.ancestor(of: tooltip, matching: find.byType(IconButton)),
  );

  Future<void> show(WidgetTester tester, String app) async {
    await tester.tap(
      find.descendant(of: find.byType(NavigationBar), matching: find.text(app)),
    );
    await settle(tester);
  }

  for (final platform in [TargetPlatform.android, TargetPlatform.macOS]) {
    testWidgets(
      'every_app_has_the_search_beside_the_bell',
      variant: TargetPlatformVariant.only(platform),
      (tester) async {
        households.modules[homeId] = [
          navModule('files', 'Files', icon: 'folder'),
          navModule('photos', 'Photos', icon: 'photos'),
        ];
        await open(tester);
        await waitFor(tester, bell());
        // On a phone the one search of the Photos tab searches photos; the bell stays.
        await show(tester, 'Photos');
        await waitFor(tester, bell());
        expect(bell(), findsOneWidget);
        expect(search, findsNothing);
        for (final app in ['Files', 'Settings']) {
          await show(tester, app);
          await waitFor(tester, search);
          expect(
            target(tester, search).right,
            lessThanOrEqualTo(target(tester, bell()).left),
          );
          await tester.tap(search);
          await waitFor(tester, find.byType(HouseholdSearchPage));
          await settle(tester);
          await tester.pageBack();
          await settleOrFail(
            tester,
            done: () => find.byType(HouseholdSearchPage).evaluate().isEmpty,
            what: '$app again',
          );
          expect(search, findsOneWidget, reason: app);
        }
        await show(tester, 'Home');
        expect(search, findsNothing, reason: 'Home has a tile for it');
      },
    );
  }

  for (final scale in [1.0, 2.0]) {
    testWidgets('the_search_leaves_room_for_the_title_at_$scale', (
      tester,
    ) async {
      // The letters of the test font are twice as wide as real ones.
      await tester.runAsync(loadBundledFont);
      households.modules[homeId] = [
        navModule('files', 'Files', icon: 'folder'),
        navModule('photos', 'Photos', icon: 'photos'),
      ];
      await open(tester, size: const Size(320, 640), textScale: scale);
      await waitFor(tester, bell());
      // The apps have no title in this bar.
      const app = 'Settings';
      await show(tester, app);
      await waitFor(tester, search);
      for (final button in [search, bell()]) {
        final box = target(tester, button);
        expect(box.width, greaterThanOrEqualTo(48));
        expect(box.height, greaterThanOrEqualTo(48));
        expect(box.right, lessThanOrEqualTo(320));
      }
      final title = find.descendant(
        of: find.byType(AppBar),
        matching: find.text(app),
      );
      expect(title, findsOneWidget);
      expect(
        tester.getRect(title).right,
        lessThanOrEqualTo(target(tester, search).left),
      );
      expect(
        tester.renderObject<RenderParagraph>(title).didExceedMaxLines,
        isFalse,
      );
    });
  }

  testWidgets('no_search_when_nothing_can_be_searched', (tester) async {
    households.modules[homeId] = [navModule('notes', 'Notes')];
    await open(tester);
    await waitFor(tester, bell());
    expect(search, findsNothing);
  });

  testWidgets('the_bell_is_hidden_without_the_object', (tester) async {
    server.notifications = false;
    await open(tester);
    await settle(tester);
    expect(bell(), findsNothing);
    expect(notices.lists, isEmpty);
  });

  testWidgets('counts_at_start_and_on_return', (tester) async {
    notices
      ..items = [notice(1)]
      ..unread = 3;
    await open(tester);
    await waitFor(tester, bell('Notifications, 3 unread'));
    expect(notices.lists, [(cursor: null, limit: 1)]);
    notices.unread = 5;
    await leaveAndReturn(tester);
    await waitFor(tester, bell('Notifications, 5 unread'));
  });

  testWidgets('a_failed_read_keeps_the_count', (tester) async {
    notices.unread = 3;
    await open(tester);
    await waitFor(tester, bell('Notifications, 3 unread'));
    notices.failure = const StubeProblem(
      type: 'urn:stube:problem:unavailable',
      title: 'Unavailable',
      status: 503,
    );
    await leaveAndReturn(tester);
    expect(bell('Notifications, 3 unread'), findsOneWidget);
  });

  testWidgets('shows_99_plus_from_100', (tester) async {
    notices.unread = 100;
    await open(tester);
    await waitFor(tester, bell('Notifications, more than 99 unread'));
    expect(find.text('99+'), findsOneWidget);
  });

  testWidgets('opens_annoticeAlbum_and_marks_it_read', (tester) async {
    notices
      ..items = [notice(1)]
      ..unread = 1;
    await open(tester);
    await openList(tester, 'Notifications, 1 unread');
    await tester.tap(find.text('1 new photos'));
    await settle(
      tester,
      done: () => server.count('/api/photos/v1/albums/$albumUuid') > 0,
    );
    expect(notices.read, ['stube:core:notification:1']);
    expect(find.text('Notifications'), findsNothing);
    expect(server.count('/api/photos/v1/albums/$albumUuid'), greaterThan(0));
  });

  for (final (language, bell, gone, empty) in [
    (
      StubeLanguage.english,
      'Notifications, 1 unread',
      'This is no longer available.',
      'No notifications',
    ),
    (
      StubeLanguage.german,
      'Mitteilungen, 1 ungelesen',
      'Das ist nicht mehr verfügbar.',
      'Keine Mitteilungen',
    ),
  ]) {
    testWidgets('a_notice_that_is_gone_removes_its_row_in_${language.name}', (
      tester,
    ) async {
      households.objects[homeId] = {};
      notices
        ..items = [notice(1)]
        ..unread = 1;
      await open(tester, language: language);
      await openList(tester, bell);
      notices
        ..items = []
        ..unread = 0;
      await tester.tap(find.text('1 new photos'));
      await waitFor(tester, find.text(gone));
      expect(find.text('1 new photos'), findsNothing);
      expect(find.text(empty), findsOneWidget);
    });
  }

  testWidgets('a_notice_that_cannot_be_opened_stays', (tester) async {
    households.resolveStatus = 503;
    notices
      ..items = [notice(1)]
      ..unread = 1;
    await open(tester);
    await openList(tester, 'Notifications, 1 unread');
    await tester.tap(find.text('1 new photos'));
    await waitFor(tester, find.text("Couldn't open that. Try again."));
    expect(find.text('1 new photos'), findsOneWidget);
    expect(notices.read, isEmpty);
  });

  testWidgets('reads_again_when_a_page_closes_at_most_once_a_minute', (
    tester,
  ) async {
    notices.unread = 1;
    await open(tester);
    await waitFor(tester, bell('Notifications, 1 unread'));
    final navigator = Navigator.of(tester.element(find.byType(StubeScaffold)));
    Future<void> visitAPage() async {
      unawaited(
        navigator.push(
          MaterialPageRoute<void>(builder: (_) => const Scaffold()),
        ),
      );
      await settle(tester);
      navigator.pop();
      await settle(tester);
    }

    await visitAPage();
    expect(notices.lists, hasLength(1));
    now = now.add(const Duration(minutes: 1));
    notices.unread = 0;
    await visitAPage();
    expect(notices.lists, hasLength(2));
    expect(bell(), findsOneWidget);
  });

  testWidgets('a_notice_names_whose_whole_space_was_shared', (tester) async {
    notices
      ..items = [
        for (final (n, owner) in [(1, 'Robin'), (2, null)])
          Notice(
            id: 'stube:core:notification:$n',
            title: 'Ein Ordner wurde mit dir geteilt',
            createdAt: DateTime(2026, 3, n),
            subject: (id: 'stube:files:folder:$n', title: 'not read'),
            space: (owner: owner),
          ),
      ]
      ..unread = 2;
    await open(tester, language: StubeLanguage.german);
    await waitFor(tester, find.byTooltip('Mitteilungen, 2 ungelesen'));
    await tester.tap(find.byTooltip('Mitteilungen, 2 ungelesen'));
    await settle(tester);
    expect(find.text('Dateien von Robin'), findsOneWidget);
    expect(find.text('Geteilte Dateien'), findsOneWidget);
    expect(find.text('not read'), findsNothing);
  });

  testWidgets('a_folder_opens_in_files', (tester) async {
    const folder = 'stube:files:folder:$albumUuid';
    households.objects[homeId]![folder] = objectSummary(
      folder,
      type: 'files/folder',
      deepLink: '/files/folder/$folder',
    );
    hostFiles();
    notices
      ..items = [notice(1, subject: folder)]
      ..unread = 1;
    await open(tester);
    int tab() =>
        tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex;
    // Start from Settings, so only opening can select Files, the first app.
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Settings'),
      ),
    );
    await settle(tester);
    expect(tab(), 3);
    await openList(tester, 'Notifications, 1 unread');
    await tester.tap(find.text('1 new photos'));
    await settle(
      tester,
      done: () => find.text('Notifications').evaluate().isEmpty && tab() == 1,
    );
    expect(tab(), 1);
    expect(notices.read, ['stube:core:notification:1']);
    // Hub resolves it, and Files' own link check resolves it again.
    expect(households.resolves.length, 2);
  });

  testWidgets('a_server_that_stops_offering_the_list_loses_the_bell', (
    tester,
  ) async {
    notices.unread = 1;
    await open(tester);
    await waitFor(tester, bell('Notifications, 1 unread'));
    server.notifications = false;
    await leaveAndReturn(tester);
    expect(find.byTooltip('Notifications, 1 unread'), findsNothing);
    expect(bell(), findsNothing);
  });

  testWidgets('another_language_reads_the_open_list_again', (tester) async {
    final shown = ValueNotifier(StubeLanguage.english);
    addTearDown(shown.dispose);
    await open(tester, shown: shown);
    await openList(tester, 'Notifications');
    final before = notices.lists.length;

    shown.value = StubeLanguage.german;
    await settle(tester);

    expect(notices.lists.skip(before), [(cursor: null, limit: null)]);
  });

  test('another_language_during_a_later_page_starts_over', () async {
    Notice seen(String id) =>
        Notice(id: id, title: id, createdAt: DateTime(2026, 3), read: true);
    final source = FakeNotices()
      ..items = [seen('a')]
      ..next = [seen('b')];
    final controller = NotificationsController(source);
    addTearDown(controller.dispose);
    await controller.load();
    final gate = source.listGate = Completer<void>();
    final more = controller.loadMore();

    await controller.reload();
    gate.complete();
    await more;

    expect(source.lists.map((read) => read.cursor), [null, 'more', null]);
    expect(controller.items!.map((item) => item.id), ['a']);
  });

  testWidgets('a_household_switch_forgets_the_notices', (tester) async {
    notices
      ..items = [notice(1)]
      ..unread = 1;
    await open(tester);
    await openList(tester, 'Notifications, 1 unread');
    await tester.pageBack();
    await tester.pumpAndSettle();
    notices
      ..items = []
      ..unread = 0;
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Settings'),
      ),
    );
    await settle(tester);
    await tester.tap(find.text('Household'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
    );
    await settleOrFail(
      tester,
      done: () => bell().evaluate().isNotEmpty,
      what: 'the other household\'s bell',
    );
    await openList(tester, 'Notifications');
    expect(find.text('1 new photos'), findsNothing);
    expect(find.text('No notifications'), findsOneWidget);
  });

  testWidgets('a_failed_household_switch_keeps_the_bell', (tester) async {
    households.exchangeRefusal = (
      status: 503,
      error: 'temporarily_unavailable',
    );
    notices.unread = 1;
    await open(tester);
    await waitFor(tester, bell('Notifications, 1 unread'));
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Settings'),
      ),
    );
    await settle(tester);
    await tester.tap(find.text('Household'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
    );
    await settle(tester, done: () => households.exchanges.isNotEmpty);
    await settle(tester);
    expect(households.exchanges, [cabinId]);
    expect(bell('Notifications, 1 unread'), findsOneWidget);
  });

  testWidgets('the_browser_keeps_the_whole_link', (tester) async {
    const event = 'stube:calendar:event:$albumUuid';
    households.objects[homeId]![event] = objectSummary(
      event,
      type: 'calendar/event',
      deepLink: '/calendar/event/$event?at=2026-03-01#notes',
    );
    notices
      ..items = [notice(1, subject: event)]
      ..unread = 1;
    await open(tester);
    await openList(tester, 'Notifications, 1 unread');
    await tester.tap(find.text('1 new photos'));
    await settle(tester, done: () => launched.isNotEmpty);
    expect(launched.single.path, endsWith('/$event'));
    expect(launched.single.query, 'at=2026-03-01');
    expect(launched.single.fragment, 'notes');
    expect(launched.single.path, startsWith('/app/calendar/event/'));
    expect(launched.single.host, 'home.example.org');
  });

  testWidgets('the_search_is_in_german', (tester) async {
    hostFiles();
    households.modules[homeId] = [
      navModule('photos', 'Photos', icon: 'photos', german: 'Fotos'),
      navModule('files', 'Files', icon: 'folder', german: 'Dateien'),
    ];
    Map<String, Object?> hit(String type, String id, String title) => {
      'id': id,
      'title': title,
      'type': type,
      'mime': null,
      'deep_link': '/$type',
      'icon': 'file',
      'score': 1.0,
      'snippet': '',
      'updated_at': '2026-01-01T00:00:00Z',
    };
    server.tripHits = [
      hit('photos/album', noticeAlbum, 'Hillside'),
      hit(
        'files/file',
        'stube:files:file:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5',
        'Garten.md',
      ),
      hit('recipes/recipe', 'stube:recipes:recipe:1', 'Kuchen'),
    ];
    await open(tester, language: StubeLanguage.german);
    final search = find.byTooltip('Im Haushalt suchen');
    await waitFor(tester, search);
    await tester.tap(search);
    await waitFor(tester, find.byType(HouseholdSearchPage));
    await settle(tester);

    Future<List<String?>> found(String words) async {
      await tester.enterText(find.byType(TextField), words);
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await settle(tester);
      return [
        for (final text in tester.widgetList<Text>(
          find.descendant(
            of: find.byType(HouseholdSearchPage),
            matching: find.byType(Text),
          ),
        ))
          text.data,
      ];
    }

    expect(
      await found('garten'),
      unorderedEquals([
        'Im Haushalt suchen',
        'Suchbegriffe',
        'Hillside',
        'Fotos · Album',
        'Garten.md',
        'Dateien · Notiz',
        'Einige Ergebnisse lassen sich nicht in Hub öffnen.',
      ]),
    );
    expect(find.byTooltip('Suchen'), findsOneWidget);

    server.tripHits = [];
    expect(await found('nichts'), contains('Keine Treffer'));

    server.searchFailure = 500;
    expect(
      await found('noch etwas'),
      containsAll([
        'Der Haushalt konnte nicht durchsucht werden',
        'Noch einmal versuchen',
      ]),
    );
  });
}

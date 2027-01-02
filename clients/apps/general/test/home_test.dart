import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/home/home_page.dart';
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart' show HostPageAssets;
import 'package:stube_ui/stube_ui.dart';
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/webview_platform.dart';

/// A 1x1 transparent PNG, a picture the card can draw.
final onePixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

void main() {
  late Phone phone;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late IncomingLinks links;
  var now = DateTime(2026, 3, 20, 9);
  HostPageAssets? assets;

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
    assets = null;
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
    StubeLanguage language = StubeLanguage.english,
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
          child: StubeLanguageScope(language: language, child: child!),
        ),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: WebSessionCleanup(FakeCookieStore()),
          nativeModules: hubNativeModules,
          incomingLinks: links,
          now: () => now,
          loadHostPage: assets == null ? null : () async => assets!,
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

  const file = 'stube:files:file:0190a000-0000-7000-8000-000000000001';

  /// Hub can show Files itself, which is when it lists recently changed files.
  void hostFiles() {
    WebViewPlatform.instance = HostWebViewPlatform();
    const host = '../../packages/stube_module/assets/host';
    assets = HostPageAssets(
      template: File('$host/host.html').readAsStringSync(),
      bridge: File('$host/host.js').readAsStringSync(),
    );
  }

  Map<String, Object> hit(
    String id,
    String title, {
    required DateTime changed,
    String subtitle = 'Home \u203a Contracts',
    bool ownSpace = false,
    Map<String, Object>? sharedSpace,
  }) => {
    'id': id,
    'type': 'files/file',
    'title': title,
    'subtitle': subtitle,
    if (ownSpace) 'in_own_space': true,
    'shared_space': ?sharedSpace,
    'icon': 'file-text',
    'updated_at': changed.toUtc().toIso8601String(),
    'deep_link': '/files/file/$id',
    'snippet': '',
    'score': 0.0,
  };

  Future<void> waitFor(WidgetTester tester, Finder finder) => settleOrFail(
    tester,
    done: () => finder.evaluate().isNotEmpty,
    what: '$finder',
  );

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
    await settle(tester);
  }

  String itemId(int i) =>
      '${photosAsset.substring(0, photosAsset.length - 3)}${'$i'.padLeft(3, '0')}';

  /// Seven new photos from Sam in an album shared with the person.
  void newPhotos({int fresh = 7, List<bool>? listed}) {
    server
      ..preview = onePixel
      ..newShared = [
        for (final (id, title, news, changed) in [
          // More new ones than in Summer, so that the newest wins and not the fullest.
          (winterAlbumUuid, 'Winter', 12, DateTime(2026, 3, 1)),
          (albumUuid, 'Summer', fresh, DateTime(2026, 3, 20, 7)),
        ])
          {
            'id': 'stube:photos:album:$id',
            'owner': 'stube:identity:account:sam',
            'role': 'viewer',
            'title': title,
            'description': '',
            'count': 30,
            'shared': true,
            'new_count': news,
            'never_opened': false,
            'updated_at': changed.toUtc().toIso8601String(),
          },
      ]
      ..newItems = [
        for (final (i, isNew)
            in (listed ?? [for (var n = 0; n < 8; n++) n < 7]).indexed)
          {
            'id': itemId(i),
            'archived': false,
            'favourite': false,
            'has_motion': false,
            'kind': 'photo',
            'taken_local': '2026-03-19T10:00:00',
            'thumb_v': 'v1',
            'new': isNew,
            'added_by': 'stube:identity:account:sam',
          },
      ];
    households.roster.add(
      rosterMember('stube:identity:account:sam', 'sam', 'Sam Reed', 'member'),
    );
  }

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

  testWidgets('without_files_there_is_no_notes', (tester) async {
    final files = navModule('files', 'Files', icon: 'folder');
    (files['surface']! as Map<String, Object?>)['apps'] = [notesApp];
    final photos = navModule('photos', 'Photos', icon: 'photos');
    households.modules[homeId] = [files, photos];
    await open(tester);
    expect(tile('notes'), findsOneWidget);

    files['enabled'] = false;
    await resume(tester);
    await settleOrFail(
      tester,
      done: () => tile('files').evaluate().isEmpty,
      what: 'Home without Files',
    );
    expect(tile('notes'), findsNothing);
    expect(tile('photos'), findsOneWidget);
  });

  testWidgets('an_older_server_shows_no_notes', (tester) async {
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    await open(tester);
    expect(tile('files'), findsOneWidget);
    expect(tile('notes'), findsNothing);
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

  testWidgets('the_bar_of_home_has_the_colour_of_every_bar', (tester) async {
    await open(tester);
    final bar = tester.widget<Material>(
      find
          .ancestor(
            of: find.descendant(
              of: find.byType(HomePage),
              matching: find
                  .byWidgetPredicate(
                    (w) => w is StubeIcon && w.name == 'household',
                  )
                  .first,
            ),
            matching: find.byType(Material),
          )
          .first,
    );
    expect(bar.color, StubeTheme.light().colorScheme.surface);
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
      newPhotos();
      hostFiles();
      server.tripHits = [
        hit(file, 'A long name for a lease agreement.pdf', changed: now),
      ];
      await open(
        tester,
        size: size,
        textScale: scale,
        theme: dark ? StubeTheme.dark() : null,
      );
      await settle(tester);
      expect(tester.takeException(), isNull);
      await waitFor(tester, find.text('Pick up where you left off'));
      await waitFor(tester, find.text('New photos from Sam Reed'));
      await tester.ensureVisible(tile('search'));
      await tester.pump();
      expect(tile('search').hitTestable(), findsOneWidget);
      await tester.scrollUntilVisible(
        find.textContaining('lease agreement'),
        100,
        scrollable: find.byType(Scrollable).first,
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('no_two_known_apps_share_a_tile_colour', (tester) async {
    // Settings and Admin may share one; only Admin is ever a tile.
    const known = [
      'files',
      'photos',
      'music',
      'tasks',
      'calendar',
      'contacts',
      'notes',
      'admin',
    ];
    households.modules[homeId] = [for (final id in known) navModule(id, id)];
    await open(tester, size: const Size(834, 1194));
    await settle(tester);
    final fills = {
      for (final id in [...known, 'search'])
        id:
            (tester
                        .widget<Container>(
                          find.descendant(
                            of: tile(id),
                            matching: find.byType(Container),
                          ),
                        )
                        .decoration!
                    as BoxDecoration)
                .color!,
    };
    expect(fills.values.toSet(), hasLength(fills.length), reason: '$fills');
    final colors = StubeTheme.light().extension<StubeTokens>()!.colors;
    expect(fills['calendar'], Color(colors.appCalendar));
    expect(fills['contacts'], Color(colors.appContacts));
    expect(fills['notes'], Color(colors.appNotes));
  });

  testWidgets('an_app_nobody_knows_keeps_the_spare_colour_of_the_web', (
    tester,
  ) async {
    households.modules[homeId] = [
      navModule('photos', 'Photos', icon: 'photos'),
      navModule('recipes', 'Recipes'),
    ];
    await open(tester);
    await settle(tester);
    final box = tester.widget<Container>(
      find.descendant(of: tile('recipes'), matching: find.byType(Container)),
    );
    // What web/shell/src/apps/colour.ts picks for this name.
    expect(
      (box.decoration! as BoxDecoration).color,
      Color(StubeTheme.light().extension<StubeTokens>()!.colors.appMusic),
    );
  });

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

  testWidgets('recent_files_name_the_own_space_in_german', (tester) async {
    hostFiles();
    server.tripHits = [
      for (final (n, subtitle, ownSpace) in [
        (1, 'Home', true),
        (2, 'Home \u203a Vertr\u00e4ge', true),
        // A shared space with that name, or the space of another member.
        (3, 'Home', false),
      ])
        hit(
          '${file.substring(0, file.length - 1)}$n',
          'Brief $n.pdf',
          changed: now.subtract(Duration(hours: n)),
          subtitle: subtitle,
          ownSpace: ownSpace,
        ),
    ];
    await open(tester, language: StubeLanguage.german);
    await waitFor(tester, find.text('Mach weiter, wo du warst'));
    for (final line in [
      'Ge\u00e4ndert \u00b7 vor 1 Std. \u00b7 Eigene Dateien',
      'Ge\u00e4ndert \u00b7 vor 2 Std. \u00b7 Vertr\u00e4ge',
      'Ge\u00e4ndert \u00b7 vor 3 Std. \u00b7 Home',
    ]) {
      expect(find.text(line), findsOneWidget, reason: line);
    }
  });

  for (final (language, named, unnamed) in [
    (StubeLanguage.english, "Robin \u203a K/S's files", 'Shared files'),
    (StubeLanguage.german, 'Dateien von Robin \u203a K/S', 'Geteilte Dateien'),
  ]) {
    testWidgets('recent_files_say_whose_space_it_is_${language.name}', (
      tester,
    ) async {
      hostFiles();
      const owner = {'owner_name': 'Robin \u203a K/S'};
      server.tripHits = [
        for (final (n, space) in [
          (1, {...owner, 'folders': <String>[]}),
          (2, {'folders': <String>[]}),
          (
            3,
            {
              ...owner,
              'folders': ['Plans', 'K: 1 \u203a 2'],
            },
          ),
        ])
          hit(
            '${file.substring(0, file.length - 1)}$n',
            'Brief $n.pdf',
            changed: now.subtract(Duration(hours: n)),
            subtitle: 'not read',
            sharedSpace: space,
          ),
      ];
      await open(tester, language: language);
      await waitFor(tester, find.text('Brief 1.pdf'));
      for (final place in [named, unnamed, 'K: 1 \u203a 2']) {
        expect(
          find.textContaining(RegExp('\u00b7 ${RegExp.escape(place)}\$')),
          findsOneWidget,
          reason: place,
        );
      }
    });
  }

  testWidgets('recent_files_open_their_file', (tester) async {
    hostFiles();
    households.objects[homeId] = {
      file: objectSummary(file, deepLink: '/files/file/$file'),
    };
    server.tripHits = [
      hit(file, 'Lease.pdf', changed: now.subtract(const Duration(hours: 2))),
      hit(
        '${file.substring(0, file.length - 1)}2',
        'Tomorrow.txt',
        changed: DateTime(2026, 3, 22, 9),
        subtitle: 'Home',
      ),
    ];
    await open(tester);
    await waitFor(tester, find.text('Pick up where you left off'));
    expect(
      find.text('Changed \u00b7 2 h ago \u00b7 Contracts'),
      findsOneWidget,
    );
    expect(
      find.text('Changed \u00b7 Sun, Mar 22 \u00b7 Home'),
      findsOneWidget,
      reason: 'a wrong clock shows the date, not a time to come',
    );
    expect(
      tester.getTopLeft(find.text('Lease.pdf')).dy,
      lessThan(tester.getTopLeft(find.text('Tomorrow.txt')).dy),
      reason: "the server's order",
    );
    final asked = server.browses.single;
    expect(asked.queryParameters['type'], 'files/file');
    expect(asked.queryParameters.containsKey('query'), isFalse);
    expect(asked.queryParametersAll['facet.origin'], ['managed']);
    expect(asked.queryParametersAll['facet.media'], ['application', 'text']);
    expect(asked.queryParameters['limit'], '4');
    await tester.tap(find.text('Lease.pdf'));
    await settle(
      tester,
      done: () =>
          tester
              .widget<NavigationBar>(find.byType(NavigationBar))
              .selectedIndex ==
          1,
    );
    expect(
      tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
      1,
    );
  });

  testWidgets('an_unreadable_list_hides_the_part', (tester) async {
    hostFiles();
    server.denySearch = true;
    await open(tester);
    await settle(tester, done: () => server.browses.isNotEmpty);
    await settle(tester);
    expect(find.text('Pick up where you left off'), findsNothing);
    expect(find.textContaining('Good morning'), findsOneWidget);
    expect(tile('files'), findsOneWidget);
  });

  testWidgets('a_household_switch_drops_late_files', (tester) async {
    hostFiles();
    server.tripHits = [hit(file, 'Lease.pdf', changed: now)];
    final held = server.holdSearch = Completer<void>();
    await open(tester);
    await waitFor(tester, find.byTooltip('Switch household'));
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    server.tripHits = [];
    await tester.tap(find.text('Cabin').last);
    await waitFor(tester, find.text('Switched to Cabin'));
    await settle(tester, done: () => server.browses.length > 1);
    held.complete();
    await settle(tester);
    expect(find.text('Lease.pdf'), findsNothing);
  });

  testWidgets('a_return_reads_the_files_once_even_without_the_app_list', (
    tester,
  ) async {
    hostFiles();
    server.tripHits = [hit(file, 'Lease.pdf', changed: now)];
    await open(tester);
    await waitFor(tester, find.text('Lease.pdf'));
    await resume(tester);
    await settle(tester);
    expect(server.browses, hasLength(2), reason: 'one read per return');
    // The file is no longer shared, and the app list cannot be read.
    server.tripHits = [];
    households.modulesStatus = 503;
    await resume(tester);
    await settle(tester, done: () => find.text('Lease.pdf').evaluate().isEmpty);
    expect(find.text('Lease.pdf'), findsNothing);
    expect(server.browses, hasLength(3));
  });

  testWidgets('a_failed_household_switch_drops_the_file_being_opened', (
    tester,
  ) async {
    hostFiles();
    households.objects[homeId] = {
      file: objectSummary(file, deepLink: '/files/file/$file'),
    };
    server.tripHits = [hit(file, 'Lease.pdf', changed: now)];
    await open(tester);
    await waitFor(tester, find.text('Lease.pdf'));
    await waitFor(tester, find.byTooltip('Switch household'));
    households.exchangeRefusal = (status: 500, error: 'server_error');
    final manifests = server.count('/api/v1/ui/manifest');
    final held = server.holdNextManifest = Completer<void>();
    await tester.tap(find.text('Lease.pdf'));
    await settle(
      tester,
      done: () => server.count('/api/v1/ui/manifest') > manifests,
    );
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    await tester.tap(find.text('Cabin').last);
    await waitFor(tester, find.textContaining("Couldn't switch"));
    held.complete();
    await settle(tester);
    await settle(tester);
    expect(
      tester.widget<NavigationBar>(find.byType(NavigationBar)).selectedIndex,
      0,
      reason: 'the person stays on Home',
    );
    // The household is still the same one, so its files are listed again.
    expect(find.text('Lease.pdf'), findsOneWidget);
  });

  testWidgets('choosing_another_tab_drops_the_file_being_opened', (
    tester,
  ) async {
    hostFiles();
    households.objects[homeId] = {
      file: objectSummary(file, deepLink: '/files/file/$file'),
    };
    server.tripHits = [hit(file, 'Lease.pdf', changed: now)];
    await open(tester);
    await waitFor(tester, find.text('Lease.pdf'));
    final manifests = server.count('/api/v1/ui/manifest');
    final held = server.holdNextManifest = Completer<void>();
    await tester.tap(find.text('Lease.pdf'));
    await settle(
      tester,
      done: () => server.count('/api/v1/ui/manifest') > manifests,
    );
    final bar = find.byType(NavigationBar);
    await tester.tap(find.descendant(of: bar, matching: find.text('Notes')));
    await settle(tester);
    held.complete();
    await settle(tester);
    await settle(tester);
    final shown = tester.widget<NavigationBar>(bar);
    expect(
      (shown.destinations[shown.selectedIndex] as NavigationDestination).label,
      'Notes',
    );
    expect(find.byType(SnackBar), findsNothing);
  });

  testWidgets('the_greeting_is_right_after_hours_away', (tester) async {
    await open(tester);
    expect(find.textContaining('Good morning'), findsOneWidget);
    now = DateTime(2026, 3, 21, 19);
    server.manifestStatus = 503;
    households.modulesStatus = 503;
    await resume(tester);
    expect(find.textContaining('Good evening'), findsOneWidget);
    expect(find.text('Saturday, March 21, 2026'), findsOneWidget);
  });

  testWidgets('home_and_the_navigation_are_in_german', (tester) async {
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder', german: 'Dateien'),
      navModule('photos', 'Photos', icon: 'photos', german: 'Fotos'),
      navModule('recipes', 'Recipes'),
    ];
    newPhotos();
    hostFiles();
    server.tripHits = [
      hit(
        file,
        'Mietvertrag.pdf',
        changed: now.subtract(const Duration(hours: 2)),
        subtitle: 'Zuhause',
      ),
    ];
    await open(tester, language: StubeLanguage.german);
    await waitFor(tester, find.text('Mach weiter, wo du warst'));
    await waitFor(tester, find.text('Neue Fotos von Sam Reed'));

    List<String?> said() => [
      for (final text in tester.widgetList<Text>(find.byType(Text))) text.data,
    ];
    expect(
      said(),
      unorderedEquals([
        'Flat',
        startsWith('Guten Morgen'),
        'Freitag, 20. März 2026',
        'Dateien',
        'Fotos',
        'Recipes',
        'Suche',
        'Neue Fotos von Sam Reed',
        '+2',
        '7 neu in Summer · vor 2 Std.',
        'Album öffnen',
        'Mach weiter, wo du warst',
        'Mietvertrag.pdf',
        startsWith('Geändert · vor 2 Std.'),
        'Start',
        'Dateien',
        // The badge with the new photos.
        '2',
        'Fotos',
        'Mehr',
      ]),
    );
    expect(find.byTooltip('Konto und Einstellungen'), findsOneWidget);

    await tester.tap(find.text('Mehr'));
    await tester.pumpAndSettle();
    expect(find.text('Alle Apps'), findsOneWidget);
    await tester.tap(find.widgetWithText(ListTile, 'Einstellungen'));
    await settle(tester);
    expect(find.widgetWithText(AppBar, 'Einstellungen'), findsOneWidget);
    expect(find.byTooltip('Im Haushalt suchen'), findsOneWidget);
  });

  testWidgets('the_bell_counts_in_german', (tester) async {
    final unread = ValueNotifier(0);
    addTearDown(unread.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.german,
          child: Scaffold(
            body: NotificationsBell(
              unread: unread,
              onPressed: () {},
              onShownAgain: () {},
            ),
          ),
        ),
      ),
    );
    for (final (count, said) in [
      (0, 'Mitteilungen'),
      (3, 'Mitteilungen, 3 ungelesen'),
      (100, 'Mitteilungen, mehr als 99 ungelesen'),
    ]) {
      unread.value = count;
      await tester.pump();
      expect(find.byTooltip(said), findsOneWidget);
    }
  });

  testWidgets('home_fits_a_small_screen_with_large_german_text', (
    tester,
  ) async {
    newPhotos();
    await open(
      tester,
      size: const Size(320, 640),
      textScale: 2,
      language: StubeLanguage.germanFormal,
    );
    await waitFor(tester, find.text('Neue Fotos von Sam Reed'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the_newest_album_with_new_photos_is_shown', (tester) async {
    newPhotos();
    await open(tester);
    await waitFor(tester, find.text('New photos from Sam Reed'));
    expect(find.text('7 new in Summer \u00b7 2 h ago'), findsOneWidget);
    expect(find.textContaining('Winter'), findsNothing);
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('home-new-photos')),
        matching: find.byType(Image),
      ),
      findsNWidgets(5),
    );
    expect(find.text('+2'), findsOneWidget);
    await tester.ensureVisible(find.text('Open album'));
    await tester.pump();
    await tester.tap(find.text('Open album'));
    await settle(
      tester,
      done: () => server.count('/api/photos/v1/albums/$albumUuid') > 0,
    );
    expect(server.count('/api/photos/v1/albums/$albumUuid'), greaterThan(0));
  });

  testWidgets('no_new_photos_no_card', (tester) async {
    newPhotos(fresh: 0);
    server.newShared!.removeAt(0);
    await open(tester);
    await settle(tester, done: () => server.countReads > 1);
    await settle(tester);
    expect(find.byKey(const ValueKey('home-new-photos')), findsNothing);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 0);
  });

  // Made anew each time: a finder kept across tests holds on to elements that are gone.
  Finder card() => find.byKey(const ValueKey('home-new-photos'));
  Finder drawn() => find.descendant(of: card(), matching: find.byType(Image));

  Future<void> openCard(WidgetTester tester) async {
    await open(tester);
    await waitFor(tester, card());
    await settle(tester);
  }

  testWidgets('new_photos_past_the_first_page_are_found', (tester) async {
    newPhotos(fresh: 2, listed: [false, false, false, false, true, true]);
    server.newPageSize = 3;
    await openCard(tester);
    expect(drawn(), findsNWidgets(2));
    expect(server.newReads, 2);
    expect(find.text('New photos from Sam Reed'), findsOneWidget);
  });

  for (final (name, cursor, reads) in <(String, String? Function(int), int)>[
    ('a repeated cursor', (_) => '0', 2),
    ('ten pages', (read) => '0' * (read + 1), 10),
  ]) {
    testWidgets('the_search_for_new_photos_stops_at $name', (tester) async {
      newPhotos(listed: [false, false]);
      server.newCursor = cursor;
      await open(tester);
      await settle(tester, done: () => server.newReads >= reads);
      await settle(tester);
      expect(server.newReads, reads);
      expect(card(), findsNothing);
    });
  }

  testWidgets('a_name_is_given_only_when_all_new_photos_were_read', (
    tester,
  ) async {
    newPhotos(fresh: 150, listed: List.filled(150, true));
    await openCard(tester);
    expect(find.text('New photos'), findsOneWidget);
    expect(find.textContaining('Sam'), findsNothing);
    expect(find.text('+145'), findsOneWidget);
    expect(server.newReads, 1);
  });

  for (var count = 1; count <= 5; count++) {
    testWidgets('new_photos_fill_the_card ($count)', (tester) async {
      newPhotos(fresh: count, listed: List.filled(count, true));
      await openCard(tester);
      expect(drawn(), findsNWidgets(count));
      final box = tester.getRect(
        find.descendant(of: card(), matching: find.byType(AspectRatio)),
      );
      final rects = [
        for (var i = 0; i < count; i++) tester.getRect(drawn().at(i)),
      ];
      final area = rects.fold(0.0, (sum, r) => sum + r.width * r.height);
      // Only the thin gaps between the pictures stay empty.
      expect(area / (box.width * box.height), greaterThan(0.95));
      for (final r in rects) {
        expect(box.expandToInclude(r), box);
      }
    });
  }

  testWidgets('one_picture_with_more_new_ones_says_how_many', (tester) async {
    newPhotos();
    server.unreadable = {for (var i = 1; i < 8; i++) itemId(i).split(':').last};
    await openCard(tester);
    expect(drawn(), findsOneWidget);
    expect(find.text('+6'), findsOneWidget);
  });

  testWidgets('a_picture_that_cannot_be_decoded_leaves_no_error', (
    tester,
  ) async {
    newPhotos(fresh: 1, listed: [true]);
    server.preview = utf8.encode('not a picture');
    await openCard(tester);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await settle(tester);
    expect(tester.takeException(), isNull);
    expect(find.byType(ErrorWidget), findsNothing);
  });

  testWidgets('a_late_count_does_not_bring_photos_back_once_turned_off', (
    tester,
  ) async {
    newPhotos();
    final held = server.holdCount = Completer<void>();
    await open(tester);
    await settle(tester, done: () => server.countReads > 0);
    households.modules[homeId] = [navModule('files', 'Files', icon: 'folder')];
    await resume(tester);
    await settle(tester, done: () => tile('photos').evaluate().isEmpty);
    held.complete();
    await settle(tester);
    await settle(tester);
    expect(find.byKey(const ValueKey('home-new-photos')), findsNothing);
  });

  testWidgets('a_return_drops_photos_that_cannot_be_confirmed', (tester) async {
    newPhotos();
    await open(tester);
    await waitFor(tester, find.byKey(const Key('home-new-photos')));
    final reads = server.countReads;
    // The album is no longer shared, or the list cannot be read.
    server.countFails = true;
    await resume(tester);
    await settle(
      tester,
      done: () => find.byKey(const Key('home-new-photos')).evaluate().isEmpty,
    );
    expect(find.byKey(const Key('home-new-photos')), findsNothing);
    expect(server.countReads, reads + 1, reason: 'one read per return');
  });

  testWidgets('a_failed_household_switch_brings_the_photos_back', (
    tester,
  ) async {
    newPhotos();
    await open(tester);
    await waitFor(tester, find.byKey(const Key('home-new-photos')));
    households.exchangeRefusal = (status: 500, error: 'server_error');
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    await tester.tap(find.text('Cabin').last);
    await waitFor(tester, find.textContaining("Couldn't switch"));
    await waitFor(tester, find.byKey(const Key('home-new-photos')));
    expect(find.byKey(const Key('home-new-photos')), findsOneWidget);
  });

  testWidgets('a_household_switch_drops_late_photos', (tester) async {
    newPhotos();
    final held = server.holdNewItems = Completer<void>();
    await open(tester);
    await waitFor(tester, find.byTooltip('Switch household'));
    await tester.tap(find.byTooltip('Switch household'));
    await settle(tester);
    server.newShared = [];
    await tester.tap(find.text('Cabin').last);
    await waitFor(tester, find.text('Switched to Cabin'));
    held.complete();
    await settle(tester);
    expect(find.byKey(const ValueKey('home-new-photos')), findsNothing);
  });
}

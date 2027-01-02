import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show SemanticsAction, Tristate;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/incoming_links.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_module_mount.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/modules_index.dart';
import 'package:general/shared_link.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart'
    show HostPageAssets, bridgeChannelName;
import 'package:stube_module/platform_save_dialog.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart'
    show VideoPlayerPlatform;
import 'package:webview_flutter/webview_flutter.dart' show WebViewPlatform;

import 'support/album_list_line.dart';
import 'support/album_menu.dart';
import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/video_platform.dart';
import 'support/webview_platform.dart';

/// The person's path into the Photos destination, from the real shell over a fake server: the
/// manifest, the session, the library routes and the Photos views are the real code.
void main() {
  late Phone phone;
  late ServerRegistry registry;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late WebSessionCleanup cleanup;
  late List<Uri> launched;
  final offers = <Uri?>[];
  final signedOut = <String?>[];
  var signInAgain = 0;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule(
        'photos',
        'Photos',
        icon: 'photos',
        routes: ['/photos/asset/{id}', '/photos/albums', '/photos/album/{id}'],
      ),
    ];
    households.modules[cabinId] = [
      navModule('photos', 'Photos', icon: 'photos'),
      navModule('notes', 'Notes', icon: 'file-text'),
    ];
    server = NativeServer(households);
    cleanup = WebSessionCleanup(FakeCookieStore());
    final signedIn = await signInTo(
      phone,
      server,
      hooks: cleanup.hooks,
      signOutLockTimeout: const Duration(milliseconds: 150),
      moreScopes: const ['calendar:read', 'photos:read'],
    );
    registry = ServerRegistry.release(
      httpClient: server,
      storage: FileServerStorage(File('${phone.root.path}/servers.json')),
    );
    await registry.load();
    session = signedIn.session;
    sessions = signedIn.sessions;
    launched = [];
    signedOut.clear();
    signInAgain = 0;
  });

  tearDown(() => phone.dispose());

  HostPageAssets? assets;
  Future<void> open(
    WidgetTester tester, {
    SharedLinkInbox? inbox,
    IncomingLinks? links,
    Map<String, NativeModuleFactory> nativeModules = hubNativeModules,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: ModuleShell(
          session: session,
          sessions: sessions,
          httpClient: server,
          webSession: cleanup,
          nativeModules: nativeModules,
          sharedLinks: inbox,
          incomingLinks: links,
          loadHostPage: assets == null ? null : () async => assets!,
          offerPage: (page) async => offers.add(page),
          openInBrowser: (url) async {
            launched.add(url);
            return true;
          },
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, notice) => signedOut.add(notice),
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

  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Lets the viewer slide in or out over the album.
  Future<void> turnPage(WidgetTester tester) async {
    await idle(tester);
    await tester.pump(const Duration(seconds: 1));
    await idle(tester);
  }

  Finder inBar(String label) => find.descendant(
    of: find.byType(NavigationBar),
    matching: find.text(label),
  );

  Future<void> openPhotos(WidgetTester tester, {bool Function()? done}) async {
    await tester.tap(inBar('Photos'));
    await settle(
      tester,
      done: done ?? () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );
    await idle(tester);
  }

  /// The count on the Photos tab of the bar or the rail, if any.
  Finder tabCount(String count) =>
      find.descendant(of: find.byType(Badge), matching: find.text(count));

  /// The count beside Albums inside Photos.
  Finder albumsCount(String count) => find.descendant(
    of: find.widgetWithText(TextButton, 'Albums'),
    matching: find.text(count),
  );

  testWidgets('the Photos tab counts new albums before Photos was opened', (
    tester,
  ) async {
    server.newAlbums = 2;
    await open(tester);
    await settle(tester, done: () => tabCount('2').evaluate().isNotEmpty);
    await idle(tester);
    // Home's card reads the one album it shows; the Photos pages read nothing.
    expect(
      server.requests
          .map((r) => r.path)
          .where((path) => path.startsWith('/api/photos/')),
      ['/api/photos/v1/albums/0190a000-0000-7000-8000-000000000000/assets'],
    );
  });

  testWidgets('no count is shown when it cannot be read', (tester) async {
    server
      ..newAlbums = 2
      ..countFails = true;
    await open(tester);
    await settle(tester, done: () => server.countReads > 0);
    await idle(tester);
    expect(find.byType(Badge), findsNothing);
  });

  testWidgets('a failed read keeps the count and the next return reads again', (
    tester,
  ) async {
    server.countFails = true;
    await open(tester);
    await settle(tester, done: () => server.countReads > 0);
    server
      ..countFails = false
      ..newAlbums = 2;
    await openPhotos(tester);
    await settle(tester, done: () => tabCount('2').evaluate().isNotEmpty);
    expect(albumsCount('2'), findsOneWidget);
    server.countFails = true;
    // Hub and the open Photos pages each read on the way back, every time.
    for (var back = 0; back < 2; back++) {
      final reads = server.countReads;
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
      await settle(tester, done: () => server.countReads >= reads + 2);
      await idle(tester);
      expect(tabCount('2'), findsOneWidget);
      expect(albumsCount('2'), findsOneWidget);
    }
  });

  testWidgets('a household without Photos reads no count', (tester) async {
    households.modules[homeId] = [navModule('files', 'Files', icon: 'folder')];
    server.newAlbums = 2;
    await open(tester);
    await idle(tester);
    expect(server.countReads, 0);
  });

  testWidgets('the Photos tab follows what the open Photos pages report', (
    tester,
  ) async {
    await open(tester);
    await settle(tester, done: () => server.countReads > 0);
    server.newAlbums = 3;
    await openPhotos(tester);
    await settle(tester, done: () => tabCount('3').evaluate().isNotEmpty);
    expect(tabCount('3'), findsOneWidget);
    expect(albumsCount('3'), findsOneWidget);
  });

  Future<void> openSettings(WidgetTester tester) async {
    await chooseSettings(tester);
    await settle(
      tester,
      done: () => find.text('Household').evaluate().isNotEmpty,
    );
    await idle(tester);
  }

  Future<void> switchToCabin(WidgetTester tester) async {
    await openSettings(tester);
    await tester.tap(find.text('Household'));
    await idle(tester);
    await tester.tap(
      find.descendant(
        of: find.byType(StubeSheet),
        matching: find.text('Cabin'),
      ),
    );
    await tester.pump();
    await settle(
      tester,
      done: () =>
          find.textContaining('Switching to').evaluate().isEmpty &&
          find.byType(StubeLoading).evaluate().isEmpty,
    );
    await idle(tester);
  }

  Future<Map<String, String>> modes(WidgetTester tester) async {
    await openSettings(tester);
    await tester.tap(find.text('Modules'));
    await idle(tester);
    return {
      for (final element in find.textContaining(' · Version').evaluate())
        ModuleBrowserRow.nameOf(
          tester
              .widget<ModuleBrowserRow>(
                find
                    .ancestor(
                      of: find.byWidget(element.widget),
                      matching: find.byType(ModuleBrowserRow),
                    )
                    .first,
              )
              .module,
        ): (element.widget as Text).data!,
    };
  }

  testWidgets('photos_tab_shows_the_households_library', (tester) async {
    await open(tester);
    await openPhotos(tester);

    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(
      tester.widget<StubeMediaTile>(find.byType(StubeMediaTile)).item.id,
      photosAsset,
    );
    expect(find.text('Open in browser'), findsNothing);
  });

  testWidgets('hub_offers_go_to_month', (tester) async {
    await open(tester);
    await openPhotos(tester);
    await tester.tap(find.byTooltip('Go to month'));
    await idle(tester);
    expect(find.byType(StubeSheet), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hub_names_the_month_while_its_heading_is_out_of_view', (
    tester,
  ) async {
    server.libraryIds = [
      for (var i = 0; i < 90; i++)
        '${photosAsset.substring(0, photosAsset.length - 4)}'
            '${i.toString().padLeft(4, '0')}',
    ];
    await open(tester);
    tester.view.physicalSize = const Size(320, 700);
    await openPhotos(tester);
    final month = find.textContaining(RegExp(r'^\w+ \d{4}$'));
    final heading = (tester.widget<Text>(month)).data!;
    final albums = find.widgetWithText(TextButton, 'Albums');
    final top = tester.getTopLeft(albums);

    final position = tester
        .state<ScrollableState>(
          find
              .descendant(
                of: find.byType(PhotosLibraryTimelineGrid),
                matching: find.byType(Scrollable),
              )
              .first,
        )
        .position;
    position.jumpTo(position.maxScrollExtent);
    await idle(tester);
    // A narrow row may show fewer letters; a screen reader hears the same name.
    final named = find.byWidgetPredicate(
      (widget) => widget is Text && widget.semanticsLabel == heading,
    );
    expect(
      tester.getCenter(named.hitTestable()).dy,
      closeTo(tester.getCenter(albums).dy, 1),
    );
    expect(tester.getTopLeft(albums), top);

    position.jumpTo(0);
    await idle(tester);
    expect(
      tester.getTopLeft(find.text(heading)).dy,
      greaterThan(tester.getBottomLeft(albums).dy),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('photos_tab_reads_with_the_signed_in_households_token', (
    tester,
  ) async {
    await open(tester);
    await openPhotos(tester);

    expect(server.libraryTokens, isNotEmpty);
    expect(server.libraryTokens.toSet(), {accessFor(homeId)});
    expect(
      server.requests
          .where((r) => r.path.startsWith('/api/photos/'))
          .map((r) => r.household),
      everyElement(homeId),
    );
  });

  Future<void> previewPhoto(WidgetTester tester) async {
    await openPhotos(tester);

    final tile = find.byKey(const ValueKey('photos-library-item-$photosAsset'));
    await tester.ensureVisible(tile);
    await idle(tester);
    // Thumbnails are unavailable here, so the tile's middle is its "Retry"; open from its corner.
    await tester.tapAt(tester.getTopLeft(tile) + const Offset(4, 4));
    await settle(
      tester,
      done: () =>
          server.requests.any((r) => r.path.endsWith('/thumbnail/preview')),
    );
    await idle(tester);

    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  }

  testWidgets('a_tapped_photo_opens_the_same_preview', (tester) async {
    await open(tester);
    await previewPhoto(tester);
  });

  final preview = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
    '60e6kgAAAABJRU5ErkJggg==',
  );

  final assetPath = '/api/photos/v1/assets/${photosAsset.split(':').last}';

  Future<void> photoInfo(WidgetTester tester) async {
    server.preview = preview;
    await open(tester);
    await previewPhoto(tester);
    await settle(
      tester,
      done: () => find.byTooltip('Send copy').evaluate().isNotEmpty,
    );
    expect(server.count(assetPath), 0);
    await tester.tap(find.byTooltip('Photo info'));
    await idle(tester);
  }

  testWidgets('photo_info_on_demand', (tester) async {
    await photoInfo(tester);
    expect(server.count(assetPath), 1);
    expect(find.text('Harbour.jpg'), findsOneWidget);
    expect(find.textContaining('9:17 AM'), findsOneWidget);
    expect(find.text('Example Lens 2'), findsOneWidget);
    expect(find.text('Kiel, Germany'), findsOneWidget);
    expect(find.textContaining('2048 × 1536 · '), findsOneWidget);
    expect(find.textContaining('private/path'), findsNothing);
    await tester.tap(find.byTooltip('Close photo info'));
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(server.count('$assetPath/thumbnail/preview'), 1);
    expect(server.count('$assetPath/original'), 0);
  });

  testWidgets('photo_info_keyboard_back_restores_opener_focus', (tester) async {
    await photoInfo(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    final opener = tester.widget<IconButton>(
      find.widgetWithIcon(IconButton, Icons.info_outline),
    );
    expect(opener.focusNode!.hasPrimaryFocus, isTrue);
  });

  group('shared app addresses without Files', () {
    late SharedLinkInbox inbox;
    setUp(() {
      inbox = SharedLinkInbox();
      households.modules[homeId] = [
        navModule('notes', 'Notes', icon: 'file-text'),
        navModule('photos', 'Photos', icon: 'photos'),
      ];
    });

    testWidgets('browser_fallback_keeps_link_action', (tester) async {
      server.contract = '2.0.0';
      await open(tester);
      await openPhotos(
        tester,
        done: () => find.text('Open in browser').evaluate().isNotEmpty,
      );
      expect(find.text('Open in browser'), findsOneWidget);
      await openSettings(tester);
      expect(find.text('Modules'), findsOneWidget);
      expect(find.text('Open a link'), findsOneWidget);
      expect(launched, isEmpty);
    });

    testWidgets('paste_native_address_without_files', (tester) async {
      await open(tester);
      await openSettings(tester);
      expect(find.text('An app address'), findsOneWidget);
      await tester.ensureVisible(find.text('Open a link'));
      await tester.pump();
      await tester.tap(find.text('Open a link'));
      await idle(tester);
      expect(find.textContaining('Files'), findsNothing);
      final field = tester.widget<TextField>(find.byType(TextField));
      expect(field.decoration!.hintText, isNot(contains('/files')));
      await tester.enterText(
        find.byType(TextField),
        '${session.server.origin.origin}/app/files/file/stube:files:file:0190aa00-0000-7000-8000-000000000002',
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await idle(tester);
      expect(find.textContaining("Files isn't available here"), findsOneWidget);
      expect(server.count('/api/v1/ui/manifest'), 0);
      expect(households.resolves, isEmpty);
      await tester.enterText(
        find.byType(TextField),
        '${session.server.origin.origin}/app/photos',
      );
      expect(server.libraryReads(), 0);
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await settle(
        tester,
        done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
      );
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(launched, isEmpty);
    });

    Future<void> review(WidgetTester tester) async {
      await open(tester, inbox: inbox);
      inbox.offer('${session.server.origin.origin}/app/photos');
      await idle(tester);
      expect(find.byType(TextField), findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(server.count('/api/v1/me/session'), 0);
    }

    testWidgets('share_photos_without_files_waits_for_open', (tester) async {
      await review(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await settle(
        tester,
        done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
      );
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(launched, isEmpty);
    });

    testWidgets('share_photos_without_files_checks_access', (tester) async {
      server.photosAuthorized[homeId] = false;
      await review(tester);
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      final denied = find.text('No access to Photos');
      await settle(tester, done: () => denied.evaluate().isNotEmpty);
      expect(denied, findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(launched, isEmpty);
    });

    testWidgets('without_files_a_rejected_share_replaces_the_old_review', (
      tester,
    ) async {
      await review(tester);
      await tester.enterText(
        find.byType(TextField),
        '${session.server.origin.origin}/app/files/file/stube:files:file:0190aa00-0000-7000-8000-000000000002',
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await idle(tester);
      expect(server.count('/api/v1/ui/manifest'), 0);
      expect(households.resolves, isEmpty);
      inbox.offer('https://other.example.org/app/photos');
      await idle(tester);
      expect(find.byType(TextField), findsNothing);
      expect(find.textContaining("Files isn't available here"), findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(launched, isEmpty);
    });
  });

  group('source file', () {
    const id = 'stube:files:file:0190aa00-0000-7000-8000-000000000002';
    late HostWebViewPlatform platform;
    setUp(() {
      platform = HostWebViewPlatform();
      WebViewPlatform.instance = platform;
      const folder = '../../packages/stube_module/assets/host';
      assets = HostPageAssets(
        template: File('$folder/host.html').readAsStringSync(),
        bridge: File('$folder/host.js').readAsStringSync(),
      );
      server.sourceFile = id;
      households.objects[homeId] = {id: objectSummary(id)};
    });
    tearDown(() => assets = null);

    Future<void> ready(WidgetTester tester, HostController page) async {
      page.post(
        bridgeChannelName,
        jsonEncode({
          'id': 1,
          'method': 'session.verify',
          'args': {'accountId': subject, 'householdId': homeId},
        }),
      );
      page.post(
        bridgeChannelName,
        jsonEncode({
          'id': 2,
          'method': 'ready',
          'args': {'route': '/'},
        }),
      );
      await idle(tester);
    }

    Future<void> readyFiles(WidgetTester tester) =>
        ready(tester, platform.page);

    final trip = [
      for (final (key, type, title, icon) in [
        (id, 'files/file', 'Itinerary.md', 'file-text'),
        (
          id.replaceFirst(':file:', ':folder:'),
          'files/folder',
          'Maps',
          'folder',
        ),
        (photosAsset, 'photos/asset', 'Garden', 'photos'),
      ])
        {
          'id': key,
          'type': type,
          'title': title,
          'deep_link': '/$type/$key',
          'web_url': 'https://other.invalid',
          'score': 1.0,
          'icon': icon,
          'snippet': '',
          'updated_at': '2026-01-01T00:00:00Z',
        },
    ];

    Future<void> searchPage(WidgetTester tester) async {
      await openSettings(tester);
      final tile = find.text('Search household');
      expect(tile, findsOneWidget);
      await tester.ensureVisible(tile);
      await tester.pump();
      await tester.tap(tile);
      await turnPage(tester);
    }

    Future<void> findTrip(WidgetTester tester) async {
      server.tripHits = trip;
      await open(tester);
      await searchPage(tester);
      await tester.enterText(find.byType(TextField), 'Marienplatz');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await idle(tester);
      expect(server.searches.single.queryParameters, {'query': 'Marienplatz'});
    }

    testWidgets('trip_search_opens_both_and_drops_revoked_hits', (
      tester,
    ) async {
      server.preview = preview;
      await findTrip(tester);
      final file = find.text('Itinerary.md');
      final photo = find.text('Garden');
      final folder = tester.getTopLeft(find.text('Maps')).dy;
      expect(tester.getTopLeft(file).dy, lessThan(folder));
      expect(folder, lessThan(tester.getTopLeft(photo).dy));
      for (final (title, icon) in [
        ('Itinerary.md', 'file-text'),
        ('Maps', 'folder'),
      ]) {
        expect(
          tester
              .widget<StubeValueTile>(
                find.widgetWithText(StubeValueTile, title),
              )
              .icon,
          icon,
        );
      }
      await tester.tap(file);
      await turnPage(tester);
      expect(households.resolves.single.ids, [id]);
      await readyFiles(tester);
      expect(platform.page.scripts.join(), contains('/file/$id'));
      households.objects[homeId]!.clear();
      server.tripHits = [trip.last];
      await searchPage(tester);
      expect(file, findsNothing);
      await tester.tap(photo);
      await turnPage(tester);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      await tester.tap(find.byTooltip('Back to Library'));
      await turnPage(tester);
      server.tripHits = [];
      await searchPage(tester);
      expect(photo, findsNothing);
      expect(find.text('No matches'), findsOneWidget);
      expect(launched, isEmpty);
    });

    Map<String, Object?> hit(String id, String type, String title) => {
      'id': id,
      'type': type,
      'title': title,
      'deep_link': '/$type/$id',
      'score': 1.0,
      'icon': 'file',
      'snippet': '',
      'updated_at': '2026-01-01T00:00:00Z',
    };
    String music(String kind) =>
        'stube:music:$kind:0190aa00-0000-7000-8000-000000000009';
    const unopenable = "Some results can't be opened in Hub.";

    void enableWeb(
      String id,
      String name,
      String icon, {
      bool authorized = true,
    }) {
      households.modules[homeId]!.add(navModule(id, name, icon: icon));
      households.extraManifestModules.add({
        'id': id,
        'version': '0.1.0',
        'authorized': authorized,
        'surface': {
          'nav': {'name': name, 'icon': icon},
          'routes': ['/$id'],
          'open_with': <Object>[],
          'share_targets': <Object>[],
        },
        'bundle': {
          'entry': '/ui/modules/$id/index.js',
          'css': <String>[],
          'contract': '^1.3',
          'runtime': 'shared',
          'windows': {'multi': false},
          'backgrounds': <Object>[],
          'accepts': <String>[],
        },
        'content_reads': <String>[],
      });
    }

    void enableMusic({bool authorized = true}) =>
        enableWeb('music', 'Music', 'music', authorized: authorized);
    void enableContacts({bool authorized = true}) =>
        enableWeb('contacts', 'Contacts', 'user', authorized: authorized);

    Future<void> findHits(WidgetTester tester, List<Object> hits) async {
      server.tripHits = hits;
      await open(tester);
      await searchPage(tester);
      await tester.enterText(find.byType(TextField), 'Marienplatz');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await idle(tester);
    }

    final albumHit = hit(
      'stube:photos:album:$albumUuid',
      'photos/album',
      'Spring',
    );

    testWidgets('search_opens_a_note', (tester) async {
      await findHits(tester, [
        hit(id, 'files/file', 'Itinerary.md'),
        hit(id.replaceFirst('02', '03'), 'files/file', 'notes.md.pdf'),
      ]);
      expect(find.text('Files · Note'), findsOneWidget);
      expect(find.text('Files'), findsWidgets);
      await tester.tap(find.text('Itinerary.md'));
      await turnPage(tester);
      await readyFiles(tester);
      expect(platform.page.scripts.join(), contains('/file/$id'));
      expect(launched, isEmpty);
    });

    testWidgets('search_names_whose_whole_space_it_found', (tester) async {
      Map<String, Object?> space(String n, Map<String, Object> shared) => {
        ...hit(
          id.replaceFirst('02', n).replaceFirst(':file:', ':folder:'),
          'files/folder',
          'not read',
        ),
        'shared_space': {'folders': <String>[], 'itself': true, ...shared},
      };
      await findHits(tester, [
        space('03', {'owner_name': 'Robin'}),
        space('04', {}),
      ]);
      expect(find.text("Robin's files"), findsOneWidget);
      expect(find.text('Shared files'), findsOneWidget);
      expect(find.text('not read'), findsNothing);
    });

    testWidgets('search_note_denied_on_open', (tester) async {
      await findHits(tester, [hit(id, 'files/file', 'Itinerary.md')]);
      households.objects[homeId]!.clear();
      server.tripHits = [];
      await tester.tap(find.text('Itinerary.md'));
      await idle(tester);
      expect(find.text('Itinerary.md'), findsNothing);
      expect(households.resolves.single.ids, [id]);
      expect(launched, isEmpty);
    });

    testWidgets('search_opens_a_photo_album', (tester) async {
      await findHits(tester, [albumHit]);
      expect(find.text('Photos · Album'), findsOneWidget);
      expect(find.text(unopenable), findsNothing);
      await tester.tap(find.text('Spring'));
      await turnPage(tester);
      expect(server.count('/api/photos/v1/albums/$albumUuid'), greaterThan(0));
      expect(find.text('Hillside'), findsWidgets);
      expect(launched, isEmpty);
    });

    testWidgets('search_album_denied_on_open', (tester) async {
      await findHits(tester, [albumHit]);
      server.albumReadStatus = 403;
      await tester.tap(find.text('Spring'));
      await turnPage(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(find.text('Hillside'), findsNothing);
    });

    final personHit = {
      ...hit('stube:photos:person:$albumUuid', 'photos/person', 'Anna'),
      'icon': 'user',
    };

    testWidgets('search_opens_a_person', (tester) async {
      server.person = 'Anna';
      await findHits(tester, [personHit]);
      expect(find.text('Photos · Person'), findsOneWidget);
      expect(find.text(unopenable), findsNothing);
      await tester.tap(find.text('Anna'));
      await turnPage(tester);
      expect(find.byTooltip('Rename'), findsOneWidget);
      expect(find.byTooltip('Back to the photos'), findsOneWidget);
      expect(server.count('/api/photos/v1/persons/$albumUuid'), 1);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
      expect(launched, isEmpty);
      await tester.tap(find.byTooltip('Back to the photos'));
      await turnPage(tester);
      expect(find.byTooltip('Rename'), findsNothing);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    });

    testWidgets('search_person_denied_on_open', (tester) async {
      await findHits(tester, [personHit]);
      await tester.tap(find.text('Anna'));
      await turnPage(tester);
      expect(find.text("This person isn't here any more."), findsOneWidget);
      expect(find.text('Anna'), findsNothing);
      expect(find.byTooltip('Rename'), findsNothing);
    });

    testWidgets('search_person_can_be_read_again', (tester) async {
      await findHits(tester, [personHit]);
      server.personStatus = 503;
      await tester.tap(find.text('Anna'));
      await turnPage(tester);
      expect(find.byTooltip('Rename'), findsNothing);
      server
        ..personStatus = null
        ..person = 'Anna';
      await tester.tap(find.text('Retry'));
      await idle(tester);
      expect(find.byTooltip('Rename'), findsOneWidget);
    });

    testWidgets('search_person_without_a_connection', (tester) async {
      server
        ..person = 'Anna'
        ..personOffline = true;
      await findHits(tester, [personHit]);
      await tester.tap(find.text('Anna'));
      await turnPage(tester);
      expect(find.text('The people could not be loaded'), findsOneWidget);
      expect(find.textContaining('photo'), findsNothing);
      server.personOffline = false;
      await tester.tap(find.text('Try again'));
      await idle(tester);
      expect(find.byTooltip('Rename'), findsOneWidget);
    });

    testWidgets('search_person_answered_after_leaving', (tester) async {
      server.person = 'Anna';
      final gate = server.holdPerson = Completer<void>();
      await findHits(tester, [personHit]);
      await tester.tap(find.text('Anna'));
      await turnPage(tester);
      expect(find.byTooltip('Back to the photos'), findsOneWidget);
      await tester.tap(find.byTooltip('Back to the photos'));
      await turnPage(tester);
      await switchToCabin(tester);
      gate.complete();
      await idle(tester);
      expect(find.text('Anna'), findsNothing);
      expect(find.byTooltip('Rename'), findsNothing);
      expect(find.byTooltip('Back to the photos'), findsNothing);
      expect(tester.takeException(), isNull);
    });

    for (final kind in ['track', 'album', 'artist']) {
      testWidgets('search_opens_music_$kind', (tester) async {
        enableMusic();
        await findHits(tester, [hit(music(kind), 'music/$kind', 'Sunday')]);
        expect(find.text(unopenable), findsNothing);
        await tester.tap(find.text('Sunday'));
        await turnPage(tester);
        await readyFiles(tester);
        expect(platform.page.scripts.join(), contains('/$kind/${music(kind)}'));
        expect(launched, isEmpty);
      });
    }

    testWidgets('search_music_denied_on_open', (tester) async {
      enableMusic(authorized: false);
      await findHits(tester, [hit(music('album'), 'music/album', 'Sunday')]);
      await tester.tap(find.text('Sunday'));
      await turnPage(tester);
      expect(find.text('No access to Music'), findsOneWidget);
    });

    testWidgets('search_refresh_denied_drops_albums_and_music', (tester) async {
      enableMusic();
      await findHits(tester, [
        albumHit,
        hit(music('album'), 'music/album', 'Sunday'),
      ]);
      expect(find.text('Sunday'), findsOneWidget);
      server.denySearch = true;
      await tester.tap(find.byTooltip('Search'));
      await idle(tester);
      expect(find.text('Spring'), findsNothing);
      expect(find.text('Sunday'), findsNothing);
      expect(find.text(unopenable), findsNothing);
      expect(find.text('No matches'), findsNothing);
    });

    const card = 'stube:contacts:card:0190aa00-0000-7000-8000-000000000011';
    final contact = {
      ...hit(card, 'contacts/card', 'Ada Example'),
      'deep_link': '/contacts/contact/$card',
      'subtitle': 'Dental Practice · Private',
    };

    testWidgets('search_opens_a_contact', (tester) async {
      enableContacts();
      await findHits(tester, [contact]);
      expect(find.text(unopenable), findsNothing);
      // The book is in words, for a person who shares the screen.
      expect(find.text('Contacts · Dental Practice · Private'), findsOneWidget);
      await tester.tap(find.text('Ada Example'));
      await turnPage(tester);
      final page = platform.controllers.cast<HostController>().singleWhere(
        (host) => host.pages.last.html.contains('/ui/modules/contacts/'),
      );
      await ready(tester, page);
      expect(page.scripts.join(), contains('/contact/$card'));
      expect(launched, isEmpty);
    });

    testWidgets('search_contact_denied_on_open', (tester) async {
      enableContacts(authorized: false);
      await findHits(tester, [contact]);
      await tester.tap(find.text('Ada Example'));
      await turnPage(tester);
      expect(find.text('No access to Contacts'), findsOneWidget);
      expect(find.text('Ada Example'), findsNothing);
    });

    testWidgets('search_refresh_denied_drops_contacts', (tester) async {
      enableContacts();
      await findHits(tester, [contact]);
      expect(find.text('Ada Example'), findsOneWidget);
      server.denySearch = true;
      await tester.tap(find.byTooltip('Search'));
      await idle(tester);
      expect(find.text('Ada Example'), findsNothing);
      expect(find.textContaining('Private'), findsNothing);
      expect(find.text('No matches'), findsNothing);
    });

    testWidgets('search_opens_no_contact_without_the_app', (tester) async {
      await findHits(tester, [contact]);
      expect(find.text('Ada Example'), findsNothing);
      expect(find.text(unopenable), findsOneWidget);
    });

    const eventUuid = '0190aa00-0000-7000-8000-00000000000c';
    final event = {
      ...hit('stube:calendar:event:$eventUuid', 'calendar/event', 'Dentist'),
      'deep_link': '/calendar/event/$eventUuid?day=2027-03-23',
      'subtitle': 'Tue 23 Mar 2027, 10:00 · Private',
    };
    void enableCalendar({bool authorized = true}) =>
        enableWeb('calendar', 'Calendar', 'calendar', authorized: authorized);

    testWidgets('search_opens_an_event', (tester) async {
      enableCalendar();
      await findHits(tester, [event]);
      expect(find.text(unopenable), findsNothing);
      await tester.tap(
        find.text('Calendar · Tue 23 Mar 2027, 10:00 · Private'),
      );
      await turnPage(tester);
      final page = platform.controllers.cast<HostController>().singleWhere(
        (host) => host.pages.last.html.contains('/ui/modules/calendar/'),
      );
      await ready(tester, page);
      expect(page.scripts.join(), contains('/event/$eventUuid?day=2027-03-23'));
      expect(launched, isEmpty);
    });

    testWidgets('the_line_of_a_result_is_in_german', (tester) async {
      enableContacts();
      enableCalendar();
      server.tripHits = [
        {
          ...event,
          'title': 'Untitled',
          'line': {
            'day': '2027-03-23',
            'time': '10:00',
            'place': 'private',
            'untitled': true,
          },
        },
        {
          ...contact,
          'subtitle': 'Dental Practice · Household',
          'line': {'about': 'Dental Practice', 'place': 'household'},
        },
      ];
      await open(tester, language: StubeLanguage.german);
      await tester.tap(find.byTooltip('Im Haushalt suchen'));
      await turnPage(tester);
      await tester.enterText(find.byType(TextField), 'Marienplatz');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await idle(tester);
      expect(find.text('Ohne Titel'), findsOneWidget);
      expect(
        find.textContaining(
          RegExp(r'· Di\., 23\. März( 2027)?, 10:00 · Privat$'),
        ),
        findsOneWidget,
      );
      expect(
        find.textContaining('· Dental Practice · Haushalt'),
        findsOneWidget,
      );
      expect(find.textContaining('Private'), findsNothing);
      expect(find.textContaining('Untitled'), findsNothing);
    });

    /// The page of an app, once it was opened.
    HostController pageOf(String app) =>
        platform.controllers.cast<HostController>().singleWhere(
          (host) => host.pages.last.html.contains('/ui/modules/$app/'),
        );
    String? shown(WidgetTester tester) {
      final hub = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
      return hub.destinations[hub.current].id;
    }

    /// Asks from the page of Calendar for a route of another app.
    Future<void> ask(WidgetTester tester, String app, String? path) async {
      pageOf('calendar').post(
        bridgeChannelName,
        jsonEncode({
          'id': 9,
          'method': 'openModule',
          'args': {'moduleId': app, 'path': path},
        }),
      );
      await turnPage(tester);
    }

    Future<void> openCalendar(WidgetTester tester) async {
      enableCalendar();
      await findHits(tester, [event]);
      await tester.tap(find.text('Dentist'));
      await turnPage(tester);
      await ready(tester, pageOf('calendar'));
      expect(shown(tester), 'calendar');
    }

    testWidgets('a_birthday_opens_the_contact_and_back_leads_to_the_calendar', (
      tester,
    ) async {
      enableContacts();
      await openCalendar(tester);
      final pages = pageOf('calendar').pages.length;
      for (var time = 0; time < 2; time++) {
        await ask(tester, 'contacts', '/contact/$card');
        expect(shown(tester), 'contacts');
        if (time == 0) await ready(tester, pageOf('contacts'));
        expect(pageOf('contacts').scripts.join(), contains('/contact/$card'));
        await tester.binding.handlePopRoute();
        await turnPage(tester);
        expect(shown(tester), 'calendar');
        // The same page as before, not a new one.
        expect(pageOf('calendar').pages, hasLength(pages));
      }
      expect(launched, isEmpty);
    });

    testWidgets('a_page_opens_nothing_but_a_contact', (tester) async {
      enableContacts();
      await openCalendar(tester);
      for (final (app, path) in [
        ('contacts', null),
        ('contacts', '/'),
        ('contacts', '/new'),
        ('contacts', '/contact/x'),
        ('contacts', '/contact/stube:contacts:card:x'),
        ('contacts', '/contact/${card.toUpperCase()}'),
        ('contacts', '/contact/${card.replaceFirst('card', 'book')}'),
        ('contacts', '/contact/${card.replaceFirst('contacts', 'calendar')}'),
        ('contacts', '/contact/$card?book=1'),
        ('contacts', '/contact/$card/edit'),
        ('files', '/contact/$card'),
        ('system:settings', '/contact/$card'),
      ]) {
        await ask(tester, app, path);
        expect(shown(tester), 'calendar', reason: '$app $path');
        expect(pageOf('calendar').scripts.last, contains('unavailable'));
      }
    });

    // Whether there is such a contact, only Contacts asks, as this person.
    testWidgets('a_page_is_not_told_whether_the_contact_exists', (
      tester,
    ) async {
      enableContacts();
      await openCalendar(tester);
      final answers = <String>[];
      for (final last in ['1', '2']) {
        await ask(
          tester,
          'contacts',
          '/contact/${card.replaceRange(55, 56, last)}',
        );
        expect(shown(tester), 'contacts');
        answers.add(pageOf('calendar').scripts.last);
        await tester.binding.handlePopRoute();
        await turnPage(tester);
        expect(shown(tester), 'calendar');
      }
      expect(answers.first, answers.last);
      expect(answers.first, isNot(contains('error')));
    });

    testWidgets('a_page_that_is_not_shown_opens_nothing', (tester) async {
      enableContacts();
      await openCalendar(tester);
      await tester.tap(inBar('Home'));
      await turnPage(tester);
      await ask(tester, 'contacts', '/contact/$card');
      expect(shown(tester), isNot(anyOf('calendar', 'contacts')));
      expect(pageOf('calendar').scripts.last, contains('unavailable'));
    });

    testWidgets('a_page_opens_no_contact_without_the_app', (tester) async {
      await openCalendar(tester);
      await ask(tester, 'contacts', '/contact/$card');
      expect(shown(tester), 'calendar');
      expect(pageOf('calendar').scripts.last, contains('unavailable'));
    });

    testWidgets('search_event_denied_on_open', (tester) async {
      enableCalendar(authorized: false);
      await findHits(tester, [event]);
      await tester.tap(find.text('Dentist'));
      await turnPage(tester);
      expect(find.text('No access to Calendar'), findsOneWidget);
      expect(find.text('Dentist'), findsNothing);
    });

    testWidgets('search_opens_no_event_without_the_app', (tester) async {
      await findHits(tester, [event]);
      expect(find.text('Dentist'), findsNothing);
      expect(find.text(unopenable), findsOneWidget);
    });

    for (final has in [true, false]) {
      testWidgets(
        'search_names_contacts_only_when_the_household_has_it: $has',
        (tester) async {
          if (has) enableContacts();
          await open(tester);
          await openSettings(tester);
          expect(
            find.text(has ? 'Files, Photos and Contacts' : 'Files and Photos'),
            findsOneWidget,
          );
        },
      );
    }

    testWidgets('search_says_when_results_cannot_be_opened', (tester) async {
      await findHits(tester, [
        hit(music('playlist'), 'music/playlist', 'Road mix'),
        hit(music('album'), 'music/album', 'Sunday'),
      ]);
      expect(find.text(unopenable), findsOneWidget);
      expect(find.text('No matches'), findsNothing);
      expect(find.text('Road mix'), findsNothing);
      expect(find.text('Sunday'), findsNothing);
      server.tripHits = [];
      await tester.tap(find.byTooltip('Search'));
      await idle(tester);
      expect(find.text(unopenable), findsNothing);
      expect(find.text('No matches'), findsOneWidget);
    });

    testWidgets('trip_search_refreshes_when_uncovered', (tester) async {
      await findTrip(tester);
      final nav = Navigator.of(tester.element(find.byType(TextField)));
      unawaited(
        nav.push(MaterialPageRoute<void>(builder: (_) => const Scaffold())),
      );
      await turnPage(tester);
      server.tripHits = [];
      nav.pop();
      await turnPage(tester);
      expect(find.text('Itinerary.md'), findsNothing);
      expect(find.text('No matches'), findsOneWidget);
    });

    testWidgets('trip_search_photo_revoked_before_tap', (tester) async {
      await findTrip(tester);
      server.hidden = true;
      await tester.tap(find.text('Garden'));
      await turnPage(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(server.count('$assetPath/thumbnail/preview'), 0);
      expect(launched, isEmpty);
    });

    testWidgets('trip_search_denied_and_retry', (tester) async {
      await findTrip(tester);
      server.denySearch = true;
      await tester.tap(find.byTooltip('Search'));
      await idle(tester);
      expect(find.text('Itinerary.md'), findsNothing);
      expect(find.text('Retry'), findsNothing);
      server.denySearch = false;
      server.searchFailure = 503;
      await tester.tap(find.byTooltip('Search'));
      await idle(tester);
      server.searchFailure = null;
      await tester.tap(find.text('Retry'));
      await idle(tester);
      households.objects[homeId]!.clear();
      server.tripHits = [];
      await tester.tap(find.text('Itinerary.md'));
      await idle(tester);
      expect(find.text('Itinerary.md'), findsNothing);
      expect(households.resolves.single.ids, [id]);
      expect(launched, isEmpty);
    });

    Future<void> choose(WidgetTester tester) async {
      await photoInfo(tester);
      expect(households.resolves, isEmpty);
      await readyFiles(tester);
      final button = find.text('Open in Files');
      await tester.ensureVisible(button);
      await tester.tap(button);
      await idle(tester);
    }

    Future<void> submitPhotosAddress(WidgetTester tester) async {
      await openSettings(tester);
      await tester.ensureVisible(find.text('Open a link'));
      await tester.pump();
      await tester.tap(find.text('Open a link'));
      await idle(tester);
      await tester.enterText(
        find.byType(TextField),
        '${session.server.origin.origin}/app/photos',
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Open'));
      await idle(tester);
    }

    testWidgets('app_address_starts_the_native_library', (tester) async {
      await open(tester);
      expect(server.libraryReads(), 0);
      await submitPhotosAddress(tester);
      await settle(
        tester,
        done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
      );
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(server.libraryReads(), greaterThan(0));
      expect(households.resolves, isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('app_address_handles_incompatible_native_contract', (
      tester,
    ) async {
      server.contract = '2.0.0';
      await open(tester);
      await submitPhotosAddress(tester);
      final browser = find.text('Open in browser');
      await settle(tester, done: () => browser.evaluate().isNotEmpty);
      expect(browser, findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(launched, isEmpty);
    });

    testWidgets('app_address_respects_native_denial', (tester) async {
      server.photosAuthorized[homeId] = false;
      await open(tester);
      await submitPhotosAddress(tester);
      final denied = find.text('No access to Photos');
      await settle(tester, done: () => denied.evaluate().isNotEmpty);
      expect(denied, findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(server.count('/api/v1/me/session'), 0);
      expect(launched, isEmpty);
    });

    testWidgets('app_address_without_a_native_package_offers_browser', (
      tester,
    ) async {
      await open(tester, nativeModules: const {});
      await submitPhotosAddress(tester);
      expect(find.text('Open in browser'), findsOneWidget);
      expect(server.libraryReads(), 0);
      expect(launched, isEmpty);
    });

    testWidgets('app_address_returns_to_the_native_library', (tester) async {
      await open(tester);
      await openPhotos(tester);
      final reads = server.libraryReads();
      await submitPhotosAddress(tester);
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(server.libraryReads(), reads);
      expect(households.resolves, isEmpty);
      expect(launched, isEmpty);
    });

    testWidgets('photo_source_opens_files', (tester) async {
      await choose(tester);
      await idle(tester);
      expect(households.resolves.single.ids, [id]);
      expect(households.resolves.single.household, homeId);
      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(platform.page.scripts.join(), contains('/file/$id'));
      expect(launched, isEmpty);
    });

    testWidgets('photo_source_absent', (tester) async {
      server.sourceFile = null;
      await photoInfo(tester);
      expect(find.text('Harbour.jpg'), findsOneWidget);
      expect(find.text('Open in Files'), findsNothing);
      expect(households.resolves, isEmpty);
    });

    testWidgets('photo_source_denied', (tester) async {
      households.resolveStatus = 403;
      await choose(tester);
      expect(find.text('Could not open this file.'), findsOneWidget);
      expect(find.text('Harbour.jpg'), findsOneWidget);
      expect(platform.page.scripts.join(), isNot(contains('/file/$id')));
      expect(launched, isEmpty);
    });

    testWidgets('photo_source_closed', (tester) async {
      final hold = households.holdNextResolve = Completer<void>();
      await choose(tester);
      expect(households.resolves, hasLength(1));
      await tester.tap(find.byTooltip('Close photo info'));
      await tester.pump();
      hold.complete();
      await idle(tester);
      expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      expect(platform.page.scripts.join(), isNot(contains('/file/$id')));
    });
  });

  testWidgets('photo_info_denied', (tester) async {
    server.infoStatus = 403;
    await photoInfo(tester);
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(find.byType(StubeMediaTile), findsNothing);
  });

  testWidgets('photo_info_wrong_id', (tester) async {
    server.infoId = 'stube:photos:asset:$newAlbumUuid';
    await photoInfo(tester);
    expect(find.text('Harbour.jpg'), findsNothing);
    expect(find.text('Retry'), findsOneWidget);
  });

  testWidgets('photo_info_retry', (tester) async {
    server.infoStatus = 503;
    await photoInfo(tester);
    server.infoStatus = null;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.count(assetPath), 2);
    expect(find.text('Harbour.jpg'), findsOneWidget);
  });

  testWidgets('photo_info_late_reply', (tester) async {
    server.holdInfo = Completer<void>();
    await photoInfo(tester);
    await tester.tap(find.byTooltip('Close photo info'));
    await idle(tester);
    server.holdInfo!.complete();
    await idle(tester);
    expect(find.text('Harbour.jpg'), findsNothing);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  });

  Future<void> chooseCopy(
    WidgetTester tester, {
    PhotosSendCopyService? service,
  }) async {
    server.preview = preview;
    await open(
      tester,
      nativeModules: service == null
          ? hubNativeModules
          : {
              'photos':
                  ({
                    required session,
                    required httpClient,
                    onSignInAgain,
                    openSourceFile,
                  }) => PhotosNativeModule(
                    session: session,
                    httpClient: httpClient,
                    onSignInAgain: onSignInAgain,
                    sendCopy: service,
                  ),
            },
    );
    await previewPhoto(tester);
    await settle(
      tester,
      done: () => find.byTooltip('Send copy').evaluate().isNotEmpty,
    );
    expect(find.byTooltip('Save to phone'), findsNothing);
    await tester.tap(find.byTooltip('Send copy'));
    await idle(tester);
    expect(
      find.textContaining('where and when the photo was taken'),
      findsOneWidget,
    );
    expect(find.text('Remove metadata (JPEG only)'), findsOneWidget);
    expect(server.requests.where((r) => r.path.endsWith('/original')), isEmpty);
  }

  testWidgets('hub_photo_copy_waits_for_confirmation', (tester) async {
    await chooseCopy(tester);
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-back')));
    await idle(tester);
    expect(server.requests.where((r) => r.path.endsWith('/original')), isEmpty);
    expect(find.byTooltip('Send copy'), findsOneWidget);
  });

  for (final denied in [false, true]) {
    testWidgets(
      denied
          ? 'hub_photo_copy_denied_opens_no_sheet'
          : 'hub_photo_copy_shares_one_file_then_cleans_up',
      (tester) async {
        final root = Directory.systemTemp.createTempSync('hub-copy');
        addTearDown(() => root.deleteSync(recursive: true));
        final sheet = _Sheet();
        if (denied) server.originalStatus = 403;
        await chooseCopy(
          tester,
          service: PhotosSendCopyService(
            sharer: sheet,
            tempRoot: () async => root,
          ),
        );
        await tester.tap(
          find.byKey(const ValueKey('photos-send-copy-confirm')),
        );
        await settle(
          tester,
          done: () => denied
              ? find.textContaining('Nothing was shared.').evaluate().isNotEmpty
              : sheet.paths.isNotEmpty &&
                    !File(sheet.paths.single).existsSync(),
        );
        final request = server.requests
            .where((r) => r.path.endsWith('/original'))
            .single;
        expect(request.household, homeId);
        expect(request.method, 'GET');
        if (denied) {
          expect(find.textContaining('Nothing was shared.'), findsOneWidget);
          expect(sheet.paths, isEmpty);
        } else {
          expect(sheet.bytes, server.preview);
          expect(File(sheet.paths.single).existsSync(), isFalse);
        }
      },
    );
  }

  testWidgets('photos_tab_denied_loads_no_photo_and_offers_no_browser', (
    tester,
  ) async {
    server.photosAuthorized[homeId] = false;
    await open(tester);
    await openPhotos(
      tester,
      done: () => find.text('No access to Photos').evaluate().isNotEmpty,
    );

    expect(find.text('No access to Photos'), findsOneWidget);
    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(find.text('Open in browser'), findsNothing);
    expect(server.libraryReads(), 0);
    expect(server.count('/api/v1/me/session'), 0);
  });

  testWidgets('photos_tab_without_a_native_package_keeps_the_browser_landing', (
    tester,
  ) async {
    await open(tester, nativeModules: const {});
    await openPhotos(
      tester,
      done: () => find.text('Open in browser').evaluate().isNotEmpty,
    );

    expect(find.text('Open in browser'), findsOneWidget);
    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.libraryReads(), 0);
    expect(server.count('/api/v1/me/session'), 0);
  });

  testWidgets('photos_tab_that_needs_a_newer_app_keeps_the_browser_landing', (
    tester,
  ) async {
    server.contract = '2.0.0';
    await open(tester);
    await openPhotos(
      tester,
      done: () => find.text('Open in browser').evaluate().isNotEmpty,
    );

    expect(find.text('Open in browser'), findsOneWidget);
    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.libraryReads(), 0);
  });

  testWidgets('photos_tab_retries_after_a_failed_read', (tester) async {
    server.manifestStatus = 503;
    await open(tester);
    await openPhotos(
      tester,
      done: () => find.text("Photos couldn't be opened").evaluate().isNotEmpty,
    );
    expect(find.text("Photos couldn't be opened"), findsOneWidget);
    expect(server.libraryReads(), 0);

    server.manifestStatus = null;
    await tester.tap(find.text('Try again'));
    await settle(
      tester,
      done: () => find.byType(StubeMediaTile).evaluate().isNotEmpty,
    );

    expect(find.byType(StubeMediaTile), findsOneWidget);
  });

  testWidgets('photos_tab_sign_in_again_when_the_token_is_refused', (
    tester,
  ) async {
    server.revoked = true;
    await open(tester, nativeModules: hubNativeModules);
    await tester.tap(inBar('Photos'));
    await settle(
      tester,
      done: () => find.text('Sign in again').evaluate().isNotEmpty,
    );

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.libraryReads(), 0);
  });

  testWidgets('photos_tab_sign_out_drops_the_library_and_a_late_answer', (
    tester,
  ) async {
    final gate = server.holdMonths = Completer<void>();
    await open(tester);
    await openPhotos(tester, done: () => server.libraryReads() >= 2);
    expect(find.byType(StubeMediaTile), findsNothing);

    await openSettings(tester);
    await tester.tap(find.widgetWithText(OutlinedButton, 'Sign out'));
    await idle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    // A held request blocks the sign-out's token lock; the answer arrives as it ends.
    gate.complete();
    await settle(tester, done: () => signedOut.isNotEmpty);
    await idle(tester);

    expect(signedOut, [null]);
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'photos_tab_household_switch_drops_the_old_library_and_a_late_answer',
    (tester) async {
      final gate = server.holdMonths = Completer<void>();
      await open(tester);
      await openPhotos(tester, done: () => server.libraryReads() >= 2);

      await switchToCabin(tester);
      server.holdMonths = null;
      gate.complete();
      await idle(tester);
      expect(find.byType(StubeMediaTile), findsNothing);

      await openPhotos(tester);

      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(server.libraryTokens.last, accessFor(cabinId));
      expect(server.count('/api/v1/me/session'), 2);
      expect(
        server.requests
            .where((r) => r.path == '/api/v1/me/session')
            .map((r) => r.household),
        [homeId, cabinId],
      );
      expect(tester.takeException(), isNull);
    },
  );

  Future<void> openSearch(WidgetTester tester) async {
    server.preview = preview;
    await open(tester, nativeModules: hubModulesFor(registry));
    await openPhotos(tester);
    await tester.tap(find.byTooltip('Search'));
    await idle(tester);
  }

  testWidgets('hub_find_on_fresh_search', (tester) async {
    await openSearch(tester);
    final field = tester.widget<EditableText>(find.byType(EditableText));
    expect(field.focusNode.hasFocus, isFalse);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(field.focusNode.hasFocus, isTrue);
    expect(server.searches, isEmpty);
  });

  Future<void> search(WidgetTester tester) async {
    await tester.enterText(find.byType(EditableText), 'garden');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await idle(tester);
  }

  Future<void> startSearch(WidgetTester tester) async {
    await openSearch(tester);
    await search(tester);
  }

  testWidgets('search_results_render_in_grid', (tester) async {
    await startSearch(tester);
    expect(server.searches.single.queryParameters, {
      'type': 'photos/asset',
      'query': 'garden',
    });
    expect(
      server.requests.singleWhere((r) => r.path == '/api/v1/search').household,
      homeId,
    );
    expect(find.byType(StubeMediaGrid), findsOneWidget);
    await tester.pageBack();
    await idle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('search_forbidden_shows_problem', (tester) async {
    server.denySearch = true;
    await startSearch(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
  });

  Future<void> findPhotos(
    WidgetTester tester,
    LogicalKeyboardKey modifier,
  ) async {
    await tester.sendKeyDownEvent(modifier);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(modifier);
    await idle(tester);
  }

  for (final modifier in [
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.metaLeft,
  ]) {
    testWidgets('hub_library_find_${modifier.keyLabel}', (tester) async {
      await open(tester, nativeModules: hubModulesFor(registry));
      await openPhotos(tester);
      expect(find.byTooltip('Search'), findsOneWidget);
      await findPhotos(tester, modifier);
      final field = tester.widget<EditableText>(find.byType(EditableText));
      expect(field.focusNode.hasFocus, isTrue);
      expect(field.controller.text, isEmpty);
      expect(server.searches, isEmpty);
      await tester.pageBack();
      await idle(tester);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    });
  }

  testWidgets('hub_hidden_library_ignores_find', (tester) async {
    await open(tester, nativeModules: hubModulesFor(registry));
    await openPhotos(tester);
    await openSettings(tester);
    await findPhotos(tester, LogicalKeyboardKey.metaLeft);
    expect(find.byType(PhotosSearchScreen), findsNothing);
    expect(server.searches, isEmpty);
  });

  testWidgets('unconfirmed_search_is_hidden', (tester) async {
    server.searchable = false;
    await open(tester, nativeModules: hubModulesFor(registry));
    await openPhotos(tester);
    expect(find.byTooltip('Search'), findsNothing);
    await findPhotos(tester, LogicalKeyboardKey.controlLeft);
    expect(find.byType(PhotosSearchScreen), findsNothing);
    expect(server.searches, isEmpty);
  });

  Future<void> turnOffPhotos(WidgetTester tester) async {
    households.modules[homeId] = [navModule('files', 'Files', icon: 'folder')];

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(
      tester,
      done: () => find.text('Photos was turned off').evaluate().isNotEmpty,
    );
    await idle(tester);
  }

  Future<void> openAlbums(
    WidgetTester tester, {
    PlatformSaveDialog? picker,
  }) async {
    server.preview = preview;
    server.manyAlbums = server.secondAlbum;
    await open(
      tester,
      nativeModules: hubModulesFor(registry, saveDialog: picker),
    );
    await openPhotos(tester);
    expect(server.albumFilter, isNull);
    await tester.tap(find.text('Albums'));
    await tester.pump();
    await idle(tester);
    await tester.pump();
    // Without own albums it also looks for shared ones.
    expect(server.albumFilter, server.emptyAlbums ? 'shared' : 'owned');
    expect(server.requests.where((r) => r.path.endsWith('/assets')), isEmpty);
  }

  testWidgets('hub_opens_the_photos_of_a_person', (tester) async {
    server.person = 'Anna';
    await openAlbums(tester);
    await tester.tap(find.text('People'));
    await idle(tester);
    await tester.tap(find.text('Anna'));
    await idle(tester);
    expect(find.byTooltip('Rename'), findsOneWidget);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('hub_switches_recognition_on', (tester) async {
    server.faces = false;
    await openAlbums(tester);
    await tester.tap(find.text('People'));
    await idle(tester);
    await tester.tap(find.text('Switch on'));
    await idle(tester);
    expect(server.faces, isFalse);
    await tester.tap(find.text('Switch on').last);
    await idle(tester);
    expect(server.faces, isTrue);
    expect(find.text('No people yet'), findsOneWidget);
  });

  const handoff = '/api/photos/v1/album-handoff';
  const suggested = 'stube:photos:album:$albumUuid';

  Future<void> review(WidgetTester tester, {PlatformSaveDialog? picker}) async {
    server.secondAlbum = true;
    server.albumTitle = server.secondAlbumTitle = 'Holiday';
    await openAlbums(tester, picker: picker);
    expect(server.count(handoff), 0);
    final action = find.text('Review from assistant');
    expect(action, findsOneWidget);
    await tester.tap(action);
    await idle(tester);
    expect(server.count(handoff), 1);
    expect(server.downloadRequest, isNull);
    expect(launched, isEmpty);
    expect(signInAgain, 0);
  }

  Future<void> confirmReview(WidgetTester tester) async {
    await tester.tap(find.text('Open album'));
    await idle(tester);
    expect(server.count(handoff), 2);
    expect(server.downloadRequest, isNull);
    expect(launched, isEmpty);
    expect(signInAgain, 0);
  }

  testWidgets('hub_review_binds_account_household_and_album', (tester) async {
    await review(tester);
    for (final value in [
      'Server\n${shownAddress(session.server.origin)}',
      subject,
      homeId,
      'Holiday',
      suggested,
    ]) {
      expect(find.textContaining(value), findsOneWidget);
    }
    await confirmReview(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 1);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 0);
    expect(
      server.requests
          .where((r) => r.path == handoff)
          .map((r) => (r.method, r.household)),
      [('GET', homeId), ('GET', homeId)],
    );
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  for (final change in [
    'cancel',
    'system-back',
    'back-arrow',
    'disabled',
    'household',
    'account',
    'escape',
    'resume',
    'changed',
    'renewed',
    'expired',
    'revoked',
    'denied',
  ]) {
    testWidgets('hub_review_cancel_or_switch_discards_reply $change', (
      tester,
    ) async {
      await review(tester);
      switch (change) {
        case 'cancel':
        case 'system-back':
        case 'back-arrow':
        case 'disabled':
        case 'household':
        case 'account':
        case 'escape':
          server.holdSuggestion = Completer<void>();
        case 'resume':
          server.albumDeleted = true;
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.inactive,
          );
          tester.binding.handleAppLifecycleStateChanged(
            AppLifecycleState.resumed,
          );
          await idle(tester);
          await tester.tap(find.text('Cancel'));
        case 'changed':
          server.suggestion = 'stube:photos:album:$winterAlbumUuid';
        case 'renewed':
          server.expiry = server.expiry.add(const Duration(seconds: 1));
        case 'expired':
          await tester.pump(const Duration(minutes: 3));
        case 'revoked':
          server.suggestion = null;
        case 'denied':
          server.albumStatus = 404;
      }
      if (change != 'expired' && change != 'resume') {
        await confirmReview(tester);
      }
      if (change == 'cancel') await tester.tap(find.text('Cancel'));
      if (change == 'system-back') await tester.binding.handlePopRoute();
      if (change == 'back-arrow') {
        await tester.tap(find.byTooltip('Back to Albums'));
      }
      if (change == 'disabled') await turnOffPhotos(tester);
      if (change == 'escape') {
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      }
      if (change == 'household') {
        await real(tester, () => session.tokens.switchHousehold(cabinId));
        expect(session.tokens.household, cabinId);
      }
      if (change == 'account') {
        final previous = session;
        await tester.pumpWidget(const SizedBox.shrink());
        final next = await real(
          tester,
          () => signInTo(phone, server, account: 'stube:identity:account:pat'),
        );
        session = next.session;
        sessions = next.sessions;
        server.sessionAccount = session.record.accountId;
        expect(session.server.origin, previous.server.origin);
        expect(session.record.accountId, isNot(previous.record.accountId));
        await open(tester);
        await openPhotos(tester);
      }
      server.holdSuggestion?.complete();
      await idle(tester);
      if (change == 'resume') expect(server.count('/api/photos/v1/albums'), 2);
      if (change == 'denied') {
        expect(find.text('Suggestion unavailable'), findsOneWidget);
      }
      expect(find.textContaining(suggested), findsNothing);
      expect(find.text('Open album'), findsNothing);
      expect(server.requests.where((r) => r.path.endsWith('/assets')), isEmpty);
      expect(server.downloadRequest, isNull);
      expect(launched, isEmpty);
      expect(signInAgain, 0);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
  }

  for (final (name, result) in [
    ('hub_review_then_save_requires_second_action', 'ZIP saved'),
    ('hub_revoked_save_never_publishes', 'Could not save'),
    ('hub_review_cancel_picker', 'Save cancelled'),
    ('hub_zip_no_browser', 'ZIP saved'),
    ('hub_zip_ipad', 'ZIP saved'),
    ('hub_zip_cancel', 'Save cancelled'),
    ('hub_zip_revoked', 'Could not save'),
  ]) {
    testWidgets(name, (tester) async {
      server.revokeDownload = result == 'Could not save';
      final offered = <List<int>>[];
      final names = <String>[];
      final picker = PlatformSaveDialog(
        cacheDirectory: () async => phone.root,
        showDialog: (params) async {
          offered.add(File(params.sourceFilePath!).readAsBytesSync());
          names.add(params.sourceFilePath!.split(Platform.pathSeparator).last);
          return result == 'Save cancelled' ? null : 'saved';
        },
      );
      final fromAssistant = !name.startsWith('hub_zip_');
      if (fromAssistant) {
        server.albumRole = 'viewer';
        await review(tester, picker: picker);
        await confirmReview(tester);
        expect(offered, isEmpty);
      } else {
        await openAlbums(tester, picker: picker);
      }
      if (name == 'hub_zip_ipad' || name == 'hub_review_cancel_picker') {
        tester.view.physicalSize = const Size(1024, 768);
        await idle(tester);
      }
      for (final action in [
        if (!fromAssistant) find.text('Hillside'),
        find.byTooltip('More actions'),
        find.text('Save ZIP to Files'),
      ]) {
        await tester.tap(action);
        await idle(tester);
      }
      expect(find.textContaining('location'), findsOneWidget);
      expect(server.downloadRequest, isNull);
      await tester.tap(find.text('Prepare ZIP'));
      await settleOrFail(
        tester,
        done: () => find.textContaining(result).evaluate().isNotEmpty,
        what: result,
      );
      expect(server.downloadRequest, {
        'album': 'stube:photos:album:$albumUuid',
      });
      expect(
        server.requests
            .where((r) => r.path.contains('/downloads'))
            .map((r) => r.household),
        [homeId, homeId],
      );
      expect(
        offered,
        server.revokeDownload ? isEmpty : equals([NativeServer.zip]),
      );
      // Hub hands the file over under the name of this export.
      expect(
        names,
        everyElement(
          matches(
            RegExp(
              r'^(Hillside|Holiday) \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d\.zip$',
            ),
          ),
        ),
      );
      expect(
        phone.root.listSync().where((f) => f.path.contains('stube-save-')),
        isEmpty,
      );
      expect(launched, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
  }

  testWidgets('android_copy_unchanged', (tester) async {
    await openAlbums(tester, picker: const PlatformSaveDialog());
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    if (find.byTooltip('More actions').evaluate().isNotEmpty) {
      await tester.tap(find.byTooltip('More actions'));
      await idle(tester);
    }
    expect(find.text('Save ZIP to Files'), findsNothing);
    expect(server.downloadRequest, isNull);
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));

  testWidgets('hub_browses_owned_album_and_previews_still', (tester) async {
    await openAlbums(tester);
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    expect(
      server.requests
          .singleWhere(
            (r) => r.path == '/api/photos/v1/albums/$albumUuid/assets',
          )
          .household,
      homeId,
    );
    const album = '/app/photos/album/stube:photos:album:$albumUuid';
    expect(offers.last!.path, album);
    await tester.tap(find.byType(StubeMediaTile));
    await turnPage(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(
      offers.last!.path,
      startsWith('/app/photos/asset/stube:photos:asset:'),
    );
    await tester.tap(find.byTooltip('Back to album contents'));
    await turnPage(tester);
    expect(offers.last!.path, album);
    await tester.tap(find.byTooltip('Back to Albums'));
    await idle(tester);
    expect(offers.last!.path, '/app/photos/albums');
    expect(find.text('Hillside'), findsOneWidget);
    await tester.pageBack();
    await turnPage(tester);
    expect(offers.last!.path, '/app/photos');
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(
      server.requests.where((r) => r.path.endsWith('/albums')),
      hasLength(2),
      reason: 'read again on the way back from the photo',
    );
  });

  testWidgets('hub_denied_albums_show_no_contents', (tester) async {
    server.denyAlbums = true;
    await openAlbums(tester);
    expect(find.byType(StubeProblemView), findsOneWidget);
    expect(find.text('Hillside'), findsNothing);
    expect(
      find.descendant(
        of: find.byType(OwnerAlbumsSection),
        matching: find.byType(StubeMediaTile),
      ),
      findsNothing,
    );
    expect(find.byType(StubeMediaTile).hitTestable(), findsNothing);
  });

  Finder albumNameInput() => find.descendant(
    of: find.widgetWithText(TextField, 'Album name'),
    matching: find.byType(EditableText),
  );

  /// Opens Hillside, unless it is open, and its editor from the album's bar.
  Future<void> openEditor(WidgetTester tester) async {
    final edit = find.byTooltip('Edit album Hillside');
    if (find.byTooltip('Back to Albums').evaluate().isEmpty) {
      await tester.ensureVisible(find.text('Hillside'));
      await tester.pump();
      await tester.tap(find.text('Hillside'));
      await idle(tester);
    }
    if (edit.evaluate().isEmpty) {
      await tester.tap(find.byTooltip('More actions'));
      await idle(tester);
      await tester.tap(find.text('Edit album Hillside'));
    } else {
      await tester.tap(edit);
    }
    await idle(tester);
  }

  Future<void> editAlbum(WidgetTester tester) async {
    await openAlbums(tester);
    await openEditor(tester);
    expect(find.text('Hillside'), findsOneWidget);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      '  Summer  ',
    );
    await tester.pump();
  }

  Future<void> askRemoval(WidgetTester tester) async {
    await tester.tap(find.byTooltip('More actions'));
    await idle(tester);
    await tester.tap(find.text('Remove from album'));
    await idle(tester);
  }

  Future<void> confirmRemoval(WidgetTester tester) async {
    await openAlbums(tester);
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    await tester.tap(find.byType(StubeMediaTile));
    await turnPage(tester);
    await askRemoval(tester);
    expect(find.textContaining('Hillside'), findsOneWidget);
    expect(find.textContaining('stays in your library'), findsOneWidget);
    expect(server.removals, isEmpty);
  }

  /// The requests so far, but the one that reads the links for their row, which a return from an
  /// album sends as a photo in it may have been shared there.
  int askedButLinks() => server.requests
      .where((request) => request.path != '/api/v1/share-links')
      .length;

  Future<void> keyboardBackToAlbums(WidgetTester tester) async {
    final back = Focus.of(
      tester.element(
        find.byWidgetPredicate(
          (w) => w is StubeIcon && w.name == 'chevron-left',
        ),
      ),
    );
    back.requestFocus();
    await idle(tester);
    expect(back.hasPrimaryFocus, isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
  }

  testWidgets('album_keyboard_enter_escape', (tester) async {
    server.secondAlbum = true;
    await openAlbums(tester);
    await tester.enterText(find.byType(TextField), 'hill');
    await idle(tester);
    FocusNode focus(String label) => Focus.of(tester.element(find.text(label)));
    focus('Hillside').requestFocus();
    await idle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    expect(
      Focus.of(
        tester.element(
          find.byWidgetPredicate(
            (w) => w is StubeIcon && w.name == 'chevron-left',
          ),
        ),
      ).hasPrimaryFocus,
      isTrue,
    );
    final requests = askedButLinks();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsNothing);
    expect(find.text('Winter'), findsNothing);
    expect(focus('Hillside').hasPrimaryFocus, isTrue);
    expect(askedButLinks(), requests);
  });

  testWidgets('system_back_closes_the_album_before_the_albums_page', (
    tester,
  ) async {
    await openAlbums(tester);
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);

    await tester.binding.handlePopRoute();
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsNothing);
    expect(find.text('Hillside'), findsOneWidget);

    await tester.binding.handlePopRoute();
    await idle(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(OwnerAlbumsSection), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('album_back_restores_filtered_row', (tester) async {
    server.secondAlbum = true;
    await openAlbums(tester);
    await tester.enterText(find.byType(TextField), 'hill');
    await idle(tester);
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    final requests = askedButLinks();
    await keyboardBackToAlbums(tester);
    expect(find.text('Winter'), findsNothing);
    expect(askedButLinks(), requests);
    expect(
      Focus.of(tester.element(find.text('Hillside'))).hasPrimaryFocus,
      isTrue,
    );
  });

  for (final denied in [false, true]) {
    testWidgets(
      denied ? 'album_back_after_denial' : 'album_back_after_removal',
      (tester) async {
        await confirmRemoval(tester);
        await tester.tap(find.text('Remove'));
        await turnPage(tester);
        server.denyAlbums = denied;
        await keyboardBackToAlbums(tester);
        if (denied) {
          expect(find.text('Hillside'), findsNothing);
          expect(find.text('Retry'), findsOneWidget);
        } else {
          expect(find.text('0 items'), findsOneWidget);
          expect(
            Focus.of(tester.element(find.text('Hillside'))).hasPrimaryFocus,
            isTrue,
          );
        }
      },
    );
  }

  testWidgets('remove_from_album_confirmed_once', (tester) async {
    await confirmRemoval(tester);
    server.holdRemoval = Completer<void>();
    await tester.tap(find.text('Remove'));
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(find.text('Cancel'), findsNothing);
    expect(server.removals.single.body, {
      'assets': [photosAsset],
    });
    expect(server.removals.single.key, isNotEmpty);
    server.holdRemoval!.complete();
    await turnPage(tester);
    expect(find.text('Removed from Hillside'), findsOneWidget);
    expect(find.text('No photos in this album'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
    await tester.tap(find.byTooltip('Back to Albums'));
    await idle(tester);
    expect(find.text('0 items'), findsOneWidget);
  });

  for (final (name, denied) in [
    ('album_removal_keyboard_returns_to_albums', false),
    ('album_removal_denied_focuses_back', true),
  ]) {
    testWidgets(name, (tester) async {
      await confirmRemoval(tester);
      server.holdRemoval = Completer<void>();
      if (denied) server.removeStatus = 403;
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await idle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await idle(tester);
      expect(server.removals, hasLength(1));
      server.holdRemoval!.complete();
      await turnPage(tester);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(
        find.text(denied ? 'problem' : 'Removed from Hillside'),
        findsOneWidget,
      );
      expect(
        Focus.of(tester.element(find.byTooltip('Back to Albums'))).hasFocus,
        isTrue,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await idle(tester);
      expect(find.byTooltip('Back to Albums'), findsNothing);
      expect(find.text('Hillside'), findsOneWidget);
      expect(server.removals, hasLength(1));
    });
  }

  testWidgets('remove_from_album_cancel', (tester) async {
    await confirmRemoval(tester);
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(find.textContaining('stays in your library'), findsNothing);
    await tester.tap(find.byTooltip('Back to album contents'));
    await turnPage(tester);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(server.removals, isEmpty);
  });

  testWidgets('remove_from_album_denied', (tester) async {
    await confirmRemoval(tester);
    server.removeStatus = 403;
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(find.text('Removed from Hillside'), findsNothing);
    expect(find.bySemanticsLabel('Photo preview'), findsNothing);
    expect(server.removed, isFalse);
  });

  testWidgets('remove_from_album_skipped', (tester) async {
    await confirmRemoval(tester);
    server.skipRemoval = true;
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    expect(
      find.text('This photo is no longer available in this album.'),
      findsOneWidget,
    );
    expect(find.text('Removed from Hillside'), findsNothing);
    expect(find.byType(StubeMediaTile), findsNothing);
  });

  for (final leave in [false, true]) {
    testWidgets(
      leave
          ? 'album_remove_failure_respects_moved_focus'
          : 'album_remove_failure_focuses_cancel',
      (tester) async {
        await confirmRemoval(tester);
        server.holdRemoval = Completer<void>();
        server.removeStatus = 503;
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await idle(tester);
        expect(Focus.of(tester.element(find.text('Remove'))).hasFocus, isTrue);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await idle(tester);
        expect(server.removals, hasLength(1));
        if (leave) {
          final pending = FocusManager.instance.primaryFocus;
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
          await idle(tester);
          expect(FocusManager.instance.primaryFocus, isNotNull);
          expect(FocusManager.instance.primaryFocus, isNot(same(pending)));
        }
        final before = FocusManager.instance.primaryFocus;
        server.holdRemoval!.complete();
        await idle(tester);
        expect(find.text('problem'), findsOneWidget);
        if (leave) {
          expect(FocusManager.instance.primaryFocus, same(before));
        } else {
          expect(
            Focus.of(tester.element(find.text('Cancel'))).hasFocus,
            isTrue,
          );
          await tester.sendKeyEvent(LogicalKeyboardKey.escape);
          await idle(tester);
          expect(find.textContaining('stays in your library'), findsNothing);
        }
        expect(server.removals, hasLength(1));
        expect(server.removed, isFalse);
      },
    );
  }

  testWidgets('remove_from_album_motion_retry', (tester) async {
    server.motionPhoto = true;
    await confirmRemoval(tester);
    expect(find.textContaining('paired clip'), findsOneWidget);
    server.removeStatus = 503;
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(server.removed, isFalse);
    server.removeStatus = null;
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    expect(find.text('Removed from Hillside'), findsOneWidget);
    expect(server.removals, hasLength(2));
    expect(server.requests.where((r) => r.method == 'DELETE'), isEmpty);
  });

  testWidgets('remove_from_album_retired', (tester) async {
    await confirmRemoval(tester);
    server.holdRemoval = Completer<void>();
    await tester.tap(find.text('Remove'));
    await turnPage(tester);
    expect(server.removals, hasLength(1));
    await turnOffPhotos(tester);
    server.holdRemoval!.complete();
    await turnPage(tester);
    expect(find.text('Removed from Hillside'), findsNothing);
    expect(inBar('Photos'), findsNothing);
  });

  testWidgets('photo_info_retired', (tester) async {
    server.holdInfo = Completer<void>();
    await photoInfo(tester);
    await turnOffPhotos(tester);
    server.holdInfo!.complete();
    await idle(tester);
    expect(find.text('Harbour.jpg'), findsNothing);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
  });

  Future<void> selectPhotos(
    WidgetTester tester, {
    int count = 2,
    PlatformSaveDialog? picker,
  }) async {
    server.preview = preview;
    server.libraryIds = [
      for (var i = 0; i < count; i++)
        '${photosAsset.substring(0, photosAsset.length - 1)}${i.toRadixString(16)}',
    ];
    await open(
      tester,
      nativeModules: picker == null
          ? hubNativeModules
          : hubModulesFor(registry, saveDialog: picker),
    );
    await openPhotos(tester);
    await tester.tap(find.text('Select'));
    await idle(tester);
    for (final id in server.libraryIds) {
      final tile = find.byKey(ValueKey('photos-library-item-$id'));
      await tester.ensureVisible(tile);
      await tester.tap(tile);
      await tester.pump();
    }
    expect(find.text('$count selected'), findsOneWidget);
  }

  for (final (name, result, planned, accepted) in [
    ('hub_selection_zip_only_chosen_items', 'ZIP saved', 2, true),
    ('hub_selection_cancel_cleans_scratch', 'Save cancelled', 2, false),
    ('hub_selection_denied', 'Could not save', 1, false),
  ]) {
    testWidgets(name, (tester) async {
      server.downloadItems = planned;
      final offered = <List<int>>[];
      final picker = PlatformSaveDialog(
        cacheDirectory: () async => phone.root,
        showDialog: (params) async {
          offered.add(File(params.sourceFilePath!).readAsBytesSync());
          return accepted ? 'saved' : null;
        },
      );
      await selectPhotos(tester, count: 3, picker: picker);
      final ids = server.libraryIds;
      await tester.tap(find.byKey(ValueKey('photos-library-item-${ids[1]}')));
      await idle(tester);
      await tester.tap(find.text('Save ZIP'));
      await idle(tester);
      expect(find.textContaining('location'), findsOneWidget);
      expect(server.downloadRequest, isNull);
      await tester.tap(find.text('Prepare ZIP'));
      await settleOrFail(
        tester,
        done: () => find.textContaining(result).evaluate().isNotEmpty,
        what: result,
      );
      expect(server.downloadRequest, {
        'assets': [ids.first, ids.last],
      });
      expect(
        server.requests
            .where((r) => r.path.contains('/downloads'))
            .map((r) => (r.method, r.household)),
        [('POST', homeId), if (planned == 2) ('GET', homeId)],
      );
      expect(offered, planned == 2 ? equals([NativeServer.zip]) : isEmpty);
      expect(
        phone.root.listSync().where((f) => f.path.contains('stube-save-')),
        isEmpty,
      );
      expect(launched, isEmpty);
      if (!accepted) {
        expect(find.textContaining('ZIP saved'), findsNothing);
        await tester.tap(find.text('Done'));
        await idle(tester);
        expect(find.text('2 selected'), findsOneWidget);
      }
    }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
  }

  for (final (name, selection, result) in [
    ('mac_review_then_save', false, 'ZIP saved'),
    ('mac_save_complete_only', false, 'ZIP saved'),
    ('mac_save_selection', true, 'ZIP saved'),
    ('mac_save_cancel_and_revocation', false, 'Save cancelled'),
    ('mac_save_denied', false, 'Could not save'),
    ('mac_save_stale_session', false, 'retired'),
  ]) {
    testWidgets(name, (tester) async {
      const channel = MethodChannel('dev.stube.general/photosArchive');
      final messenger = tester.binding.defaultBinaryMessenger;
      File? staged;
      final release = Completer<void>();
      final authorized = <bool>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'save');
        final sent = call.arguments! as Map;
        expect(
          sent['message'],
          'Choose a new ZIP filename. Hub keeps existing files.',
        );
        final file = staged = File(sent['path'] as String);
        // The save panel offers this name.
        expect(
          file.uri.pathSegments.last,
          matches(RegExp(r' \d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d\.zip$')),
        );
        expect(file.readAsBytesSync(), NativeServer.zip);
        if (result == 'Save cancelled') return false;
        final other = await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(const MethodCall('current', 'other')),
          null,
        );
        expect(channel.codec.decodeEnvelope(other!), isFalse);
        if (result == 'retired') await release.future;
        final answer = await messenger.handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(MethodCall('current', file.path)),
          null,
        );
        final current = channel.codec.decodeEnvelope(answer!) as bool;
        authorized.add(current);
        return current;
      });
      server.revokeDownload = name == 'mac_save_denied';
      if (selection) {
        server.downloadItems = 2;
        await selectPhotos(tester, picker: const PlatformSaveDialog());
      } else {
        if (name == 'mac_review_then_save') {
          await review(tester);
          tester.view.physicalSize = const Size(1280, 800);
          await idle(tester);
          await confirmReview(tester);
          expect(staged, isNull);
        } else {
          await openAlbums(tester);
          await tester.tap(find.text('Hillside'));
          await idle(tester);
        }
        await tester.tap(find.byTooltip('More actions'));
        await idle(tester);
      }
      await tester.tap(find.text(selection ? 'Save ZIP' : 'Save ZIP…'));
      await idle(tester);
      expect(find.textContaining('location'), findsOneWidget);
      await tester.tap(find.text('Prepare ZIP'));
      if (result == 'retired') {
        await settleOrFail(
          tester,
          done: () => staged != null,
          what: 'pending panel',
        );
        await tester.pumpWidget(const SizedBox.shrink());
        release.complete();
        await settleOrFail(
          tester,
          done: () => !staged!.parent.existsSync(),
          what: 'cleanup',
        );
        expect(authorized, [false]);
        return;
      }
      await settleOrFail(
        tester,
        done: () => find.textContaining(result).evaluate().isNotEmpty,
        what: result,
      );
      expect(authorized, result == 'ZIP saved' ? [true] : isEmpty);
      expect(staged == null, server.revokeDownload);
      expect(staged?.parent.existsSync(), isNot(true));
      expect(launched, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  Future<void> chooseDestination(WidgetTester tester) async {
    await tester.tap(find.text('Add to album'));
    await idle(tester);
  }

  Future<void> newDestination(WidgetTester tester) async {
    await chooseDestination(tester);
    await tester.tap(find.text('New album'));
    await idle(tester);
    await tester.enterText(albumNameInput(), 'Summer');
    await tester.pump();
    await tester.tap(find.text('Create and add'));
    await idle(tester);
  }

  testWidgets('photos_voiceover_announces_selection_count', (tester) async {
    await selectPhotos(tester);
    final tile = find.byKey(
      ValueKey('photos-library-item-${server.libraryIds.first}'),
    );

    void checkCount(int count) {
      final label = '$count selected';
      final node = tester.getSemantics(find.text(label));
      expect(node.label, label);
      expect(node.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
    }

    Future<void> toggle() async {
      final node = tester.getSemantics(tile);
      expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
      tester.binding.renderViews.first.owner!.semanticsOwner!.performAction(
        node.id,
        SemanticsAction.tap,
      );
      await idle(tester);
    }

    checkCount(2);
    tester.view.physicalSize = const Size(1024, 768);
    await idle(tester);
    checkCount(2);
    final selected = tester.getSemantics(tile).getSemanticsData();
    expect(selected.flagsCollection.isSelected, Tristate.isTrue);
    expect(selected.label, startsWith('Deselect photo, '));
    await toggle();
    checkCount(1);
    tester.view.physicalSize = const Size(390, 844);
    await idle(tester);
    final cleared = tester.getSemantics(tile).getSemanticsData();
    expect(cleared.flagsCollection.isSelected, Tristate.isFalse);
    expect(cleared.label, selected.label.replaceFirst('Deselect', 'Select'));
    await toggle();
    checkCount(2);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
  });

  testWidgets('create_album_from_selection', (tester) async {
    server.emptyAlbums = true;
    await selectPhotos(tester, count: 12);
    await newDestination(tester);
    expect(server.creates.single.body, {'title': 'Summer'});
    expect(server.additions.single.body, {'assets': server.libraryIds});
    expect(find.text('Added 12 photos to Summer'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await idle(tester);
    expect(find.text('Summer'), findsOneWidget);
  });

  testWidgets('selection_partial_retry', (tester) async {
    await selectPhotos(tester);
    server.unavailableAsset = server.libraryIds.last;
    await newDestination(tester);
    expect(
      find.text('Added 1 of 2 photos to Summer. 1 unavailable.'),
      findsOneWidget,
    );
    server.existingAsset = server.libraryIds.first;
    server.unavailableAsset = null;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(1));
    expect(server.additions, hasLength(2));
    // One of them was already there.
    expect(find.text('2 photos are now in Summer'), findsOneWidget);
  });

  testWidgets('selection_denied', (tester) async {
    await selectPhotos(tester);
    await chooseDestination(tester);
    server.addStatus = 403;
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(find.text('Added 2 photos to Hillside'), findsNothing);
  });

  testWidgets('selection_back_preserves_checked_photos', (tester) async {
    await selectPhotos(tester);
    await chooseDestination(tester);
    await tester.tap(find.byTooltip('Back'));
    await idle(tester);
    expect(find.text('2 selected'), findsOneWidget);
    await tester.tap(find.byType(StubeMediaTile).first);
    await tester.pump();
    expect(find.text('1 selected'), findsOneWidget);
    await chooseDestination(tester);
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(server.additions.single.body, {
      'assets': [server.libraryIds.last],
    });
  });

  testWidgets('selection_cancel', (tester) async {
    await selectPhotos(tester);
    await tester.tap(find.byTooltip('Cancel'));
    await idle(tester);
    expect(find.text('Select'), findsOneWidget);
    expect(server.additions, isEmpty);
    expect(server.creates, isEmpty);
  });

  testWidgets('selection_retired', (tester) async {
    await selectPhotos(tester);
    server.holdCreate = Completer<void>();
    await newDestination(tester);
    expect(server.creates, hasLength(1));
    await turnOffPhotos(tester);
    server.holdCreate!.complete();
    await idle(tester);
    expect(server.additions, isEmpty);
  });

  Future<void> pickAlbum(WidgetTester tester, {int expectedRows = 1}) async {
    server.preview = preview;
    await open(tester);
    await previewPhoto(tester);
    await settle(
      tester,
      done: () => find.byTooltip('Add to album').evaluate().isNotEmpty,
    );
    await tester.tap(find.byTooltip('Add to album'));
    await idle(tester);
    // The picker lists own albums and the shared ones it may add to.
    expect(server.albumFilter, 'shared');
    expect(
      find.text(server.emptyAlbums ? 'No albums yet' : 'Hillside'),
      findsNWidgets(expectedRows),
    );
    expect(find.byTooltip('Edit album Hillside'), findsNothing);
    expect(server.additions, isEmpty);
  }

  Future<void> startAlbum(WidgetTester tester) async {
    await pickAlbum(tester);
    await tester.tap(find.text('New album'));
    await idle(tester);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      '  Summer  ',
    );
    await tester.pump();
    expect(server.creates, isEmpty);
  }

  Future<void> startEmptyAlbum(WidgetTester tester) async {
    server.emptyAlbums = true;
    await openAlbums(tester);
    await tester.tap(find.text('New album'));
    await idle(tester);
    expect(find.text('Create and add'), findsNothing);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      '  Summer  ',
    );
    await tester.pump();
    expect(server.creates, isEmpty);
  }

  testWidgets('album_editor_returns_to_new', (tester) async {
    await startAlbum(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(Focus.of(tester.element(find.text('New album'))).hasFocus, isTrue);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    expect(find.widgetWithText(TextField, 'Album name'), findsOneWidget);
    expect(server.creates, isEmpty);
  });

  for (final (name, leave, denied) in [
    ('album_editor_returns_to_rename', false, false),
    ('album_editor_keeps_moved_focus', true, false),
    ('album_editor_denied_refresh', false, true),
  ]) {
    testWidgets(name, (tester) async {
      await editAlbum(tester);
      server.holdAlbums = Completer<void>();
      server.denyAlbums = denied;
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await idle(tester);
      expect(find.text('Loading albums'), findsOneWidget);
      final pending = FocusManager.instance.primaryFocus;
      if (leave) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await idle(tester);
        expect(FocusManager.instance.primaryFocus, isNot(same(pending)));
      }
      final before = FocusManager.instance.primaryFocus;
      server.holdAlbums!.complete();
      await idle(tester);
      if (denied) {
        expect(find.byTooltip('Edit album Summer'), findsNothing);
        expect(find.text('Retry'), findsOneWidget);
      } else if (leave) {
        expect(FocusManager.instance.primaryFocus, same(before));
      } else {
        // Focus is back on the renamed album's card.
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await idle(tester);
        expect(find.byTooltip('Back to Albums'), findsOneWidget);
        expect(find.text('Summer'), findsOneWidget);
      }
      expect(server.patches, hasLength(1));
    });
  }

  testWidgets('album_name_done_creates', (tester) async {
    server.emptyAlbums = true;
    await openAlbums(tester);
    await tester.tap(find.text('New album'));
    await idle(tester);
    expect(
      tester.widget<EditableText>(albumNameInput()).focusNode.hasFocus,
      isTrue,
    );
    tester.testTextInput.enterText('  Summer  ');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await idle(tester);
    expect(server.creates.single.body, {'title': 'Summer'});
    expect(server.additions, isEmpty);
    expect(find.text('Summer'), findsOneWidget);
  });

  testWidgets('album_name_done_respects_rename_validation', (tester) async {
    await editAlbum(tester);
    for (final name in ['  ', 'Hillside', 'x' * 201, 'Spring']) {
      expect(server.patches, isEmpty);
      await tester.enterText(
        find.widgetWithText(TextField, 'Album name'),
        name,
      );
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await idle(tester);
    }
    expect(server.patches.single.body, {'title': 'Spring'});
    expect(server.patches.single.match, '"3"');
  });

  testWidgets('album_name_done_denied', (tester) async {
    await editAlbum(tester);
    server.renameStatus = 403;
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(server.albumTitle, 'Hillside');
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Cancel'), findsOneWidget);
  });

  testWidgets('album_name_escape_keeps_picker', (tester) async {
    await startAlbum(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.byType(TextField), findsNothing);
    expect(find.text('Hillside'), findsOneWidget);
    expect(server.creates, isEmpty);
    expect(server.additions, isEmpty);
  });

  testWidgets('album_name_escape_during_create', (tester) async {
    await startAlbum(tester);
    server.holdCreate = Completer<void>();
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await idle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(server.creates, hasLength(1));
    server.holdCreate!.complete();
    await idle(tester);
    expect(find.text('Added to Summer'), findsOneWidget);
    expect(server.additions, hasLength(1));
  });

  testWidgets('new_album_description_retry', (tester) async {
    await startEmptyAlbum(tester);
    final field = find.widgetWithText(TextField, 'Description');
    await tester.enterText(field, 'x' * 2001);
    await tester.pump();
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Create'))
          .onPressed,
      isNull,
    );
    await tester.enterText(field, 'Mountain trip');
    await tester.pump();
    server.lostCreates = 2;
    await tester.tap(find.text('Create'));
    await idle(tester);
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(3));
    expect(server.creates.map((r) => r.key).toSet().single, isNotEmpty);
    for (final request in server.creates) {
      expect(request.body, {'title': 'Summer', 'description': 'Mountain trip'});
    }
    expect(find.textContaining('Mountain trip'), findsOneWidget);
    expect(server.additions, isEmpty);
  });

  for (final denied in [true, false]) {
    testWidgets(
      denied ? 'new_album_description_denied' : 'new_album_description_changed',
      (tester) async {
        await startAlbum(tester);
        final field = find.widgetWithText(TextField, 'Description');
        await tester.enterText(field, 'Mountain trip');
        await tester.pump();
        if (denied) {
          server.createStatus = 403;
        } else {
          server.lostCreates = 2;
        }
        await tester.tap(find.text('Create and add'));
        await idle(tester);
        expect(server.additions, isEmpty);
        expect(server.creates.first.body['description'], 'Mountain trip');
        if (denied) {
          expect(find.text('problem'), findsOneWidget);
          return;
        }
        await tester.enterText(field, 'Beach trip');
        await tester.pump();
        await tester.tap(find.text('Create and add'));
        await idle(tester);
        expect(server.creates.last.key, isNot(server.creates.first.key));
        expect(server.creates.last.body['description'], 'Beach trip');
        expect(server.additions, hasLength(1));
      },
    );
  }

  testWidgets('empty_album_from_albums', (tester) async {
    await startEmptyAlbum(tester);
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(server.creates, isEmpty);
    await tester.tap(find.text('New album'));
    await idle(tester);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      '  Summer  ',
    );
    await tester.pump();
    await tester.tap(find.text('Create'));
    await tester.tap(find.text('Create'));
    await idle(tester);
    expect(server.creates.single.body, {'title': 'Summer'});
    expect(server.creates.single.key, isNotEmpty);
    expect(server.additions, isEmpty);
    expect(find.text('Summer'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
  });

  testWidgets('empty_album_denied', (tester) async {
    await startEmptyAlbum(tester);
    server.createStatus = 403;
    await tester.tap(find.text('Create'));
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(find.widgetWithText(TextField, 'Album name'), findsOneWidget);
    expect(server.additions, isEmpty);
  });

  testWidgets('empty_album_retries_same_creation', (tester) async {
    await startEmptyAlbum(tester);
    server.lostCreates = 2;
    await tester.tap(find.text('Create'));
    await idle(tester);
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(3));
    expect(server.creates.map((r) => r.key).toSet().single, isNotEmpty);
    expect(server.additions, isEmpty);
    expect(find.text('Summer'), findsOneWidget);
  });

  testWidgets('create_album_from_still', (tester) async {
    server.emptyAlbums = true;
    await startAlbum(tester);
    await tester.tap(find.text('Create and add'));
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(server.creates.single.body, {'title': 'Summer'});
    expect(server.creates.single.key, isNotEmpty);
    expect(server.additions.single.body, {
      'assets': [photosAsset],
    });
    expect(server.count('/api/photos/v1/albums/$newAlbumUuid/assets'), 1);
    expect(find.text('Added to Summer'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await idle(tester);
    expect(find.text('Summer'), findsOneWidget);
  });

  testWidgets('album_create_retry_creates_one', (tester) async {
    await startAlbum(tester);
    server.lostCreates = 2;
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(server.additions, isEmpty);
    expect(server.creates, hasLength(2));
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(3));
    expect(server.creates.map((r) => r.key).toSet().single, isNotEmpty);
    expect(server.additions, hasLength(1));
    expect(find.text('Added to Summer'), findsOneWidget);
  });

  Future<void> expireAlbumDeadline(WidgetTester tester) async {
    final picker = tester.widget<OwnerAlbumsSection>(
      find.byType(OwnerAlbumsSection),
    );
    expect(picker.retryDeadline(picker.session), isNotNull);
    picker.onRetryAfter(picker.session, DateTime.utc(2000));
    await tester.pump(const Duration(seconds: 1));
    await idle(tester);
  }

  testWidgets('album_create_preserves_key_across_rate_limit', (tester) async {
    await startAlbum(tester);
    server.lostCreates = 2;
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    server.createStatus = 429;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    server.createStatus = null;
    await expireAlbumDeadline(tester);
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(4));
    expect(server.creates.map((r) => r.key).toSet().single, isNotEmpty);
    expect(find.text('Added to Summer'), findsOneWidget);
  });

  for (final (name, leave) in [
    ('album_create_refreshes_after_rate_limit', false),
    ('album_create_keeps_moved_focus_after_rate_limit', true),
  ]) {
    testWidgets(name, (tester) async {
      server.emptyAlbums = true;
      await startAlbum(tester);
      server.addStatus = 429;
      await tester.tap(find.text('Create and add'));
      await idle(tester);
      await tester.tap(find.text('Done'));
      await idle(tester);
      // Own albums, then the shared ones the picker may add to.
      expect(server.count('/api/photos/v1/albums'), 3);
      final pending = FocusManager.instance.primaryFocus;
      if (leave) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await idle(tester);
        expect(FocusManager.instance.primaryFocus, isNot(same(pending)));
      }
      final before = FocusManager.instance.primaryFocus;
      await expireAlbumDeadline(tester);
      if (leave) {
        expect(FocusManager.instance.primaryFocus, same(before));
      } else {
        expect(
          Focus.of(tester.element(find.text('New album'))).hasFocus,
          isTrue,
        );
      }
      expect(server.count('/api/photos/v1/albums'), 5);
      expect(find.text('Summer'), findsOneWidget);
      expect(server.creates, hasLength(1));
      expect(server.additions, hasLength(1));
    });
  }

  testWidgets('album_create_retry_only_adds', (tester) async {
    await startAlbum(tester);
    server.skipAddition = 'forbidden';
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(find.textContaining('Created Summer'), findsOneWidget);
    expect(find.text('Added to Summer'), findsNothing);
    server.skipAddition = null;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(server.creates, hasLength(1));
    expect(server.count('/api/photos/v1/albums/$newAlbumUuid/assets'), 2);
    expect(find.text('Added to Summer'), findsOneWidget);
  });

  testWidgets('album_create_denied', (tester) async {
    await startAlbum(tester);
    server.createStatus = 403;
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(server.additions, isEmpty);
  });

  testWidgets('album_create_cancel', (tester) async {
    await startAlbum(tester);
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(server.creates, isEmpty);
    expect(server.additions, isEmpty);
    expect(find.text('Hillside'), findsOneWidget);
  });

  testWidgets('retiring_photos_discards_late_create', (tester) async {
    await startAlbum(tester);
    server.holdCreate = Completer<void>();
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(server.creates, hasLength(1));
    await turnOffPhotos(tester);
    server.holdCreate!.complete();
    await idle(tester);
    expect(server.additions, isEmpty);
    expect(find.text('Added to Summer'), findsNothing);
  });

  for (final (name, picker) in [
    ('album_filter_escape_before_back', true),
    ('album_filter_escape_keeps_list_focus', false),
  ]) {
    testWidgets(name, (tester) async {
      server.secondAlbum = true;
      if (picker) {
        await pickAlbum(tester);
      } else {
        await openAlbums(tester);
      }
      final requests = server.requests.length;
      await tester.enterText(find.byType(TextField), 'win');
      await tester.pump();
      expect(find.text('Hillside'), findsNothing);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await idle(tester);
      expect(find.text('Hillside'), findsOneWidget);
      expect(find.text('Winter'), findsOneWidget);
      expect(find.byTooltip('Clear search'), findsNothing);
      expect(
        tester
            .widget<EditableText>(find.byType(EditableText))
            .focusNode
            .hasFocus,
        isTrue,
      );
      expect(server.requests, hasLength(requests));
      if (picker) {
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await idle(tester);
        expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      }
      expect(server.additions, isEmpty);
      expect(server.creates, isEmpty);
    });
  }

  for (final (name, picker) in [
    ('album_escape_from_add', true),
    ('album_escape_from_rename', false),
  ]) {
    testWidgets(name, (tester) async {
      server.secondAlbum = true;
      if (picker) {
        await pickAlbum(tester);
      } else {
        await openAlbums(tester);
      }
      final requests = server.requests.length;
      await tester.enterText(find.byType(TextField), 'win');
      await idle(tester);
      expect(find.text('Hillside'), findsNothing);
      // The picker's row has its own button; a card is one itself.
      final action = picker
          ? find.descendant(
              of: find.widgetWithText(ListTile, 'Winter'),
              matching: find.text('Add'),
            )
          : find.descendant(
              of: find.widgetWithText(PhotosAlbumCard, 'Winter'),
              matching: find.text('Winter'),
            );
      final button = Focus.of(tester.element(action));
      button.requestFocus();
      await idle(tester);
      expect(button.hasPrimaryFocus, isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await idle(tester);
      expect(find.text('Hillside'), findsOneWidget);
      expect(Focus.of(tester.element(action)).hasPrimaryFocus, isTrue);
      expect(server.requests, hasLength(requests));
      expect(server.additions, isEmpty);
      if (picker) {
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await idle(tester);
        expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
      }
    });
  }

  testWidgets('album_filter_suggests_name', (tester) async {
    server.secondAlbum = true;
    await pickAlbum(tester);
    await tester.enterText(find.byType(TextField), '  Summer Trip  ');
    await tester.pump();
    await tester.tap(find.text('New album'));
    await idle(tester);
    expect(find.text('Summer Trip'), findsOneWidget);
    expect(
      tester.widget<EditableText>(albumNameInput()).focusNode.hasFocus,
      isTrue,
    );
    expect(server.creates, isEmpty);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.text('  Summer Trip  '), findsOneWidget);
    expect(server.creates, isEmpty);
    await tester.tap(find.text('New album'));
    await idle(tester);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      'Summer Trip 2026',
    );
    await tester.pump();
    await tester.tap(find.text('Create and add'));
    await idle(tester);
    expect(server.creates.single.body, {'title': 'Summer Trip 2026'});
    expect(server.additions, hasLength(1));
    expect(server.count('/api/photos/v1/albums/$newAlbumUuid/assets'), 1);
    expect(find.text('Added to Summer Trip 2026'), findsOneWidget);
  });

  testWidgets('album_filter_suggestion_denied', (tester) async {
    server.secondAlbum = true;
    await openAlbums(tester);
    await tester.enterText(find.byType(TextField), 'Summer Trip');
    await tester.pump();
    await tester.tap(find.text('New album'));
    await idle(tester);
    expect(server.creates, isEmpty);
    server.createStatus = 403;
    await tester.tap(find.text('Create'));
    await idle(tester);
    expect(server.creates.single.body, {'title': 'Summer Trip'});
    expect(find.text('problem'), findsOneWidget);
    expect(server.additions, isEmpty);
  });

  testWidgets('album_description_distinguishes_destinations', (tester) async {
    server.secondAlbum = true;
    server.secondAlbumTitle = 'Hillside';
    server.albumDescription = '  Summer hike  ';
    await pickAlbum(tester, expectedRows: 2);
    expect(find.text('Summer hike'), findsOneWidget);
    expect(server.additions, isEmpty);
    await tester.tap(find.bySemanticsLabel('Add to Hillside, Summer hike'));
    await idle(tester);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 1);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 0);
  });

  testWidgets('album_description_filter_targets_id', (tester) async {
    server.secondAlbum = true;
    server.secondAlbumTitle = 'Hillside';
    server.albumDescription = 'Summer hike';
    await pickAlbum(tester, expectedRows: 2);
    final requests = server.requests.length;
    await tester.enterText(find.byType(TextField), '  HiKe  ');
    await idle(tester);
    expect(find.text('Hillside'), findsOneWidget);
    expect(server.requests, hasLength(requests));
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 1);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 0);
  });

  testWidgets('album_description_match_keeps_new_name_blank', (tester) async {
    server.secondAlbum = true;
    server.albumDescription = 'Summer hike';
    await openAlbums(tester);
    await tester.enterText(find.byType(TextField), 'hike');
    await idle(tester);
    await tester.tap(find.text('New album'));
    await idle(tester);
    expect(
      tester.widget<EditableText>(albumNameInput()).controller.text,
      isEmpty,
    );
    expect(server.creates, isEmpty);
  });

  for (final denied in [false, true]) {
    testWidgets(
      denied
          ? 'album_description_hidden_after_contents_denial'
          : 'album_description_expands_locally',
      (tester) async {
        const description = 'First day\nSecond day\nHike to the summit';
        server.albumDescription = description;
        server.removed = !denied;
        await openAlbums(tester);
        await tester.tap(find.text('Hillside'));
        await idle(tester);
        expect(tester.widget<Text>(find.text(description)).maxLines, 2);
        final requests = server.requests.length;
        await tester.tap(find.text('More'));
        await idle(tester);
        expect(tester.widget<Text>(find.text(description)).maxLines, isNull);
        expect(server.requests, hasLength(requests));
        if (denied) {
          server.denyAlbumContents = true;
          await chooseAlbumAction(tester, 'Refresh album contents');
          await idle(tester);
          expect(find.text('problem'), findsOneWidget);
          expect(find.text('More'), findsNothing);
        } else {
          expect(find.text('No photos in this album'), findsOneWidget);
          await tester.tap(find.text('Less'));
          await idle(tester);
          expect(server.requests, hasLength(requests));
        }
        if (denied) {
          expect(find.text(description), findsNothing);
        } else {
          expect(tester.widget<Text>(find.text(description)).maxLines, 2);
        }
        expect(find.text('Less'), findsNothing);
      },
    );
  }

  testWidgets('album_description_clears_after_denial', (tester) async {
    server.secondAlbum = true;
    server.albumDescription = 'Summer hike';
    await openAlbums(tester);
    await tester.enterText(find.byType(TextField), 'hike');
    await idle(tester);
    expect(find.text('Winter'), findsNothing);
    expect(find.textContaining('Summer hike'), findsOneWidget);
    server.denyAlbums = true;
    await chooseRefreshAlbums(tester);
    await idle(tester);
    expect(find.textContaining('Summer hike'), findsNothing);
    expect(find.text('Retry'), findsOneWidget);
  });

  testWidgets('album_sort_adds_to_visible_row', (tester) async {
    server.secondAlbum = true;
    await pickAlbum(tester);
    final requests = server.requests.length;
    await tester.tap(find.byTooltip('Sort albums by name'));
    await idle(tester);
    expect(server.requests, hasLength(requests));
    expect(
      tester.getTopLeft(find.text('Hillside')).dy,
      lessThan(tester.getTopLeft(find.text('Winter')).dy),
    );
    await tester.tap(find.text('Add').first);
    await idle(tester);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 1);
    expect(find.text('Added to Hillside'), findsOneWidget);
  });

  testWidgets('album_filter_targets_visible_album', (tester) async {
    server.secondAlbum = true;
    await pickAlbum(tester);
    await tester.enterText(find.byType(TextField), 'win');
    await tester.pump();
    expect(find.text('Hillside'), findsNothing);
    expect(server.additions, isEmpty);
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 1);
    expect(find.text('Added to Winter'), findsOneWidget);
  });

  for (final (name, openList) in [
    ('album_find_list', openAlbums),
    ('album_find_picker', pickAlbum),
  ]) {
    testWidgets(name, (tester) async {
      server.secondAlbum = true;
      await openList(tester);
      final requests = server.requests.length;
      await findPhotos(tester, LogicalKeyboardKey.controlLeft);
      final field = tester.widget<EditableText>(find.byType(EditableText));
      expect(field.focusNode.hasFocus, isTrue);
      await tester.enterText(find.byType(TextField), 'win');
      await tester.pump();
      // The picker keeps its sort button.
      if (openList == pickAlbum) {
        await tester.tap(find.byTooltip('Sort albums by name'));
      } else {
        await sortAlbums(tester, 'Name');
      }
      await idle(tester);
      await findPhotos(tester, LogicalKeyboardKey.metaLeft);
      expect(field.focusNode.hasFocus, isTrue);
      expect(
        field.controller.selection.textInside(field.controller.text),
        'win',
      );
      expect(find.text('Hillside'), findsNothing);
      expect(server.requests, hasLength(requests));
      expect(server.additions, isEmpty);
    });
  }

  testWidgets('album_filter_go_opens_one_match', (tester) async {
    server.secondAlbum = true;
    server.albumDescription = 'Summer hike';
    await openAlbums(tester);
    final field = find.byType(TextField);
    final requests = server.requests.length;
    for (final query in ['  ', 'i', 'missing']) {
      await tester.enterText(field, query);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await idle(tester);
      expect(find.byTooltip('Back to Albums'), findsNothing);
    }
    await tester.enterText(field, '  HiKe  ');
    await tester.pump();
    expect(server.requests, hasLength(requests));
    expect(tester.widget<TextField>(field).textInputAction, TextInputAction.go);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await idle(tester);
    expect(server.count('/api/photos/v1/albums/$albumUuid/assets'), 1);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 0);
    await tester.tap(find.byTooltip('Back to Albums'));
    await idle(tester);
    expect(tester.widget<TextField>(field).controller!.text, '  HiKe  ');
    expect(find.text('Winter'), findsNothing);
  });

  testWidgets('album_filter_go_never_adds', (tester) async {
    server.secondAlbum = true;
    await pickAlbum(tester);
    await tester.enterText(find.byType(TextField), 'win');
    await tester.pump();
    final requests = server.requests.length;
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await idle(tester);
    expect(server.requests, hasLength(requests));
    expect(server.additions, isEmpty);
    expect(find.text('Add'), findsOneWidget);
  });

  testWidgets('album_filter_clears_after_denial', (tester) async {
    server.secondAlbum = true;
    await openAlbums(tester);
    await sortAlbums(tester, 'Name');
    await idle(tester);
    await tester.enterText(find.byType(TextField), 'win');
    await tester.pump();
    final submit = tester
        .widget<TextField>(find.byType(TextField))
        .onSubmitted!;
    server.denyAlbums = true;
    await chooseRefreshAlbums(tester);
    await idle(tester);
    expect(find.text('Winter'), findsNothing);
    expect(find.byType(TextField), findsNothing);
    submit('win');
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsNothing);
    expect(server.count('/api/photos/v1/albums/$winterAlbumUuid/assets'), 0);
    server.denyAlbums = false;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Winter'), findsOneWidget);
    expect(find.text('win'), findsNothing);
    expect(find.text('Sort: Recent'), findsOneWidget);
  });

  testWidgets('add_to_album_posts_once', (tester) async {
    await pickAlbum(tester);
    server.holdAdd = Completer<void>();
    await tester.tap(find.text('Add'));
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(server.additions.single.key, isNotEmpty);
    expect(server.additions.single.body, {
      'assets': [photosAsset],
    });
    server.holdAdd!.complete();
    await idle(tester);
    expect(find.text('Added to Hillside'), findsOneWidget);
    await tester.pageBack();
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  });

  testWidgets('add_to_album_cancel', (tester) async {
    await pickAlbum(tester);
    await tester.binding.handlePopRoute();
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(server.additions, isEmpty);
  });

  testWidgets('add_to_album_denied', (tester) async {
    await pickAlbum(tester);
    server.addStatus = 403;
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(find.text('Added to Hillside'), findsNothing);
  });

  for (final reason in ['already-present', 'not-found', 'forbidden']) {
    testWidgets('add_to_album_skipped $reason', (tester) async {
      await pickAlbum(tester);
      server.skipAddition = reason;
      await tester.tap(find.text('Add'));
      await idle(tester);
      expect(
        find.text(
          reason == 'already-present'
              ? 'Already in Hillside'
              : 'Could not add this photo.',
        ),
        findsOneWidget,
      );
      expect(find.text('Added to Hillside'), findsNothing);
    });
  }

  testWidgets('add_to_album_retired', (tester) async {
    await pickAlbum(tester);
    server.holdAdd = Completer<void>();
    await tester.tap(find.text('Add'));
    await idle(tester);
    expect(server.additions, hasLength(1));
    await turnOffPhotos(tester);
    server.holdAdd!.complete();
    await idle(tester);
    expect(find.text('Added to Hillside'), findsNothing);
    expect(find.text('Hillside'), findsNothing);
  });

  for (final (name, description, denied) in [
    ('album_description_edit', 'Summer hike', false),
    ('album_description_clear', '', false),
    ('album_description_denied', 'Summer hike', true),
  ]) {
    testWidgets(name, (tester) async {
      server.albumDescription = 'First trip';
      await openAlbums(tester);
      await openEditor(tester);
      final field = find.widgetWithText(TextField, 'Description');
      expect(find.text('First trip'), findsOneWidget);
      await tester.enterText(field, 'x' * 2001);
      await tester.pump();
      final save = find.widgetWithText(FilledButton, 'Save');
      expect(tester.widget<FilledButton>(save).onPressed, isNull);
      await tester.enterText(field, description);
      await tester.pump();
      if (denied) server.renameStatus = 403;
      await tester.tap(save);
      await idle(tester);
      expect(server.patches.single.body, {'description': description});
      expect(server.patches.single.match, '"3"');
      expect(server.patches.single.key, isNotEmpty);
      if (denied) {
        expect(find.text('problem'), findsOneWidget);
        expect(find.text(description), findsNothing);
        expect(server.albumDescription, 'First trip');
      } else {
        expect(find.textContaining('First trip'), findsNothing);
        expect(find.text('Hillside'), findsOneWidget);
        expect(server.albumDescription, description);
        if (description.isNotEmpty) {
          expect(find.textContaining(description), findsOneWidget);
        }
      }
    });
  }

  for (final (name, status) in [
    ('album_photo_order_saved', 200),
    ('album_photo_order_denied', 403),
    ('album_photo_order_conflict', 412),
  ]) {
    testWidgets(name, (tester) async {
      await openAlbums(tester);
      await openEditor(tester);
      String? selected() => tester
          .widget<RadioGroup<String>>(find.byType(RadioGroup<String>))
          .groupValue;
      expect(selected(), 'taken_desc');
      await tester.tap(find.text('Oldest photos first'));
      await idle(tester);
      expect(server.patches, isEmpty);
      if (status == 403) server.renameStatus = 403;
      if (status == 412) {
        server.albumSort = 'added_desc';
        server.revision++;
      }
      await tester.tap(find.text('Save'));
      await idle(tester);
      expect(server.patches.single.body, {'sort': 'taken_asc'});
      expect(server.patches.single.match, '"3"');
      if (status == 403) {
        expect(find.text('problem'), findsOneWidget);
        expect(find.text('Oldest photos first'), findsNothing);
        expect(server.albumSort, 'taken_desc');
      } else if (status == 412) {
        expect(find.text('Changed elsewhere, try again'), findsOneWidget);
        expect(selected(), 'added_desc');
      } else {
        await openEditor(tester);
        expect(selected(), 'taken_asc');
        await tester.tap(find.text('Recently added first'));
        await tester.tap(find.text('Cancel'));
        await idle(tester);
        expect(server.patches, hasLength(1));
      }
    });
  }

  testWidgets('album_details_save_together', (tester) async {
    await editAlbum(tester);
    await tester.enterText(
      find.widgetWithText(TextField, 'Description'),
      'Hike',
    );
    await tester.pump();
    await tester.tap(find.text('Recently added first'));
    await tester.pump();
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(server.patches.single.body, {
      'title': 'Summer',
      'description': 'Hike',
      'sort': 'added_desc',
    });
    expect(find.text('Summer'), findsOneWidget);
    expect(find.textContaining('Hike'), findsOneWidget);
  });

  Future<void> viewHillside(WidgetTester tester) async {
    await openAlbums(tester);
    await tester.tap(find.text('Hillside'));
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
  }

  testWidgets('edit_open_album_uses_fresh_revision', (tester) async {
    await viewHillside(tester);
    server.albumDescription = 'Updated elsewhere';
    server.revision = 8;
    await openEditor(tester);
    expect(find.text('Updated elsewhere'), findsOneWidget);
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      'Trail',
    );
    await tester.pump();
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(server.patches.single.body, {'title': 'Trail'});
    expect(server.patches.single.match, '"8"');
    expect(find.text('Trail'), findsOneWidget);
    expect(find.byTooltip('Back to Albums'), findsNothing);
  });

  testWidgets('cancel_open_album_edit', (tester) async {
    await viewHillside(tester);
    await openEditor(tester);
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(server.patches, isEmpty);
  });

  testWidgets('denied_album_drops_edit_action', (tester) async {
    await viewHillside(tester);
    final edit = albumAction('Edit album Hillside');
    await openAlbumMenu(tester);
    final stale = tester.widget<PopupMenuItem<VoidCallback>>(edit).value!;
    server.denyAlbumContents = true;
    await tester.tap(albumAction('Refresh album contents'));
    await idle(tester);
    await openAlbumMenu(tester);
    expect(edit, findsNothing);
    await tester.tapAt(Offset.zero);
    await idle(tester);
    final requests = server.requests.length;
    stale();
    await idle(tester);
    expect(server.requests, hasLength(requests));
    expect(find.text('Edit album'), findsNothing);
  });

  testWidgets('rename_owned_album_uses_current_revision', (tester) async {
    await editAlbum(tester);
    await tester.tap(find.text('Save'));
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(server.patches.single.body, {'title': 'Summer'});
    expect(server.patches.single.match, '"3"');
    expect(server.patches.single.key, isNotEmpty);
    expect(find.text('Summer'), findsOneWidget);
    expect(find.byType(EditableText), findsNothing);
  });

  testWidgets('rename_precondition_failed_reloads', (tester) async {
    await editAlbum(tester);
    server.albumTitle = 'Winter';
    server.albumDescription = 'Updated elsewhere';
    server.revision++;
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(find.text('Changed elsewhere, try again'), findsOneWidget);
    expect(find.text('Winter'), findsOneWidget);
    expect(find.text('Updated elsewhere'), findsOneWidget);
    expect(server.patches, hasLength(1));
    await tester.enterText(
      find.widgetWithText(TextField, 'Album name'),
      'Spring',
    );
    await tester.pump();
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(server.patches.last.match, '"4"');
    expect(find.text('Spring'), findsOneWidget);
  });

  Future<void> askToDelete(WidgetTester tester) async {
    server.secondAlbum = true;
    await openAlbums(tester);
    await openEditor(tester);
    await tester.ensureVisible(find.text('Delete album'));
    await tester.tap(find.text('Delete album'));
    await idle(tester);
    expect(find.textContaining('Delete “Hillside”?'), findsOneWidget);
    expect(server.deletes, 0);
  }

  String albumLink([String id = albumUuid]) =>
      '${session.server.origin.origin}/app/photos/album/stube:photos:album:$id';

  Future<void> pasteLink(WidgetTester tester, String link) async {
    await openSettings(tester);
    await tester.ensureVisible(find.text('Open a link'));
    await tester.pump();
    await tester.tap(find.text('Open a link'));
    await idle(tester);
    await tester.enterText(find.byType(TextField), link);
    await tester.tap(find.widgetWithText(FilledButton, 'Open'));
    await idle(tester);
    await idle(tester);
  }

  final inAlbum = find.byTooltip('Back to Albums');

  testWidgets('album_link_opens_the_album', (tester) async {
    await open(tester);
    expect(server.libraryReads(), 0);
    await pasteLink(tester, albumLink());
    expect(inAlbum, findsOneWidget);
    expect(find.text('Hillside'), findsOneWidget);
    expect(server.count('/api/photos/v1/albums'), 0);
    expect(households.resolves, isEmpty);
    expect(launched, isEmpty);
    await tester.tap(inAlbum);
    await idle(tester);
    expect(server.count('/api/photos/v1/albums'), 1);
    expect(find.widgetWithText(PhotosAlbumCard, 'Hillside'), findsOneWidget);
    await tester.pageBack();
    await idle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('album_link_opens_again', (tester) async {
    await open(tester);
    await openPhotos(tester);
    for (var i = 1; i <= 2; i++) {
      await pasteLink(tester, albumLink());
      expect(inAlbum, findsOneWidget);
      // One read for the link, the page, who sees it and the seen time.
      expect(server.count('/api/photos/v1/albums/$albumUuid'), i);
      await tester.tap(inAlbum);
      await idle(tester);
      expect(inAlbum, findsNothing);
      await tester.pageBack();
      await idle(tester);
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    }
  });

  testWidgets('album_link_from_another_app', (tester) async {
    final links = IncomingLinks();
    addTearDown(links.dispose);
    await open(tester, links: links);
    String wrap(String url) =>
        'dev.stube.general:/open?url=${Uri.encodeComponent(url)}';
    links.offer(wrap(albumLink()));
    await idle(tester);
    await idle(tester);
    expect(inAlbum, findsOneWidget);
    // A newer link replaces the album that is open.
    server.albumStatus = 404;
    links.offer(wrap(albumLink(winterAlbumUuid)));
    await idle(tester);
    await idle(tester);
    expect(inAlbum, findsNothing);
    expect(offers.last!.path, '/app/photos/albums');
    await tester.pageBack();
    await idle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(launched, isEmpty);
  });

  testWidgets('albums_page_continues_from_another_device', (tester) async {
    final links = IncomingLinks();
    addTearDown(links.dispose);
    await open(tester, links: links);
    final albums = '${session.server.origin.origin}/app/photos/albums';
    links.offer('dev.stube.general:/open?url=${Uri.encodeComponent(albums)}');
    await idle(tester);
    await idle(tester);
    expect(find.widgetWithText(PhotosAlbumCard, 'Hillside'), findsOneWidget);
    expect(offers.last!.path, '/app/photos/albums');
    expect(launched, isEmpty);
  });

  testWidgets('album_link_not_found', (tester) async {
    server.albumStatus = 404;
    await open(tester);
    await pasteLink(tester, albumLink());
    expect(find.text('Not found'), findsOneWidget);
    expect(find.textContaining('Hillside'), findsNothing);
    expect(server.requests.where((r) => r.path.endsWith('/assets')), isEmpty);
    await tester.tap(find.text('Show albums'));
    await idle(tester);
    expect(find.text('Hillside'), findsOneWidget);
  });

  testWidgets('album_link_retry', (tester) async {
    server.albumStatus = 503;
    await open(tester);
    await pasteLink(tester, albumLink());
    expect(find.text('Not found'), findsNothing);
    server.albumStatus = null;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(inAlbum, findsOneWidget);
  });

  testWidgets('album_link_keeps_the_album_after_cancelled_edit', (
    tester,
  ) async {
    await open(tester);
    await pasteLink(tester, albumLink());
    await openEditor(tester);
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(inAlbum, findsOneWidget);
    expect(server.count('/api/photos/v1/albums'), 0);
    await tester.tap(inAlbum);
    await idle(tester);
    expect(server.count('/api/photos/v1/albums'), 1);
  });

  testWidgets('album_link_reaches_the_browser_when_photos_cannot_run', (
    tester,
  ) async {
    server.contract = '2.0.0';
    await open(tester);
    await pasteLink(tester, albumLink());
    final browser = find.text('Open in browser');
    await settle(tester, done: () => browser.evaluate().isNotEmpty);
    await tester.tap(browser);
    await idle(tester);
    expect(launched, [Uri.parse(albumLink())]);
    expect(server.libraryReads(), 0);
  });

  testWidgets('album_link_respects_denied_photos', (tester) async {
    server.photosAuthorized[homeId] = false;
    await open(tester);
    await pasteLink(tester, albumLink());
    expect(find.text('No access to Photos'), findsOneWidget);
    expect(server.libraryReads(), 0);
  });

  String photoLink() =>
      '${session.server.origin.origin}/app/photos/asset/$photosAsset';

  testWidgets('photo_link_opens_the_photo', (tester) async {
    server.preview = preview;
    await open(tester);
    await pasteLink(tester, photoLink());
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expect(
      server.requests.where((r) => r.path.endsWith('/thumbnail/preview')),
      hasLength(1),
    );
    expect(households.resolves, isEmpty);
    expect(launched, isEmpty);
    await tester.tap(find.byTooltip('Back to Library'));
    await idle(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('photo_link_hidden', (tester) async {
    server
      ..preview = preview
      ..hidden = true;
    await open(tester);
    await pasteLink(tester, photoLink());
    expect(find.text('Not found'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(
      server.requests.where((r) => r.path.endsWith('/thumbnail/preview')),
      isEmpty,
    );
  });

  testWidgets('photo_link_denied_after_its_details', (tester) async {
    server
      ..preview = preview
      ..previewStatus = 403;
    await open(tester);
    await pasteLink(tester, photoLink());
    await idle(tester);
    expect(find.text('Not found'), findsOneWidget);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    await tester.pageBack();
    await idle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
  });

  testWidgets('photo_link_not_found', (tester) async {
    server.preview = preview;
    server.infoStatus = 404;
    await open(tester);
    await pasteLink(tester, photoLink());
    expect(find.text('Not found'), findsOneWidget);
    expect(
      server.requests.where((r) => r.path.endsWith('/thumbnail/preview')),
      isEmpty,
    );
  });

  testWidgets('photo_link_retry', (tester) async {
    server.preview = preview;
    server.infoStatus = 503;
    await open(tester);
    await pasteLink(tester, photoLink());
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    server.infoStatus = null;
    await tester.tap(find.text('Retry'));
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
  });

  group('video', () {
    late FakeVideoPlatform player;
    setUp(() {
      server.preview = preview;
      VideoPlayerPlatform.instance = player = FakeVideoPlatform();
      server.assetKind = 'video';
    });

    Future<void> openVideo(WidgetTester tester) async {
      await open(tester);
      await openPhotos(tester);
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
    }

    /// The player lets go outside the test's fake clock.
    Future<void> released(WidgetTester tester) async {
      await settle(tester, done: () => player.alive == 0);
      expect(player.alive, 0);
    }

    /// The page keeps a timer while it plays, so a test leaves it before it ends.
    Future<void> leave(WidgetTester tester) async {
      await tester.tap(find.byType(BackButton).last);
      await idle(tester);
      await tester.pump(const Duration(seconds: 1));
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    }

    testWidgets('video_plays_from_the_library', (tester) async {
      await openVideo(tester);
      final source = player.sources.single;
      expect(
        source.uri,
        '${session.server.origin.origin}/api/photos/v1/assets/'
        '${photosAsset.split(':').last}/original',
      );
      expect(source.httpHeaders, {
        'Authorization': 'Bearer ${session.tokens.accessToken}',
      });
      expect(player.plays, 1);
      await tester.tap(find.byTooltip('Pause'));
      await idle(tester);
      expect(find.byTooltip('Play'), findsOneWidget);
      await leave(tester);
      expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    });

    testWidgets('video_seeks_once_when_released', (tester) async {
      await openVideo(tester);
      final slider = find.byType(Slider);
      final drag = await tester.startGesture(tester.getCenter(slider));
      await drag.moveBy(const Offset(20, 0));
      await drag.moveBy(const Offset(-20, 0));
      expect(player.seeks, isEmpty);
      await drag.up();
      await idle(tester);
      expect(player.seeks, hasLength(1));
      expect(player.seeks.single.inMinutes, 5);
      await leave(tester);
    });

    testWidgets('video_retry_continues_with_a_fresh_read', (tester) async {
      await openVideo(tester);
      player.position = const Duration(minutes: 4);
      await tester.pump(const Duration(seconds: 1));
      await idle(tester);
      player.fail();
      await idle(tester);
      expect(find.text("Can't play this video"), findsOneWidget);
      await released(tester);
      await tester.tap(find.text('Retry'));
      await idle(tester);
      expect(player.sources, hasLength(2));
      expect(player.seeks, [const Duration(minutes: 4)]);
      await leave(tester);
    });

    testWidgets('video_denied', (tester) async {
      server.infoStatus = 403;
      await openVideo(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(player.sources, isEmpty);
    });

    testWidgets('video_denied_while_it_plays', (tester) async {
      await openVideo(tester);
      server.clipStatus = 403;
      player.fail();
      await settle(
        tester,
        done: () => find.text('Not found').evaluate().isNotEmpty,
      );
      expect(find.text('Not found'), findsOneWidget);
      await released(tester);
    });

    testWidgets('video_expired_session_leads_to_sign_in', (tester) async {
      await open(tester);
      await openPhotos(tester);
      server
        ..infoStatus = 401
        ..revoked = true;
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
      await settle(
        tester,
        done: () => find.byType(PhotosVideoPage).evaluate().isEmpty,
      );
      expect(find.byType(PhotosVideoPage), findsNothing);
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(find.text('Sign in again'), findsOneWidget);
    });

    testWidgets('video_pauses_while_the_app_is_away', (tester) async {
      await openVideo(tester);
      final pauses = player.pauses;
      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
        await tester.pump();
      }
      expect(player.pauses, pauses + 1);
      for (final state in [
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
        await tester.pump();
      }
      await idle(tester);
      await settle(tester, done: () => false);
      expect(find.byType(PhotosVideoPage), findsOneWidget);
      expect(player.sources, hasLength(1));
      expect(player.plays, 2);
      await leave(tester);
    });

    testWidgets('video_that_never_loads_lets_go_when_it_closes', (
      tester,
    ) async {
      player.stalled = true;
      await openVideo(tester);
      expect(player.alive, 1);
      await leave(tester);

      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
      expect(player.alive, 1);
      await turnOffPhotos(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    });

    testWidgets('video_ends_with_photos', (tester) async {
      await openVideo(tester);
      expect(player.alive, 1);
      await turnOffPhotos(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    });

    Future<void> leaveAndReturn(WidgetTester tester) async {
      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
        await tester.pump();
      }
      await idle(tester);
      await settle(tester, done: () => false);
    }

    Future<void> openAlbumVideo(WidgetTester tester) async {
      await openAlbums(tester);
      await tester.tap(find.text('Hillside'));
      await idle(tester);
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
    }

    testWidgets('video_plays_from_an_album', (tester) async {
      await openAlbumVideo(tester);
      expect(player.plays, 1);
      expect(player.sources.single.uri, endsWith('/original'));
      await leaveAndReturn(tester);
      expect(find.byType(PhotosVideoPage), findsOneWidget);
      expect(player.sources, hasLength(1));
      await leave(tester);
      expect(find.byType(OwnerAlbumContentsView), findsOneWidget);
      expect(find.byType(StubeMediaTile), findsOneWidget);
    });

    testWidgets('album_video_denied', (tester) async {
      server.infoStatus = 403;
      await openAlbumVideo(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(player.sources, isEmpty);
      await tester.tap(find.byType(BackButton).last);
      await idle(tester);
      expect(find.byType(OwnerAlbumContentsView), findsOneWidget);
      expect(find.byType(StubeMediaTile), findsNothing);
    });

    testWidgets('album_video_ends_with_photos', (tester) async {
      await openAlbumVideo(tester);
      expect(player.alive, 1);
      await turnOffPhotos(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    });

    Future<void> openSearchVideo(WidgetTester tester) async {
      await startSearch(tester);
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
    }

    testWidgets('video_plays_from_search', (tester) async {
      await openSearchVideo(tester);
      expect(player.plays, 1);
      expect(player.sources.single.uri, endsWith('/original'));
      await leave(tester);
      expect(find.byType(PhotosSearchScreen), findsOneWidget);
      expect(find.byType(StubeMediaTile), findsOneWidget);
      expect(server.searches, hasLength(1));
    });

    testWidgets('search_video_plays_without_its_thumbnail', (tester) async {
      await openSearch(tester);
      server.thumbnailStatus = 503;
      await search(tester);
      expect(
        tester.widget<StubeMediaTile>(find.byType(StubeMediaTile)).item.failed,
        isTrue,
      );
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
      expect(player.plays, 1);
      await leave(tester);
    });

    testWidgets('search_video_denied', (tester) async {
      server.infoStatus = 403;
      await openSearchVideo(tester);
      expect(player.sources, isEmpty);
      expect(find.byType(PhotosVideoPage), findsNothing);
      expect(find.byType(PhotosSearchScreen), findsOneWidget);
      expect(find.byType(StubeMediaTile), findsNothing);
    });

    testWidgets('search_video_expired_session', (tester) async {
      await startSearch(tester);
      server.infoStatus = 401;
      server.revoked = true;
      await tester.tap(find.byType(StubeMediaTile));
      await idle(tester);
      await settle(
        tester,
        done: () => find.byType(PhotosVideoPage).evaluate().isEmpty,
      );
      expect(player.sources, isEmpty);
      expect(find.byType(PhotosVideoPage), findsNothing);
      expect(find.byType(StubeMediaTile), findsNothing);
    });

    testWidgets('search_video_closes_when_the_app_returns', (tester) async {
      await openSearchVideo(tester);
      await leaveAndReturn(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      expect(find.byType(PhotosSearchScreen), findsOneWidget);
      await released(tester);
    });

    testWidgets('search_video_ends_with_photos', (tester) async {
      await openSearchVideo(tester);
      expect(player.alive, 1);
      await turnOffPhotos(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    });

    Future<void> openMotion(WidgetTester tester, {bool album = false}) async {
      server
        ..assetKind = 'photo'
        ..motionPhoto = true;
      if (album) {
        await openAlbums(tester);
        await tester.tap(find.text('Hillside'));
        await idle(tester);
      } else {
        await open(tester);
        await openPhotos(tester);
      }
      await tester.tap(find.byType(StubeMediaTile));
      await settle(
        tester,
        done: () => find.text('Play motion').evaluate().isNotEmpty,
      );
      expect(player.sources, isEmpty);
    }

    Future<void> playMotion(WidgetTester tester) async {
      await tester.tap(find.text('Play motion'));
      await idle(tester);
    }

    testWidgets('motion_plays_from_the_library', (tester) async {
      await openMotion(tester);
      await playMotion(tester);
      expect(
        player.sources.single.uri,
        '${session.server.origin.origin}/api/photos/v1/assets/'
        '${photosAsset.split(':').last}/motion',
      );
      expect(player.plays, 1);
      expect(
        find.widgetWithText(PhotosVideoPage, 'Motion photo'),
        findsOneWidget,
      );
      await leave(tester);
      expect(find.text('Play motion'), findsOneWidget);
    });

    for (final covered in [false, true]) {
      testWidgets(
        'motion_keeps_playing_when_the_window_changes_size: covered $covered',
        (tester) async {
          const narrow = Size(390, 844);
          const wide = Size(1200, 800);
          addTearDown(tester.view.reset);
          tester.view
            ..devicePixelRatio = 1
            ..physicalSize = narrow;
          await openMotion(tester);
          for (final (size, control) in [
            (wide, 'Close photo'),
            (narrow, 'Back to Library'),
          ]) {
            await playMotion(tester);
            // The clip's page hides what is under it only once it has come in.
            if (covered) await tester.pump(const Duration(seconds: 1));
            tester.view.physicalSize = size;
            await idle(tester);
            expect(player.alive, 1);
            await leave(tester);
            expect(find.text('Play motion'), findsOneWidget);
            expect(find.byTooltip(control), findsOneWidget);
          }
        },
      );
    }

    testWidgets('motion_plays_from_an_album', (tester) async {
      await openMotion(tester, album: true);
      await playMotion(tester);
      expect(player.sources.single.uri, endsWith('/motion'));
      await leave(tester);
      expect(find.text('Play motion'), findsOneWidget);
    });

    testWidgets('motion_denied_keeps_the_photo', (tester) async {
      await openMotion(tester, album: true);
      server.infoStatus = 403;
      await playMotion(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(player.sources, isEmpty);
      await tester.tap(find.byType(BackButton).last);
      await idle(tester);
      expect(find.text('Play motion'), findsOneWidget);
    });

    testWidgets('motion_clip_gone', (tester) async {
      await openMotion(tester);
      server.motionPhoto = false;
      await playMotion(tester);
      expect(find.text('Not found'), findsOneWidget);
      expect(player.sources, isEmpty);
    });

    testWidgets('motion_clip_refused_by_the_player', (tester) async {
      await openMotion(tester);
      server.clipStatus = 404;
      player.stalled = true;
      await playMotion(tester);
      player.fail();
      await settle(
        tester,
        done: () => find.text('Not found').evaluate().isNotEmpty,
      );
      expect(find.text('Not found'), findsOneWidget);
      await released(tester);
    });

    testWidgets('motion_ends_with_photos', (tester) async {
      await openMotion(tester);
      await playMotion(tester);
      expect(player.alive, 1);
      await turnOffPhotos(tester);
      expect(find.byType(PhotosVideoPage), findsNothing);
      await released(tester);
    });

    testWidgets('photo_link_to_a_video', (tester) async {
      await open(tester);
      await pasteLink(tester, photoLink());
      expect(player.sources, hasLength(1));
      await leave(tester);
    });
  });

  testWidgets('photo_link_retired', (tester) async {
    server.preview = preview;
    await open(tester);
    server.holdInfo = Completer<void>();
    await pasteLink(tester, photoLink());
    await turnOffPhotos(tester);
    server.holdInfo!.complete();
    await idle(tester);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    expect(
      server.requests.where((r) => r.path.endsWith('/thumbnail/preview')),
      isEmpty,
    );
  });

  testWidgets('delete_album_confirmed_once', (tester) async {
    await askToDelete(tester);
    server.holdDelete = Completer<void>();
    final delete = find.widgetWithText(FilledButton, 'Delete');
    final press = tester.widget<FilledButton>(delete).onPressed!;
    press();
    press();
    await idle(tester);
    expect(find.text('Deleting album'), findsOneWidget);
    server.holdDelete!.complete();
    await idle(tester);
    expect(server.deletes, 1);
    expect(server.patches, isEmpty);
    expect(server.removals, isEmpty);
    expect(find.text('Hillside'), findsNothing);
    expect(find.text('Winter'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    expect(find.widgetWithText(TextField, 'Album name'), findsOneWidget);
    expect(find.text('Create'), findsOneWidget);
  });

  testWidgets('delete_album_cancel', (tester) async {
    await askToDelete(tester);
    // Cancel has focus, so Enter never deletes.
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    expect(find.textContaining('Delete “Hillside”?'), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await idle(tester);
    expect(find.textContaining('Delete “Hillside”?'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.text('Edit album'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await idle(tester);
    expect(find.text('Hillside'), findsOneWidget);
    expect(server.deletes, 0);
  });

  for (final (name, status) in [
    ('delete_album_denied', 403),
    ('delete_album_retry', 503),
    ('delete_album_already_gone', 404),
  ]) {
    testWidgets(name, (tester) async {
      await askToDelete(tester);
      server.deleteStatus = status;
      server.albumDeleted = status == 404;
      await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
      await idle(tester);
      if (status == 404) {
        expect(find.text('Winter'), findsOneWidget);
        expect(find.text('Hillside'), findsNothing);
        return;
      }
      expect(find.text('problem'), findsOneWidget);
      if (status == 403) {
        expect(find.textContaining('Hillside'), findsNothing);
        await tester.tap(find.text('Cancel'));
        await idle(tester);
        expect(find.text('Hillside'), findsOneWidget);
        return;
      }
      server.deleteStatus = null;
      await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
      await idle(tester);
      expect(server.deletes, 2);
      expect(find.text('Hillside'), findsNothing);
    });
  }

  testWidgets('delete_album_retired', (tester) async {
    await askToDelete(tester);
    server.holdDelete = Completer<void>();
    await tester.tap(find.widgetWithText(FilledButton, 'Delete'));
    await idle(tester);
    await turnOffPhotos(tester);
    final requests = server.requests.length;
    server.holdDelete!.complete();
    await idle(tester);
    expect(
      server.requests.skip(requests).where((r) => r.path.contains('/albums')),
      isEmpty,
    );
    expect(inBar('Photos'), findsNothing);
  });

  testWidgets('rename_denied_keeps_old_name', (tester) async {
    await editAlbum(tester);
    server.renameStatus = 403;
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(find.text('problem'), findsOneWidget);
    expect(server.albumTitle, 'Hillside');
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(find.text('Hillside'), findsOneWidget);
  });

  testWidgets('rename_cancel_sends_no_patch', (tester) async {
    await editAlbum(tester);
    for (final invalid in ['   ', 'Hillside', 'x' * 201]) {
      await tester.enterText(
        find.widgetWithText(TextField, 'Album name'),
        invalid,
      );
      await tester.pump();
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, 'Save'))
            .onPressed,
        isNull,
      );
    }
    await tester.tap(find.text('Cancel'));
    await idle(tester);
    expect(server.patches, isEmpty);
    expect(find.text('Hillside'), findsOneWidget);
  });

  testWidgets('retiring_photos_discards_late_rename', (tester) async {
    await editAlbum(tester);
    server.holdRename = Completer<void>();
    await tester.tap(find.text('Save'));
    await idle(tester);
    expect(server.patches, hasLength(1));
    await turnOffPhotos(tester);
    server.holdRename!.complete();
    await idle(tester);
    expect(find.text('Summer'), findsNothing);
    expect(inBar('Photos'), findsNothing);
  });

  testWidgets('retiring_photos_discards_late_albums', (tester) async {
    server.holdAlbums = Completer<void>();
    await openAlbums(tester);
    await turnOffPhotos(tester);
    server.holdAlbums!.complete();
    await idle(tester);
    expect(find.text('Hillside'), findsNothing);
    expect(find.text('Albums'), findsNothing);
    expect(inBar('Photos'), findsNothing);
  });

  testWidgets('hub_find_edits_search_after_preview', (tester) async {
    await startSearch(tester);
    await tester.tap(find.byType(StubeMediaTile));
    await idle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    final field = tester.widget<EditableText>(find.byType(EditableText));
    expect(field.focusNode.hasFocus, isTrue);
    expect(
      field.controller.selection.textInside(field.controller.text),
      'garden',
    );
    expect(server.searches, hasLength(1));
    expect(find.byType(StubeMediaTile), findsOneWidget);
  });

  testWidgets('hub_escape_keeps_search_results', (tester) async {
    await startSearch(tester);
    await tester.tap(find.byType(StubeMediaTile));
    await idle(tester);
    expect(find.byType(PhotosSearchStillPreview), findsOneWidget);
    await tester.tap(find.text('Zoom in'));
    await idle(tester);
    expect(find.text('Reset zoom'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(PhotosSearchStillPreview), findsNothing);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(server.searches, hasLength(1));
  });

  testWidgets('retiring_photos_clears_search', (tester) async {
    await startSearch(tester);
    await tester.tap(find.byType(StubeMediaTile));
    await idle(tester);
    expect(find.byType(PhotosSearchStillPreview), findsOneWidget);
    await turnOffPhotos(tester);
    expect(find.byType(PhotosSearchStillPreview), findsNothing);
    expect(find.byType(PhotosSearchScreen), findsNothing);
    expect(find.byType(StubeMediaGrid), findsNothing);
    expect(inBar('Photos'), findsNothing);
  });

  testWidgets('photos_tab_turned_off_drops_the_library', (tester) async {
    await open(tester);
    await openPhotos(tester);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    await turnOffPhotos(tester);
    expect(inBar('Photos'), findsNothing);
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.byType(PhotosLibraryScreen), findsNothing);
  });

  test('photos_tab_asks_for_no_device_permission', () {
    final manifest = File('android/app/src/main/AndroidManifest.xml')
        .readAsStringSync();
    final plist = File('ios/Runner/Info.plist').readAsStringSync();

    expect(manifest, isNot(contains('READ_MEDIA')));
    expect(manifest, isNot(contains('STORAGE')));
    expect(manifest, isNot(contains('ACCESS_MEDIA_LOCATION')));
    // Reading the library stays out; adding to it (saving a video) is declared.
    expect(plist, isNot(contains('NSPhotoLibraryUsageDescription')));
  });

  testWidgets('photos_tab_reads_no_device_library_and_starts_no_backup', (
    tester,
  ) async {
    await open(tester);
    await openPhotos(tester);

    expect(
      server.requests.map((r) => r.path).where((p) => p.startsWith('/api/')),
      everyElement(
        anyOf(
          startsWith('/api/photos/v1/'),
          '/api/v1/household/modules',
          '/api/v1/ui/manifest',
          '/api/v1/me/session',
          '/api/v1/me/households',
        ),
      ),
      reason: 'only reads; no upload, link or backup route is called',
    );
    expect(
      server.requests.where((r) => r.method != 'GET'),
      isEmpty,
      reason: 'browsing writes nothing',
    );
  });

  testWidgets('modules_returns_to_native_photos', (tester) async {
    await open(tester);
    await openPhotos(tester);
    await modes(tester);
    final reads = server.libraryReads();
    await tester.tap(find.text('Open in Hub'));
    await idle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(server.libraryReads(), reads);
  });

  testWidgets('settings_says_native_only_while_photos_is_mounted', (
    tester,
  ) async {
    await open(tester);

    var labels = await modes(tester);
    expect(labels['Photos'], 'Browser · Version 0.1.0', reason: 'not opened');
    expect(server.libraryReads(), 0, reason: 'nothing is read before the tab');
    await tester.pageBack();
    await tester.pumpAndSettle();

    await openPhotos(tester);
    labels = await modes(tester);
    expect(labels['Photos'], 'Native · Version 0.1.0');
    expect(labels['Files'], 'Browser · Version 0.1.0');
  });
}

class _Sheet implements PhotosCopySharer {
  final paths = <String>[];
  List<int>? bytes;

  @override
  Future<PhotosCopyShareOutcome> shareAll(
    List<PhotosCopyFile> files, {
    Rect? origin,
  }) async => PhotosCopyShareOutcome.dismissed;

  @override
  Future<PhotosCopyShareOutcome> share(
    PhotosCopyFile file, {
    Rect? origin,
  }) async {
    paths.add(file.path);
    bytes = File(file.path).readAsBytesSync();
    return PhotosCopyShareOutcome.completed;
  }
}

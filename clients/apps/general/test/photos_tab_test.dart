import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_module_mount.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/modules_index.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

/// The person's path into the Photos destination, from the real shell over a fake server: the
/// manifest, the session, the library routes and the Photos views are the real code.
void main() {
  late Phone phone;
  late HouseholdServer households;
  late NativeServer server;
  late AccountSession session;
  late AccountSessions sessions;
  late WebSessionCleanup cleanup;
  late List<Uri> launched;
  final signedOut = <String?>[];
  var signInAgain = 0;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'image'),
    ];
    households.modules[cabinId] = [
      navModule('photos', 'Photos', icon: 'image'),
      navModule('notes', 'Notes', icon: 'file-text'),
    ];
    server = NativeServer(households);
    cleanup = WebSessionCleanup(FakeCookieStore());
    final signedIn = await signInTo(
      phone,
      server,
      hooks: cleanup.hooks,
      signOutLockTimeout: const Duration(milliseconds: 150),
    );
    session = signedIn.session;
    sessions = signedIn.sessions;
    launched = [];
    signedOut.clear();
    signInAgain = 0;
  });

  tearDown(() => phone.dispose());

  Future<void> open(
    WidgetTester tester, {
    Map<String, NativeModuleFactory> nativeModules = hubNativeModules,
  }) async {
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
          webSession: cleanup,
          nativeModules: nativeModules,
          openInBrowser: (url) async {
            launched.add(url);
            return true;
          },
          onSignInAgain: () => signInAgain++,
          onSignedOut: (_, notice) => signedOut.add(notice),
        ),
      ),
    );
    await settle(
      tester,
      done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
    );
  }

  Future<void> idle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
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

  Future<void> openSettings(WidgetTester tester) async {
    await tester.tap(inBar('Settings'));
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

  testWidgets('a_tapped_photo_opens_the_same_preview', (tester) async {
    await open(tester);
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
    expect(find.text('Still preview'), findsOneWidget);
  });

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

  testWidgets('photos_tab_turned_off_drops_the_library', (tester) async {
    await open(tester);
    await openPhotos(tester);
    expect(find.byType(StubeMediaTile), findsOneWidget);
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
    expect(plist, isNot(contains('NSPhotoLibrary')));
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

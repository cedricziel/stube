// Photos inside Hub while the server refuses a sign-in that has not ended: it keeps what it shows,
// and Hub's banner is the only "Sign in again".

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/home.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';
import 'support/refusing_client.dart';

bool _photos(String path) => path.startsWith('/api/photos/');

void main() {
  late Phone phone;
  late RefusingClient server;
  late NativeServer photos;
  late HouseholdServer households;
  late AccountSession session;
  late AccountSessions sessions;
  late ServerRegistry registry;
  var signedOut = 0;
  var signInAgain = 0;

  setUp(() async {
    phone = await Phone.create();
    households = HouseholdServer();
    households.modules[homeId] = [
      navModule('files', 'Files', icon: 'folder'),
      navModule('photos', 'Photos', icon: 'photos'),
    ];
    photos = NativeServer(households);
    server = RefusingClient(
      photos
        // One transparent pixel, so the viewer has a picture and offers its actions.
        ..preview = base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAC'
          'hwGA60e6kgAAAABJRU5ErkJggg==',
        ),
    );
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
    signedOut = 0;
    signInAgain = 0;
  });

  tearDown(() => phone.dispose());

  final banner = find.byType(MaterialBanner);
  final tiles = find.byType(StubeMediaTile);
  Finder button(String label) => find.ancestor(
    of: find.text(label),
    matching: find.bySubtype<ButtonStyleButton>(),
  );

  /// Under the banner a notice says what happened; the banner says what to do.
  void expectSaysWhatHappened([
    String sentence = "The server didn't accept your sign-in.",
  ]) {
    expect(find.text(sentence), findsOneWidget);
    expect(find.textContaining('Sign in again to'), findsOneWidget);
    expect(
      find.descendant(
        of: banner,
        matching: find.textContaining('Sign in again to'),
      ),
      findsOneWidget,
    );
  }

  Future<void> until(WidgetTester tester, Finder finder, String what) async {
    await settleOrFail(
      tester,
      done: () => finder.evaluate().isNotEmpty,
      what: what,
    );
    await tester.pump(const Duration(milliseconds: 500));
  }

  /// Starts Hub; while [away] is true something else takes the place of its shell.
  Future<void> open(WidgetTester tester, {ValueNotifier<bool>? away}) async {
    tester.view
      ..physicalSize = const Size(390, 844)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageHost(child: PhotosSignInElsewhere(child: child!)),
        home: ValueListenableBuilder(
          valueListenable: away ?? ValueNotifier(false),
          builder: (_, gone, _) => gone
              ? const SizedBox.shrink()
              : ModuleShell(
                  session: session,
                  sessions: sessions,
                  httpClient: server,
                  webSession: WebSessionCleanup(FakeCookieStore()),
                  nativeModules: hubModulesFor(registry),
                  openInBrowser: (_) async => true,
                  onSignInAgain: () => signInAgain++,
                  onSignedOut: (_, _) => signedOut++,
                ),
        ),
      ),
    );
    await until(tester, find.byType(NavigationBar), 'the signed-in shell');
    await leaveHome(tester);
  }

  Future<void> photosTab(WidgetTester tester) async {
    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Photos'),
      ),
    );
    await tester.pump();
  }

  Future<void> library(WidgetTester tester) async {
    await photosTab(tester);
    await until(tester, tiles, 'the library');
  }

  Future<void> comeBack(WidgetTester tester) async {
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

  /// Reads the Library again, as a pull does.
  Future<void> pull(WidgetTester tester) async {
    await tester.fling(
      find.byType(CustomScrollView).first,
      const Offset(0, 500),
      1000,
    );
    await tester.pump(const Duration(seconds: 1));
  }

  void expectOnlyTheBanner() {
    expect(button('Sign in again'), findsOneWidget);
    expect(
      find.descendant(of: banner, matching: button('Sign in again')),
      findsOneWidget,
    );
    expect(signInAgain, 0, reason: 'no sign-in page opens by itself');
    expect(signedOut, 0);
  }

  testWidgets('a refused refresh keeps the photos and shows the banner', (
    tester,
  ) async {
    await open(tester);
    await library(tester);
    server.refuses = _photos;
    await pull(tester);
    await until(tester, button('Try again'), 'the notice');
    await until(tester, banner, 'the banner');

    expect(tiles, findsWidgets);
    expectOnlyTheBanner();
    expectSaysWhatHappened();

    server.refuses = (_) => false;
    await tester.tap(button('Try again'));
    await settleOrFail(
      tester,
      done: () => button('Try again').evaluate().isEmpty,
      what: 'the photos read again',
    );
    expect(tiles, findsWidgets);
  });

  testWidgets('a library that never loaded says so with Try again', (
    tester,
  ) async {
    await open(tester);
    server.refuses = _photos;
    await photosTab(tester);
    await until(tester, button('Try again'), 'the notice');
    await until(tester, banner, 'the banner');

    expectOnlyTheBanner();
    expectSaysWhatHappened();
    server.refuses = (_) => false;
    await tester.tap(button('Try again'));
    await until(tester, tiles, 'the library');
  });

  testWidgets('in German the notice says the same shared sentence', (
    tester,
  ) async {
    tester.platformDispatcher.localesTestValue = const [Locale('de')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await open(tester);
    server.refuses = _photos;
    await photosTab(tester);
    await until(tester, button('Noch einmal versuchen'), 'the notice');
    await until(tester, banner, 'the banner');

    expect(
      find.text('Der Server hat deine Anmeldung nicht angenommen.'),
      findsOneWidget,
    );
  });

  testWidgets('a photo that cannot be read says what happened', (tester) async {
    await open(tester);
    await library(tester);
    server.refuses = _photos;
    await tester.tapAt(tester.getTopLeft(tiles.first) + const Offset(4, 4));
    await until(tester, button('Try again'), 'the notice');
    await until(tester, banner, 'the banner');

    expectSaysWhatHappened();
    expectOnlyTheBanner();
  });

  testWidgets('a refused search says what happened', (tester) async {
    await open(tester);
    await library(tester);
    await until(tester, find.byTooltip('Search'), 'the search button');
    await tester.tap(find.byTooltip('Search'));
    await until(tester, find.byType(EditableText), 'the search field');
    // Photos searches through the core's search.
    server.refuses = (path) => path == '/api/v1/search';
    await tester.enterText(find.byType(EditableText), 'hill');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await until(tester, banner, 'the banner');

    expectSaysWhatHappened();
    expectOnlyTheBanner();
  });

  testWidgets('an open photo stays, and goes with Sign in again', (
    tester,
  ) async {
    // The banner's button leads to a page that takes Hub's place.
    final signedInAgain = ValueNotifier(false);
    addTearDown(signedInAgain.dispose);
    await open(tester, away: signedInAgain);
    await library(tester);
    await tester.tapAt(tester.getTopLeft(tiles.first) + const Offset(4, 4));
    final viewer = find.byType(PhotosLibraryStillPreview);
    await until(tester, viewer, 'the viewer');
    // The viewer's own read: nothing else asks anything.
    await until(tester, find.byTooltip('Photo info'), "the viewer's actions");
    server.refuses = _photos;
    await tester.tap(find.byTooltip('Photo info'));
    await until(tester, banner, 'the banner');

    expect(viewer, findsOneWidget);
    expectOnlyTheBanner();

    await tester.tap(button('Sign in again'));
    await tester.pumpAndSettle();
    expect(signInAgain, 1);
    signedInAgain.value = true;
    await tester.pumpAndSettle();
    expect(viewer, findsNothing);
    expect(tiles, findsNothing);
    expect(banner, findsNothing);

    // Back as the same person, the photos load without a tap.
    server.refuses = (_) => false;
    signedInAgain.value = false;
    await until(tester, find.byType(NavigationBar), 'the new shell');
    await leaveHome(tester);
    await library(tester);
  });

  /// Opens the first photo, leaves Hub after [change] and waits until Hub has read again.
  Future<Finder> awayFromPhoto(
    WidgetTester tester,
    void Function() change,
  ) async {
    await open(tester);
    await library(tester);
    await tester.tapAt(tester.getTopLeft(tiles.first) + const Offset(4, 4));
    await until(tester, find.byTooltip('Photo info'), "the viewer's actions");
    change();
    final asked = server.asked.length;
    await comeBack(tester);
    await settleOrFail(
      tester,
      done: () => server.asked.length > asked,
      what: 'Hub to read again',
    );
    await tester.pump(const Duration(seconds: 2));
    await settle(tester);
    return find.byType(PhotosLibraryStillPreview);
  }

  testWidgets('an open photo stays after a moment away', (tester) async {
    final viewer = await awayFromPhoto(tester, () {});
    expect(viewer, findsOneWidget);
  });

  testWidgets('an open photo stays when the read on return is refused', (
    tester,
  ) async {
    final viewer = await awayFromPhoto(tester, () => server.refuses = _photos);
    await until(tester, banner, 'the banner');
    expect(viewer, findsOneWidget);
  });

  testWidgets('an open photo that is gone closes on return', (tester) async {
    final viewer = await awayFromPhoto(tester, () {
      photos
        ..libraryIds = [
          'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4e9',
        ]
        ..libraryVersion = 1;
    });
    await settleOrFail(
      tester,
      done: () => viewer.evaluate().isEmpty,
      what: 'the viewer to close',
    );
  });

  testWidgets('an open photo closes when access was taken', (tester) async {
    final viewer = await awayFromPhoto(tester, () => server.forbids = _photos);
    await settleOrFail(
      tester,
      done: () => viewer.evaluate().isEmpty && tiles.evaluate().isEmpty,
      what: 'the photo to go',
    );
  });

  testWidgets('an ended sign-in signs out with a photo open', (tester) async {
    await awayFromPhoto(
      tester,
      () => server
        ..refuses = _photos
        ..ended = true,
    );
    await settleOrFail(tester, done: () => signedOut > 0, what: 'the sign-out');
  });

  testWidgets('albums stay while refused', (tester) async {
    await open(tester);
    await library(tester);
    await tester.tap(find.widgetWithText(TextButton, 'Albums'));
    await until(tester, find.text('Hillside'), 'the albums');
    server.refuses = _photos;
    await comeBack(tester);
    await until(tester, banner, 'the banner');

    expect(find.text('Hillside'), findsWidgets);
    expectOnlyTheBanner();
    expectSaysWhatHappened();
  });

  testWidgets('photos the person may no longer see are removed', (
    tester,
  ) async {
    await open(tester);
    await library(tester);
    server.forbids = _photos;
    await pull(tester);
    await settleOrFail(
      tester,
      done: () => tiles.evaluate().isEmpty,
      what: 'the photos to go',
    );
  });

  testWidgets('Photos switched off takes what was kept with it', (
    tester,
  ) async {
    await open(tester);
    await library(tester);
    server.refuses = _photos;
    await pull(tester);
    await until(tester, button('Try again'), 'the notice');

    households.modules[homeId]!.removeWhere((m) => m['id'] == 'photos');
    await comeBack(tester);
    await settleOrFail(
      tester,
      done: () => tiles.evaluate().isEmpty,
      what: 'the photos to go',
    );
    expect(button('Try again'), findsNothing);
  });

  testWidgets('another person sees nothing of the photos before', (
    tester,
  ) async {
    final away = ValueNotifier(false);
    addTearDown(away.dispose);
    await open(tester, away: away);
    await library(tester);
    away.value = true;
    await tester.pumpAndSettle();

    final other = await tester.runAsync(
      () => signInTo(
        phone,
        server,
        account: 'stube:identity:account:sam',
        moreScopes: const ['photos:read'],
      ),
    );
    session = other!.session;
    sessions = other.sessions;
    server.refuses = _photos;
    await open(tester);
    await photosTab(tester);
    await until(tester, button('Try again'), 'the notice');
    expect(tiles, findsNothing);
  });

  testWidgets('an ended sign-in signs out from Photos', (tester) async {
    await open(tester);
    await library(tester);
    server
      ..refuses = _photos
      ..ended = true;
    await pull(tester);
    await settleOrFail(tester, done: () => signedOut > 0, what: 'the sign-out');
    expect(phone.secrets.values, isEmpty);
  });
}

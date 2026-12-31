// A load that is refused or fails keeps what is shown; only access that was really taken, or a
// sign-in that ended, removes it.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/refusing_server.dart';

const _says = 'Sign in again to view your albums.';
const _signIn = 'Sign in again';
const _tryAgain = 'Try again';

void main() {
  late Phone phone;
  late RefusingServer server;
  late List<AccountSession> signIns;
  late List<AccountSession> signOuts;

  setUp(() async {
    phone = await Phone.create();
    server = RefusingServer();
    signIns = [];
    signOuts = [];
  });
  tearDown(() => phone.dispose());

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(tester, done: done, what: what);

  Future<AccountSession> adopt(
    WidgetTester tester, {
    String account = subject,
  }) async {
    final adopted = await real(
      tester,
      () => phone
          .sessions(tokenClient: server.client)
          .adopt(serverAt(home), signedIn(account: account)),
    );
    return (adopted as SessionAdopted).session;
  }

  Future<void> show(
    WidgetTester tester,
    AccountSession session, {
    bool photosApp = true,
  }) async {
    tester.view
      ..physicalSize = const Size(1000, 1000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: server.client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (ended) async => signOuts.add(ended),
          onReauthenticate: photosApp ? signIns.add : null,
        ),
      ),
    );
    await settle(tester);
    await elapse(tester);
  }

  Future<AccountSession> showList(
    WidgetTester tester, {
    bool photosApp = true,
  }) async {
    await real(tester, phone.seed);
    final session = await adopt(tester);
    await show(tester, session, photosApp: photosApp);
    await until(
      tester,
      () => find.text('Summer').evaluate().isNotEmpty,
      'the album list',
    );
    return session;
  }

  Future<AccountSession> showAlbum(
    WidgetTester tester, {
    bool photosApp = true,
  }) async {
    final session = await showList(tester, photosApp: photosApp);
    await tester.tap(find.text('Summer'));
    await until(
      tester,
      () => find.byType(StubeMediaTile).evaluate().length == 2,
      'the album',
    );
    await elapse(tester);
    return session;
  }

  /// Lets a refused request refresh its token, which reads and writes real files, and ask again.
  Future<void> answered(WidgetTester tester) async {
    for (var round = 0; round < 5; round++) {
      await settle(tester);
      await elapse(tester);
    }
  }

  Future<void> refreshAlbum(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Refresh album contents'));
    await tester.pump();
    await answered(tester);
  }

  Finder button(String label) => find.ancestor(
    of: find.text(label),
    matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
  );

  int pictures(WidgetTester tester) => tester
      .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
      .where((tile) => tile.item.thumb != null)
      .length;

  void expectKept(WidgetTester tester) {
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
    expect(pictures(tester), 2);
  }

  testWidgets('a refused refresh keeps the album and offers both ways on', (
    tester,
  ) async {
    await showAlbum(tester);
    server.refuses = (url) => url.path.endsWith('/assets');
    await refreshAlbum(tester);

    expectKept(tester);
    expect(find.text(_says), findsOneWidget);
    expect(button(_tryAgain), findsOneWidget);
    expect(
      tester.getRect(button(_signIn)).top -
          tester.getRect(find.byType(StubeMessageBlock)).bottom,
      greaterThanOrEqualTo(8),
    );
    await tester.tap(button(_signIn));
    expect(signIns, hasLength(1));

    server.refuses = (_) => false;
    await tester.tap(button(_tryAgain));
    await answered(tester);
    expectKept(tester);
    expect(find.text(_says), findsNothing);
  });

  testWidgets('a failed refresh keeps the album without asking to sign in', (
    tester,
  ) async {
    await showAlbum(tester);
    server.fails = (url) => url.path.endsWith('/assets');
    await refreshAlbum(tester);

    expectKept(tester);
    expect(button(_tryAgain), findsOneWidget);
    expect(find.text(_signIn), findsNothing);
  });

  testWidgets('refused thumbnails keep the pictures already shown', (
    tester,
  ) async {
    await showAlbum(tester);
    server.refuses = (url) => url.path.contains('/thumbnail/');
    await refreshAlbum(tester);

    expectKept(tester);
    expect(find.text(_says), findsOneWidget);
  });

  for (final status in [403, 404]) {
    testWidgets('a $status removes the album', (tester) async {
      await showAlbum(tester);
      server
        ..status = status
        ..refuses = ((url) => url.path.endsWith('/assets'));
      await refreshAlbum(tester);

      expect(find.byType(StubeMediaTile), findsNothing);
    });
  }

  testWidgets('a sign-in the server ended removes the album', (tester) async {
    await showAlbum(tester);
    server
      ..refuses = ((_) => true)
      ..ended = true;
    await refreshAlbum(tester);

    expect(find.byType(StubeMediaTile), findsNothing);
    expect(signOuts, isNotEmpty);
  });

  testWidgets('a phone that lost its token removes the album', (tester) async {
    await showAlbum(tester);
    phone.secrets.values.clear();
    server.refuses = (url) => url.path.endsWith('/assets');
    await refreshAlbum(tester);

    expect(find.byType(StubeMediaTile), findsNothing);
  });

  testWidgets('another account sees nothing of a kept album', (tester) async {
    await showAlbum(tester);
    server.refuses = (url) => url.path.endsWith('/assets');
    await refreshAlbum(tester);
    expectKept(tester);

    server.refuses = (_) => true;
    final other = await adopt(tester, account: 'stube:identity:account:sam');
    await show(tester, other);

    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.text('Summer'), findsNothing);
  });

  /// The whole app, on the Albums tab: only there the list is pulled to refresh.
  Future<void> openAlbumsTab(
    WidgetTester tester, {
    Size size = const Size(500, 900),
  }) async {
    tester.view
      ..physicalSize = size
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await real(tester, phone.seed);
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(seconds: 2),
        browser: RefusingServer.browser0,
      ),
    );
    await settle(tester);
    await elapse(tester);
    await until(
      tester,
      () => find.text('Albums').evaluate().isNotEmpty,
      'the tabs',
    );
    await tester.tap(find.text('Albums').last);
    await until(
      tester,
      () => find.text('Summer').evaluate().isNotEmpty,
      'the album list',
    );
    await elapse(tester);
  }

  Future<void> pull(WidgetTester tester) async {
    await tester.fling(find.text('Summer'), const Offset(0, 400), 1000);
    // The pull's own animation, then the request: its spinner never settles on the test clock.
    for (var frame = 0; frame < 3; frame++) {
      await tester.pump(const Duration(seconds: 1));
    }
    await answered(tester);
  }

  testWidgets('a refused refresh keeps the days the album covers', (
    tester,
  ) async {
    await openAlbumsTab(tester);
    await tester.tap(find.text('Summer'));
    await until(
      tester,
      () => find.textContaining('1 January 2026').evaluate().isNotEmpty,
      'the days',
    );
    server.refuses = (url) => url.path.endsWith('/assets');
    // On a phone the refresh is in the menu; wide, it is a button.
    tester.view.physicalSize = const Size(1000, 900);
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.refresh).last);
    await tester.pump();
    await answered(tester);
    tester.view.physicalSize = const Size(500, 900);
    await answered(tester);

    expect(find.text(_says), findsOneWidget);
    expect(find.textContaining('1 January 2026'), findsOneWidget);
  });

  testWidgets('a refused album list keeps the albums', (tester) async {
    await openAlbumsTab(tester);
    server.refuses = (url) => url.path.endsWith('/albums');
    await pull(tester);

    expect(find.text('Summer'), findsOneWidget);
    expect(find.text(_says), findsOneWidget);
    expect(button(_signIn), findsOneWidget);

    server.refuses = (_) => false;
    await tester.tap(button(_tryAgain));
    await answered(tester);
    expect(find.text('Summer'), findsOneWidget);
    expect(find.text(_says), findsNothing);
  });

  for (final status in [403, 401]) {
    final ended = status == 401;
    testWidgets(
      'a ${ended ? 'sign-in that ended' : 'refusal of the albums as such'} '
      'removes the list',
      (tester) async {
        await openAlbumsTab(tester);
        server
          ..status = status
          ..ended = ended
          ..refuses = ((url) => url.path.endsWith('/albums'));
        await pull(tester);

        await until(
          tester,
          () => find.text('Summer').evaluate().isEmpty,
          'the list to go',
        );
      },
    );
  }

  testWidgets('a refused removal keeps the album', (tester) async {
    await showAlbum(tester);
    server.refuses = (url) => url.path.contains('/assets');
    await tester.longPress(find.byType(StubeMediaTile).first);
    await tester.pumpAndSettle();
    await tester.tap(
      find.ancestor(
        of: find.byWidgetPredicate(
          (w) =>
              w is Text && (w.semanticsLabel ?? w.data) == 'Remove from album',
        ),
        matching: find.byType(TextButton),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Remove'));
    await tester.pump();
    await answered(tester);

    expect(server.refused, isNotEmpty);
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
  });

  testWidgets('Hub still removes a refused album and list', (tester) async {
    await showAlbum(tester, photosApp: false);
    server.refuses = (url) => url.path.endsWith('/assets');
    await refreshAlbum(tester);

    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.text(_tryAgain), findsNothing);
  });
}

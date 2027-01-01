// The Library keeps its photos when a read is refused or fails; only access that was really
// taken, or a sign-in that ended, removes them.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/refusing_server.dart';

const _says = 'Sign in again to view your library.';
const _goOn = 'Sign in again to go on.';
const _signIn = 'Sign in again';
const _tryAgain = 'Try again';

void main() {
  late Phone phone;
  late RefusingServer server;

  setUp(() async {
    phone = await Phone.create();
    server = RefusingServer()..libraryFilled = true;
    RefusingServer.browser0.opened.clear();
  });
  tearDown(() => phone.dispose());

  /// The reads behind these waits write and read real files, which takes long on a busy runner.
  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(
        tester,
        done: done,
        what: what,
        timeout: const Duration(minutes: 1),
      );

  /// Lets a refused request refresh its token, which reads and writes real files, and ask again.
  Future<void> answered(WidgetTester tester) async {
    for (var round = 0; round < 5; round++) {
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
      await elapse(tester);
    }
  }

  int pictures(WidgetTester tester) => tester
      .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
      .where((tile) => tile.item.thumb != null)
      .length;

  void expectKept(WidgetTester tester) {
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
    expect(pictures(tester), 2);
  }

  Finder button(String label) => find.ancestor(
    of: find.text(label),
    matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
  );

  Future<void> open(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(500, 900)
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
    await until(tester, () => pictures(tester) == 2, 'the Library');
  }

  Future<void> drag(WidgetTester tester) => tester.fling(
    find.byType(StubeMediaTile).first,
    const Offset(0, 400),
    1000,
  );

  Future<void> pull(WidgetTester tester) async {
    await drag(tester);
    await answered(tester);
  }

  testWidgets('a refused pull keeps the library and offers both ways on', (
    tester,
  ) async {
    await open(tester);
    server.refuses = (url) => url.path.contains('/timeline/');
    // Waits for the notice itself: the fixed rounds of [answered] move the clock ahead of the real
    // reads on a busy runner, where the app then takes itself for offline.
    await drag(tester);
    await until(
      tester,
      () => find.text(_goOn).evaluate().isNotEmpty,
      'the notice',
    );

    expectKept(tester);
    expect(find.text(_goOn), findsOneWidget);
    expect(button(_signIn), findsOneWidget);
    expect(find.byType(SignedInScreen, skipOffstage: false), findsOneWidget);

    server.refuses = (_) => false;
    await tester.tap(button(_tryAgain));
    await until(
      tester,
      () => find.text(_goOn).evaluate().isEmpty,
      'the notice to go',
    );
    expectKept(tester);
    expect(find.text(_goOn), findsNothing);
  });

  testWidgets('a failed pull keeps the library without asking to sign in', (
    tester,
  ) async {
    await open(tester);
    server.fails = (url) => url.path.contains('/timeline/');
    await pull(tester);

    expectKept(tester);
    expect(button(_tryAgain), findsOneWidget);
    expect(find.text(_signIn), findsNothing);
  });

  testWidgets('a refused read on the way back to the tab keeps the library', (
    tester,
  ) async {
    await open(tester);
    await tester.tap(find.text('Albums').last);
    await until(
      tester,
      () => find.text('Summer').evaluate().isNotEmpty,
      'the albums',
    );
    server.refuses = (url) => url.path.contains('/timeline/');
    await tester.tap(find.text('Library').last);
    await answered(tester);

    expectKept(tester);
    expect(find.text(_goOn), findsOneWidget);
  });

  for (final status in [403, 404]) {
    testWidgets('a $status removes the library', (tester) async {
      await open(tester);
      server
        ..status = status
        ..refuses = ((url) => url.path.endsWith('/timeline/buckets'));
      await pull(tester);

      expect(find.byType(StubeMediaTile), findsNothing);
    });
  }

  testWidgets('a sign-in the server ended removes the library', (tester) async {
    await open(tester);
    server
      ..refuses = ((url) => url.path.contains('/timeline/'))
      ..ended = true;
    await pull(tester);
    // The refresh reads real files, which takes as long as it takes.
    await until(
      tester,
      () => find.byType(StubeMediaTile).evaluate().isEmpty,
      'the photos to go',
    );
  });

  testWidgets('a phone that lost its token removes the library', (
    tester,
  ) async {
    await open(tester);
    phone.secrets.values.clear();
    server.refuses = (url) => url.path.contains('/timeline/');
    await pull(tester);
    // The refresh reads real files, which takes as long as it takes.
    await until(
      tester,
      () => find.byType(StubeMediaTile).evaluate().isEmpty,
      'the photos to go',
    );
  });

  testWidgets('a first read that is refused says so in the middle', (
    tester,
  ) async {
    server.refuses = (_) => true;
    tester.view
      ..physicalSize = const Size(500, 900)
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
    await until(
      tester,
      () => find.text(_says).evaluate().isNotEmpty,
      'the message',
    );

    expect(find.byType(StubeMediaTile), findsNothing);
    expect(
      tester.getRect(find.byType(StubeMessageBlock)).center.dy,
      closeTo(450, 120),
    );
  });
}

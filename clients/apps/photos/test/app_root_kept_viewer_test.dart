// A photo or video stays open when a read is refused, says why and offers both ways on. Only
// access that was taken, or a sign-in that ended, closes it.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/refusing_server.dart';

const _says = 'Sign in again to go on.';
const _dialogTitle = 'Sign in again to view your library';

void main() {
  late Phone phone;
  late RefusingServer server;

  setUp(() async {
    phone = await Phone.create();
    server = RefusingServer()..libraryFilled = true;
    RefusingServer.browser0.opened.clear();
  });
  tearDown(() => phone.dispose());

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(tester, done: done, what: what);

  Future<void> answered(WidgetTester tester) async {
    for (var round = 0; round < 5; round++) {
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
      await elapse(tester);
    }
  }

  Finder button(String label) => find.ancestor(
    of: find.text(label),
    matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
  );

  Finder picture() =>
      find.byKey(const ValueKey('photos-library-still-zoom-surface'));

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
    await until(
      tester,
      () => find.byType(StubeMediaTile).evaluate().length == 2,
      'the Library',
    );
    await elapse(tester);
  }

  Future<void> openItem(WidgetTester tester, String id) async {
    await tester.tap(
      find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == id),
    );
    await answered(tester);
  }

  void expectOffered(WidgetTester tester) {
    expect(find.text(_says), findsOneWidget);
    expect(button('Sign in again'), findsOneWidget);
    expect(button('Try again'), findsOneWidget);
    expect(find.byType(SignInPanel), findsNothing);
    expect(find.byType(SignedInScreen, skipOffstage: false), findsOneWidget);
  }

  testWidgets('a refused photo says so in the viewer and loads on Try again', (
    tester,
  ) async {
    await open(tester);
    server.refuses = (url) => url.path.endsWith('/thumbnail/preview');
    await openItem(tester, photoId);

    expect(find.byType(PhotosLibraryStillPreview), findsOneWidget);
    expectOffered(tester);
    expect(tester.getCenter(find.text(_says)).dy, closeTo(450, 150));
    await tester.tap(button('Sign in again'));
    await until(
      tester,
      () => find.text(_dialogTitle).evaluate().isNotEmpty,
      'the sign-in question',
    );
    await tester.tap(find.byTooltip('Cancel sign-in'));
    await tester.pumpAndSettle();

    server.refuses = (_) => false;
    await tester.tap(button('Try again'));
    await answered(tester);
    expect(find.text(_says), findsNothing);
    expect(picture(), findsOneWidget);
  });

  testWidgets('a refused read on a shown photo keeps the photo', (
    tester,
  ) async {
    await open(tester);
    await openItem(tester, photoId);
    expect(picture(), findsOneWidget);
    server.refuses = (url) => url.path.contains('/assets/');
    await tester.tap(find.byTooltip('Photo info'));
    await answered(tester);

    expect(picture(), findsOneWidget);
    expectOffered(tester);

    server.refuses = (_) => false;
    await tester.tap(button('Try again'));
    await answered(tester);
    expect(find.text(_says), findsNothing);
    expect(picture(), findsOneWidget);
  });

  testWidgets('a refused video says so on its page', (tester) async {
    await open(tester);
    server.refuses = (url) => url.path.contains('/assets/');
    await openItem(tester, videoId);

    expect(find.byType(AppBar), findsWidgets);
    expectOffered(tester);
    await tester.pageBack();
    await answered(tester);
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
  });

  for (final (how, take) in <(String, void Function())>[
    ('a sign-in the server ended', () => server.ended = true),
    ('a phone that lost its token', () => phone.secrets.values.clear()),
  ]) {
    testWidgets('$how closes the photo', (tester) async {
      await open(tester);
      await openItem(tester, photoId);
      take();
      server.refuses = (url) => url.path.contains('/assets/');
      await tester.tap(find.byTooltip('Photo info'));
      await answered(tester);

      expect(picture(), findsNothing);
      expect(find.text(_says), findsNothing);
    });
  }

  for (final status in [403, 404]) {
    testWidgets('a $status closes the photo', (tester) async {
      await open(tester);
      await openItem(tester, photoId);
      server
        ..status = status
        ..refuses = ((url) => url.path.contains('/assets/'));
      await tester.tap(find.byTooltip('Photo info'));
      await answered(tester);

      expect(picture(), findsNothing);
    });
  }
}

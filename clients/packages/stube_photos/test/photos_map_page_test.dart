import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/photos_area_page.dart';
import 'package:stube_photos/src/photos_map_page.dart';
import 'package:stube_photos/src/photos_world_painter.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../stube_ui/test/support/bundled_font.dart';
import 'support/map_server.dart';
import 'support/photos_session.dart';

void main() {
  late Directory locks;
  late MapServer server;
  late int signIns;

  setUpAll(loadBundledFont);

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-map');
    server = MapServer();
    signIns = 0;
  });

  tearDown(() => locks.delete(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 12; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 15)),
      );
      await tester.pump(const Duration(milliseconds: 60));
    }
  }

  Future<void> show(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
    bool still = false,
    double text = 1,
  }) async {
    tester.view
      ..physicalSize = const Size(390, 760)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final AccountSession session = await sessionFor(tester, locks);
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        chosen: language,
        child: MaterialApp(
          theme: StubeTheme.light(),
          locale: language.locale,
          supportedLocales: const [Locale('en'), Locale('de')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context).copyWith(
              disableAnimations: still,
              textScaler: TextScaler.linear(text),
            ),
            child: child!,
          ),
          home: PhotosMapPage(
            session: session,
            httpClient: server.client,
            isCurrent: () => true,
            onAuthenticationFailure: (_) async {},
            onSignInAgain: (_) async => signIns++,
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await settle(tester);
  }

  Finder mark(String label) => find.bySemanticsLabel(label);

  PhotosWorldPainter painted(WidgetTester tester) => tester
      .widgetList<CustomPaint>(find.byType(CustomPaint))
      .map((paint) => paint.painter)
      .whereType<PhotosWorldPainter>()
      .single;

  testWidgets('shows a cluster with its place and count', (tester) async {
    await show(tester);

    expect(mark('Germany, 1,234 photos'), findsOneWidget);
    expect(mark('Denver, 1 photo'), findsOneWidget);
    expect(find.text('1,234'), findsOneWidget);
    expect(find.text('GeoNames, Natural Earth'), findsOneWidget);
    // Most photos are in the middle of it.
    final map = tester.getRect(find.byType(CustomPaint).first);
    expect(tester.getCenter(mark('Germany, 1,234 photos')).dx, map.center.dx);
    expect(server.asked('assets/${assetId(1)}/thumbnail/thumb'), hasLength(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets('zooms to a cluster and opens one that cannot be split', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, mark('Germany, 1,234 photos'));
    await settle(tester);

    expect(find.byType(PhotosAreaPage), findsNothing);
    expect(mark('Germany, 1,234 photos'), findsNothing);
    final asked = server.asked('map/clusters').last.queryParameters;
    expect(int.parse(asked['zoom']!), greaterThanOrEqualTo(2));

    await tap(tester, mark('Munich, 2 photos'));
    expect(find.widgetWithText(StubePageBar, 'Munich'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNWidgets(2));
    for (final path in ['timeline/buckets', 'timeline/buckets/2026-07']) {
      expect(
        server.asked(path).single.queryParameters['bbox'],
        server.close.single['area'],
      );
    }

    final zoom = server.asked('map/clusters').length;
    await tap(tester, find.byTooltip('Back to the map'));
    expect(mark('Munich, 2 photos'), findsOneWidget);
    expect(server.asked('map/clusters'), hasLength(zoom + 1));
  });

  testWidgets('a single photo opens at once', (tester) async {
    await show(tester);
    await tap(tester, mark('Denver, 1 photo'));
    expect(find.widgetWithText(StubePageBar, 'Denver'), findsOneWidget);
  });

  testWidgets('says that no photo has a place', (tester) async {
    server.far = [];
    await show(tester);
    expect(find.text('No photo has a place yet'), findsOneWidget);
    expect(find.textContaining('location turned on'), findsOneWidget);
  });

  testWidgets('offers another try after a failure', (tester) async {
    server.status = 0;
    await show(tester);
    expect(find.text('The map could not be loaded'), findsOneWidget);
    server.status = 200;
    await tap(tester, find.text('Try again'));
    expect(mark('Germany, 1,234 photos'), findsOneWidget);

    // Later, the photos that were read stay.
    server.status = 500;
    await tap(tester, find.byTooltip('Zoom in'));
    expect(find.text('The photos here could not be loaded.'), findsOneWidget);
    expect(mark('Germany, 1,234 photos'), findsOneWidget);
    server.status = 200;
    await tap(tester, find.text('Try again'));
    expect(find.text('The photos here could not be loaded.'), findsNothing);
  });

  testWidgets('a map that cannot be read can be tried again', (tester) async {
    server.basemapStatus = 503;
    await show(tester);
    expect(mark('Germany, 1,234 photos'), findsNothing);
    server.basemapStatus = 200;
    await tap(tester, find.text('Retry'));
    expect(mark('Germany, 1,234 photos'), findsOneWidget);
  });

  testWidgets('offers to sign in again', (tester) async {
    server.status = 401;
    await show(tester);
    await tap(tester, find.widgetWithText(FilledButton, 'Sign in again'));
    expect(signIns, 1);

    // The same when it ends later, and then the map is where it was.
    server.status = 200;
    await tap(tester, find.text('Try again'));
    await tap(tester, mark('Germany, 1,234 photos'));
    expect(mark('Munich, 2 photos'), findsOneWidget);
    server.status = 401;
    await tap(tester, find.byTooltip('Zoom in'));
    server.status = 200;
    await tap(tester, find.text('Try again'));
    expect(mark('Munich, 2 photos'), findsOneWidget);
  });

  testWidgets('moves by drag, pinch, wheel and buttons', (tester) async {
    await show(tester, still: true);
    final label = mark('Germany, 1,234 photos');
    final before = tester.getCenter(label);
    await tester.dragFrom(const Offset(60, 600), const Offset(50, 0));
    await tester.pump();
    final moved = tester.getCenter(label) - before;
    // The first pixels tell a drag from a tap.
    expect(moved.dx, inInclusiveRange(10, 50));
    expect(moved.dy, 0);

    final far = painted(tester).view.zoom;
    final one = await tester.startGesture(const Offset(150, 500));
    final other = await tester.startGesture(const Offset(240, 500), pointer: 7);
    await one.moveBy(const Offset(-50, 0));
    await other.moveBy(const Offset(50, 0));
    await one.moveBy(const Offset(-50, 0));
    await other.moveBy(const Offset(50, 0));
    await one.up();
    await other.up();
    await tester.pump();
    final pinched = painted(tester).view.zoom;
    expect(pinched, greaterThan(far + 0.5));

    final mouse = TestPointer(9, PointerDeviceKind.mouse)
      ..hover(const Offset(200, 500));
    await tester.sendEventToBinding(mouse.scroll(const Offset(0, -200)));
    await tester.pump();
    expect(painted(tester).view.zoom, closeTo(pinched + 0.6, 1e-6));

    await tap(tester, find.byTooltip('Zoom out'));
    expect(painted(tester).view.zoom, closeTo(pinched - 0.4, 1e-6));
    await tap(tester, find.byTooltip('Show the whole world'));
    expect(painted(tester).view.zoom, closeTo(far, 1e-6));
    final out = find.ancestor(
      of: find.byTooltip('Zoom out'),
      matching: find.byType(IconButton),
    );
    expect(tester.widget<IconButton>(out).onPressed, isNull);
  });

  testWidgets('asks once for a view that is moved through', (tester) async {
    await show(tester);
    final asked = server.asked('map/clusters').length;
    await tap(tester, find.byTooltip('Zoom in'));
    await settle(tester);
    expect(server.asked('map/clusters'), hasLength(asked + 1));
  });

  testWidgets('is in German and fits large text', (tester) async {
    await show(tester, language: StubeLanguage.german, text: 2);
    expect(find.text('Karte'), findsOneWidget);
    expect(mark('Germany, 1.234 Fotos'), findsOneWidget);
    expect(find.byTooltip('Ganze Welt zeigen'), findsOneWidget);
    expect(painted(tester).german, isTrue);
    expect(tester.takeException(), isNull);
  });
}

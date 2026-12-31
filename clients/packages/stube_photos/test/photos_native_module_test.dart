import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/photos_session.dart';

void main() {
  late Directory locks;
  late PhotosServer server;

  setUp(() {
    locks = Directory.systemTemp.createTempSync('stube-photos-module-');
    server = PhotosServer();
  });
  tearDown(() => locks.deleteSync(recursive: true));

  Future<PhotosNativeModule> module(
    WidgetTester tester, {
    String householdId = household,
    VoidCallback? onSignInAgain,
  }) async => PhotosNativeModule(
    session: await sessionFor(tester, locks, householdId: householdId),
    httpClient: server.client,
    onSignInAgain: onSignInAgain,
  );

  Future<void> show(
    WidgetTester tester,
    PhotosNativeModule module,
    NativeModuleContext ctx, {
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        // Above the navigator, as in Hub, so that the pages it opens have it too.
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: Scaffold(
          body: StubeUntranslated(
            child: Builder(builder: (context) => module.build(context, ctx)),
          ),
        ),
      ),
    );
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 40; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  List<String> reads() => [
    for (final r in server.requests)
      if (r.url.path.startsWith('/api/photos/')) r.url.path,
  ];

  testWidgets('photos_module_contract_range_matches_bridge', (tester) async {
    final photos = await module(tester);
    expect(photos.id, 'photos');
    expect(satisfiesContract(photos.contract, webContractVersion), isTrue);
    expect(satisfiesContract(photos.contract, '2.0.0'), isFalse);
  });

  testWidgets('build_shows_the_library_for_the_session_it_was_built_for', (
    tester,
  ) async {
    final photos = await module(tester);
    await show(tester, photos, FakeContext());
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(reads(), contains('/api/photos/v1/timeline/buckets'));
    final bearers = {
      for (final r in server.requests) r.headers['authorization'],
    };
    expect(bearers, {'Bearer ${accessFor(household)}'});
  });

  testWidgets('the_albums_button_says_how_many_are_new', (tester) async {
    server.newAlbums = 2;
    final photos = await module(tester);
    final ctx = FakeContext();
    await show(tester, photos, ctx);
    await settle(tester);

    expect(ctx.badges.last, 2);
    expect(
      find.descendant(
        of: find.widgetWithText(TextButton, 'Albums'),
        matching: find.text('2'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('the_library_is_in_german_inside_hub', (tester) async {
    final photos = await module(tester);
    await show(tester, photos, FakeContext(), language: StubeLanguage.german);
    await settle(tester);

    expect(find.widgetWithText(TextButton, 'Alben'), findsOneWidget);
    expect(find.text('1 Objekt'), findsOneWidget);

    await tester.tap(find.text('Alben'));
    await tester.pumpAndSettle();
    await settle(tester);
    expect(find.text('Meine Alben'), findsOneWidget);
    expect(find.byTooltip('Zurück'), findsOneWidget);
  });

  testWidgets('the_search_is_in_german_inside_hub', (tester) async {
    final session = await sessionFor(tester, locks);
    final photos = PhotosNativeModule(
      session: session,
      httpClient: server.client,
      discovery: DiscoveryAvailability(
        registry: ServerRegistry.release(httpClient: server.client),
        storedLookup: (_) => session.server,
      ),
    );
    await show(tester, photos, FakeContext(), language: StubeLanguage.german);
    await settle(tester);

    await tester.tap(find.byTooltip('Suche'));
    await tester.pumpAndSettle();
    expect(find.text('Durchsuche deine Fotos'), findsOneWidget);
    expect(find.byTooltip('Zurück'), findsOneWidget);
  });

  testWidgets('a_context_of_another_household_loads_nothing', (tester) async {
    final photos = await module(tester);
    await show(tester, photos, FakeContext(householdId: otherHousehold));
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(find.text("Photos wasn't opened"), findsOneWidget);
    expect(server.requests, isEmpty);
  });

  testWidgets('a_context_of_another_account_loads_nothing', (tester) async {
    final photos = await module(tester);
    await show(
      tester,
      photos,
      FakeContext(accountId: 'stube:identity:account:bea'),
    );
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.requests, isEmpty);
  });

  testWidgets('a_context_of_another_module_loads_nothing', (tester) async {
    final photos = await module(tester);
    await show(tester, photos, FakeContext(moduleId: 'files'));
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.requests, isEmpty);
  });

  testWidgets('an_ended_context_loads_nothing', (tester) async {
    final photos = await module(tester);
    final ctx = FakeContext()..end();
    await show(tester, photos, ctx);
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(server.requests, isEmpty);
  });

  testWidgets('a_session_that_ends_closes_the_library', (tester) async {
    final photos = await module(tester);
    final ctx = FakeContext();
    final gate = Completer<void>();
    server.heldMonth['2026-07'] = gate;
    await show(tester, photos, ctx);
    await settle(tester);
    expect(find.byType(PhotosLibraryScreen), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);

    ctx.end();
    await tester.pump();
    gate.complete();
    await settle(tester);

    expect(find.byType(PhotosLibraryScreen), findsNothing);
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

import 'dart:convert';
import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/bundled_font.dart';

void main() {
  late Directory locks;
  setUp(() => locks = Directory.systemTemp.createTempSync('albums-header'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Widget signedIn(AccountSession session, http.Client client, Widget pill) =>
      MaterialApp(
        theme: StubeTheme.light(),
        home: SignedInScreen(
          session: session,
          httpClient: client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          libraryContentBuilder: (_) => const Text('The Library'),
          backupPill: (_) => pill,
        ),
      );

  http.Client emptyHome() {
    final client = MockClient(
      (_) async => http.Response(
        jsonEncode({'items': <Object>[], 'next_cursor': null}),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );
    addTearDown(client.close);
    return client;
  }

  Future<void> openAlbums(
    WidgetTester tester, {
    required Size size,
    double textScale = 1,
    Widget pill = const Text('The pill'),
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final session = await albumSession(
      tester,
      accountId: 'stube:identity:account:alex',
      locks: locks,
    );
    await tester.pumpWidget(signedIn(session, emptyHome(), pill));
    await settle(tester);
    await tester.tap(find.text('Albums'));
    await settle(tester);
  }

  Finder inBar(Finder finder) =>
      find.descendant(of: find.byType(AppBar), matching: finder);

  testWidgets('a_phone_has_the_pill_and_a_round_new_album_button_on_top', (
    tester,
  ) async {
    await openAlbums(tester, size: const Size(390, 844));

    expect(inBar(find.text('The pill')), findsOneWidget);
    final add = inBar(find.byTooltip('New album'));
    expect(add, findsOneWidget);
    expect(find.text('New album'), findsNothing);
    // The plus is drawn in the colour made to sit on the button.
    expect(
      tester.widget<Icon>(find.byIcon(Icons.add)).color,
      StubeTheme.light().colorScheme.onPrimary,
    );
    expect(
      tester.getSize(find.ancestor(of: add, matching: find.byType(IconButton))),
      const Size(48, 48),
    );

    await tester.tap(add);
    await settle(tester);
    expect(find.byType(TextField), findsWidgets);
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(inBar(find.byTooltip('New album')), findsOneWidget);
  });

  testWidgets('the_new_album_page_shows_an_arch_named_as_one_types', (
    tester,
  ) async {
    await openAlbums(tester, size: const Size(390, 844));
    await tester.tap(find.byTooltip('New album'));
    await settle(tester);

    final preview = find.byKey(const ValueKey('new-album-preview'));
    final arch = find.descendant(
      of: preview,
      matching: find.byType(PhotosAlbumCover),
    );
    expect(tester.widget<PhotosAlbumCover>(arch).archHeight, isNotNull);
    expect(tester.getCenter(arch).dx, 195);
    final field = find.widgetWithText(TextField, 'Album name');
    expect(
      tester.getRect(preview).bottom,
      lessThanOrEqualTo(tester.getRect(field).top),
    );

    await tester.enterText(field, 'Summer');
    await tester.pump();
    final name = find.descendant(of: preview, matching: find.text('Summer'));
    expect(tester.getCenter(name).dx, closeTo(195, 0.5));
    // The field says the name to a screen reader; this is a picture of it.
    expect(
      find.ancestor(of: name, matching: find.byType(ExcludeSemantics)),
      findsWidgets,
    );
  });

  testWidgets('large_text_on_a_small_phone_leaves_the_arch_out_of_new_album', (
    tester,
  ) async {
    await openAlbums(tester, size: const Size(320, 640), textScale: 2);
    await tester.tap(find.byTooltip('New album'));
    await settle(tester);

    expect(find.byKey(const ValueKey('new-album-preview')), findsNothing);
    expect(find.widgetWithText(TextField, 'Album name'), findsOneWidget);
  });

  testWidgets('a_wide_window_names_the_new_album_button', (tester) async {
    await openAlbums(tester, size: const Size(834, 1194));

    expect(
      inBar(find.widgetWithText(FilledButton, 'New album')),
      findsOneWidget,
    );
    expect(find.text('New album'), findsOneWidget);
  });

  testWidgets('new_album_is_only_offered_for_my_albums', (tester) async {
    await openAlbums(tester, size: const Size(390, 844));

    await tester.tap(find.text('Shared with me'));
    await settle(tester);
    expect(find.byTooltip('New album'), findsNothing);
  });

  testWidgets('the_title_line_fits_a_small_phone_with_large_text', (
    tester,
  ) async {
    // The pill is its icon alone where its words do not fit.
    await openAlbums(
      tester,
      size: const Size(320, 568),
      textScale: 2,
      pill: const SizedBox(width: 48, height: 48),
    );

    expect(inBar(find.byTooltip('New album')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a_new_account_takes_over_the_new_album_button', (tester) async {
    await openAlbums(tester, size: const Size(390, 844));
    PhotosNewAlbumAction action() => tester
        .widget<PhotosLibraryNavigation>(find.byType(PhotosLibraryNavigation))
        .newAlbum!;
    final before = action().onPressed!;

    final other = await albumSession(
      tester,
      accountId: 'stube:identity:account:kim',
      locks: locks,
    );
    await tester.pumpWidget(
      signedIn(other, emptyHome(), const Text('The pill')),
    );
    await settle(tester);

    // A press still held from the old account's list does nothing.
    before();
    await settle(tester);
    expect(tester.takeException(), isNull);
    expect(find.text('Cancel'), findsNothing);
    expect(action().onPressed, isNot(before));
  });

  testWidgets('a_list_that_goes_away_takes_its_offer_back', (tester) async {
    final action = PhotosNewAlbumAction();
    addTearDown(action.dispose);
    final session = await albumSession(
      tester,
      accountId: 'stube:identity:account:alex',
      locks: locks,
    );
    final client = emptyHome();
    Widget host(Widget body) => MaterialApp(
      theme: StubeTheme.light(),
      home: Scaffold(body: body),
    );
    await tester.pumpWidget(
      host(
        OwnerAlbumsSection(
          session: session,
          httpClient: client,
          isSessionActive: (_) => true,
          onAuthenticationFailure: (_) async {},
          retryDeadline: (_) => null,
          onRetryAfter: (_, _) {},
          newAlbum: action,
        ),
      ),
    );
    await settle(tester);
    expect(action.offered, isTrue);
    var told = 0;
    action.addListener(() => told++);

    await tester.pumpWidget(host(const SizedBox.shrink()));
    await tester.pump();

    expect(action.offered, isFalse);
    expect(action.onPressed, isNull);
    expect(told, 1);
    expect(tester.takeException(), isNull);
  });

  group('the title line with the backup pill', () {
    setUpAll(() async {
      TestWidgetsFlutterBinding.ensureInitialized();
      await loadBundledFont();
    });

    final ran = DateTime(2026, 7, 19, 12);
    // The longest words the pill has, and the longest it falls back to.
    final summaries = <String, BackupSummary>{
      'Backed up Sun, Jul 19 at 12:00 PM': BackupSummary(
        BackupPillKind.backedUp,
        at: ran,
      ),
      'Backup needs you': const BackupSummary(BackupPillKind.needsYou),
    };
    const phones = <(Size, double)>[
      (Size(390, 844), 1),
      (Size(360, 780), 1),
      (Size(320, 568), 2),
      // Where the button has words.
      (Size(600, 900), 1),
      (Size(600, 900), 2),
    ];
    for (final (size, textScale) in phones) {
      for (final MapEntry(key: spoken, value: summary) in summaries.entries) {
        testWidgets('${size.width.round()} at ${textScale}x, $spoken', (
          tester,
        ) async {
          final semantics = tester.ensureSemantics();
          await openAlbums(
            tester,
            size: size,
            textScale: textScale,
            pill: BackupPill(
              read: () async => summary,
              running: () => false,
              onOpen: () {},
              now: () => ran.add(const Duration(days: 3, hours: 2)),
            ),
          );

          expect(tester.takeException(), isNull);
          final said = find.bySemanticsLabel(spoken);
          expect(said, findsOneWidget);
          // On a narrow phone at large text the pill has a line below the bar.
          final below = textScale >= 1.5 && size.width < 400;
          expect(inBar(said), below ? findsNothing : findsOneWidget);
          if (below) {
            expect(
              tester.getRect(find.byType(BackupPill)).top,
              greaterThanOrEqualTo(
                tester.getRect(find.byType(AppBar).first).bottom,
              ),
            );
          }
          final title = tester.renderObject<RenderParagraph>(
            inBar(find.text('Albums')),
          );
          expect(
            title.size.width,
            greaterThanOrEqualTo(
              title.getMaxIntrinsicWidth(double.infinity).floorToDouble(),
            ),
            reason: 'the title is shown in full',
          );
          Size button(String tooltip) => tester.getSize(
            find.ancestor(
              of: inBar(find.byTooltip(tooltip)),
              matching: find.byType(IconButton),
            ),
          );
          if (size.width < 600) {
            expect(button('New album'), const Size(48, 48));
          } else {
            final add = tester.getRect(
              inBar(find.widgetWithText(FilledButton, 'New album')),
            );
            expect(add.right, lessThanOrEqualTo(size.width));
          }
          expect(button('Account').width, greaterThanOrEqualTo(48));
          if (!below) {
            final pill = tester.getRect(find.byType(BackupPill));
            final add = tester.getRect(
              inBar(
                size.width < 600
                    ? find.ancestor(
                        of: find.byTooltip('New album'),
                        matching: find.byType(IconButton),
                      )
                    : find.byType(FilledButton),
              ),
            );
            expect(add.left - pill.right, greaterThanOrEqualTo(8));
            expect(
              pill.left,
              greaterThanOrEqualTo(title.localToGlobal(Offset.zero).dx),
            );
          }
          semantics.dispose();
        });
      }
    }
  });
}

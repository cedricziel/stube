import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChrome;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart' show settleOrFail;
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const _account = 'stube:core:account:';
const _asset = 'stube:photos:asset:00000000-0000-7000-8000-00000000000';

void main() {
  late Directory locks;
  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    await loadBundledFont();
  });
  setUp(() => locks = Directory.systemTemp.createTempSync('album-cover'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens one album holding [days] of July; the returned list holds the
  /// thumbnail variants read.
  Future<List<String>> open(
    WidgetTester tester, {
    Size size = const Size(390, 844),
    double textScale = 1,
    bool cover = true,
    String role = 'owner',
    List<String> days = const ['2026-07-12', '2026-07-19'],
    String? nextCursor,
    String title = 'Summer by the lake',
    bool coverRefused = false,
    List<String>? signedOut,
    List<String>? accounts = const [],
    bool everyone = false,
    bool shared = false,
    bool Function()? audienceFails,
    Brightness brightness = Brightness.light,
    Future<void>? previewHeld,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.view.padding = const FakeViewPadding(top: 24);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final variants = <String>[];
    http.Response json(Object body) => http.Response(
      jsonEncode(body),
      200,
      headers: {'content-type': 'application/json'},
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (path.contains('/thumbnail/')) {
        variants.add(path.split('/').last);
        if (path.endsWith('/preview')) await previewHeld;
        if (coverRefused) {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:unauthenticated',
              'title': 'Sign in required',
              'status': 401,
            }),
            401,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        // Its own bytes, as from a server: one list would make the preview the thumbnail.
        return http.Response.bytes(Uint8List.fromList(jpegBaseline420), 200);
      }
      if (path.endsWith('/assets')) {
        return json({
          'items': [
            for (final (index, day) in days.indexed)
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': '$_asset${index + 1}',
                'kind': 'photo',
                'taken_local': '${day}T10:00:00',
                'thumb_v': 'v1',
              },
          ],
          'next_cursor': nextCursor,
        });
      }
      if (path.endsWith('/albums/${_album.split(':').last}')) {
        if (audienceFails?.call() ?? false) return http.Response('', 503);
        return json({
          if (accounts != null)
            'audience': {
              'everyone': everyone,
              'accounts': [for (final name in accounts) '$_account$name'],
            },
          'count': days.length,
          'created_at': '2026-01-01T00:00:00Z',
          'description': '',
          'id': _album,
          'revision': 1,
          'role': role,
          'shared': false,
          'sort': 'taken_desc',
          'title': title,
          'updated_at': '2026-07-20T00:00:00Z',
        });
      }
      if (path == '/api/v1/household/members') {
        return json({
          'items': [
            for (final name in ['Jonas', 'Ilse', 'Kim', 'Lea'])
              {
                'id': '$_account${name.toLowerCase()}',
                'username': name.toLowerCase(),
                'email': null,
                'display_name': name,
                'role': 'member',
              },
          ],
          'next_cursor': null,
        });
      }
      return http.Response('', 404);
    });
    addTearDown(client.close);
    final session = await albumSession(
      tester,
      accountId: 'stube:identity:account:alex',
      locks: locks,
      revoked: coverRefused,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: brightness == Brightness.light
            ? StubeTheme.light()
            : StubeTheme.dark(),
        home: Scaffold(
          body: OwnerAlbumContentsView(
            fillsPage: true,
            album: PhotosAlbumSummary(
              count: days.length,
              description: '',
              id: _album,
              role: role,
              shared: shared,
              title: title,
              updatedAt: DateTime.utc(2026, 7, 20),
              cover: cover ? '${_asset}9' : null,
            ),
            ownerName: role == 'owner' ? null : 'Robin',
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (session) async =>
                signedOut?.add(session.record.accountId),
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
            onBack: () {},
            onEdit: () {},
          ),
        ),
      ),
    );
    await settle(tester);
    return variants;
  }

  final header = find.byKey(const ValueKey('album-cover-header'));
  final picture = find.descendant(of: header, matching: find.byType(Image));
  Finder inHeader(String words) =>
      find.descendant(of: header, matching: find.text(words));
  const buttons = [
    'Back to Albums',
    'Share album Summer by the lake',
    'More actions',
  ];
  final july28 = [for (var i = 1; i <= 28; i++) '2026-07-${10 + i % 9}'];

  /// How far the header shrinks before it is only a bar.
  double shrink(WidgetTester tester) =>
      tester.getSize(header).height - (24 + kToolbarHeight);

  testWidgets('the_cover_is_an_arch_in_the_middle_of_a_phone', (tester) async {
    final variants = await open(tester);

    expect(tester.getTopLeft(header), Offset.zero);
    final arch = tester.getRect(picture);
    expect(arch.size, const Size(192, 240));
    expect(arch.center.dx, 195);
    // Below the bar, whose buttons lie on no picture.
    expect(arch.top, greaterThanOrEqualTo(24 + kToolbarHeight));
    final corners =
        tester
                .widget<ClipRRect>(
                  find.ancestor(of: picture, matching: find.byType(ClipRRect)),
                )
                .borderRadius
            as BorderRadius;
    expect(corners.topLeft, const Radius.circular(96));
    expect(corners.bottomLeft.x, lessThan(24));
    expect(variants, contains('preview'));
    for (final words in ['Summer by the lake', '12–19 July 2026 · 2 items']) {
      final at = tester.getRect(inHeader(words));
      expect(at.center.dx, closeTo(195, 0.5), reason: words);
      expect(at.top, greaterThan(arch.bottom), reason: words);
    }
    expect(find.byType(StubePageBar), findsNothing);
    for (final tooltip in buttons) {
      final button = find.byTooltip(tooltip);
      expect(button, findsOneWidget);
      final target = find.ancestor(
        of: button,
        matching: find.byType(IconButton),
      );
      expect(tester.getSize(target).shortestSide, greaterThanOrEqualTo(48));
      expect(tester.getRect(button).top, greaterThanOrEqualTo(24));
      expect(tester.getRect(button).bottom, lessThanOrEqualTo(arch.top));
    }
  });

  testWidgets('a_small_phone_still_shows_pictures_under_the_arch', (
    tester,
  ) async {
    await open(tester, size: const Size(320, 640), days: july28);

    expect(tester.getSize(picture).height, closeTo(640 * 0.32, 0.5));
    final tile = tester.getRect(find.byType(StubeMediaTile).first);
    expect(tile.top, lessThan(640 - tile.height / 2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('large_text_on_a_small_phone_keeps_pictures_on_the_screen', (
    tester,
  ) async {
    await open(tester, size: const Size(320, 640), textScale: 2, days: july28);

    expect(picture, findsNothing);
    expect(find.byType(StubeMediaTile), findsWidgets);
    expect(
      tester.getRect(find.byType(StubeMediaTile).first).top,
      lessThan(640 - 80),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the_cover_stays_while_its_larger_picture_is_decoded', (
    tester,
  ) async {
    final preview = Completer<void>();
    await open(tester, days: july28, previewHeld: preview.future);
    ImageProvider asked() => tester.widget<Image>(picture).image;
    bool drawn() => tester
        .widgetList<RawImage>(
          find.descendant(of: picture, matching: find.byType(RawImage)),
        )
        .any((raw) => raw.image != null);
    await settleOrFail(tester, done: drawn, what: 'the thumbnail in the arch');
    final thumbnail = asked();

    preview.complete();
    // Stop at the first frame that asks for the preview, before it is decoded.
    await settleOrFail(
      tester,
      done: () => asked() != thumbnail,
      what: 'the preview in the arch',
    );

    expect(asked(), isNot(thumbnail), reason: 'the preview took its place');
    expect(drawn(), isTrue, reason: 'the arch does not blank meanwhile');
  });

  testWidgets('the_bar_title_fades_in_as_the_cover_shrinks', (tester) async {
    await open(tester, days: july28);
    final scroll = tester.state<ScrollableState>(find.byType(Scrollable).first);
    final way = shrink(tester);
    double barTitle() {
      final opacity = find.byKey(const ValueKey('album-cover-bar-title'));
      return opacity.evaluate().isEmpty
          ? 0
          : tester.widget<Opacity>(opacity).opacity;
    }

    scroll.position.jumpTo(way * 0.4);
    await tester.pump();
    expect(barTitle(), 0);
    scroll.position.jumpTo(way * 0.75);
    await tester.pump();
    expect(barTitle(), closeTo(0.5, 0.01));
    scroll.position.jumpTo(way);
    await tester.pump();
    expect(barTitle(), 1);
  });

  testWidgets('a_refused_cover_ends_an_empty_album_in_sign_in', (tester) async {
    final signedOut = <String>[];
    await open(
      tester,
      days: const [],
      coverRefused: true,
      signedOut: signedOut,
    );
    // Refreshing the session takes real file access, so the number of turns it
    // needs depends on the disk: wait for the sign-out itself.
    await settleOrFail(
      tester,
      done: () => signedOut.isNotEmpty,
      what: 'the sign-out',
    );
    expect(signedOut, contains('stube:identity:account:alex'));
  });

  testWidgets('the_other_actions_are_in_the_menu', (tester) async {
    await open(tester);
    await tester.tap(find.byTooltip('More actions'));
    await settle(tester);
    expect(find.text('Add photos'), findsNothing);
    for (final action in [
      'Edit album Summer by the lake',
      'Show favourites only',
      'Refresh album contents',
    ]) {
      expect(find.text(action), findsOneWidget);
    }
  });

  testWidgets('scrolling_shrinks_the_cover_to_a_bar', (tester) async {
    await open(tester, days: july28);
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -500));
    await settle(tester);

    expect(tester.getSize(header), const Size(390, 24 + kToolbarHeight));
    expect(picture, findsNothing);
    expect(inHeader('Summer by the lake'), findsOneWidget);
    expect(find.byTooltip('Back to Albums').hitTestable(), findsOneWidget);
    expect(find.byTooltip('More actions').hitTestable(), findsOneWidget);
  });

  for (final brightness in Brightness.values) {
    testWidgets('the_status_bar_stays_readable_in_the_${brightness.name}', (
      tester,
    ) async {
      await open(tester, brightness: brightness);
      // Android reads the icon brightness, iOS the brightness behind them.
      final style = SystemChrome.latestStyle!;
      expect(style.statusBarBrightness, brightness);
      expect(style.statusBarIconBrightness, isNot(brightness));
    });
  }

  testWidgets('an_album_without_a_cover_shows_its_first_photo', (tester) async {
    await open(tester, cover: false);

    expect(picture, findsOneWidget);
    expect(tester.getSize(picture), const Size(192, 240));
  });

  testWidgets('an_empty_album_has_a_low_header', (tester) async {
    await open(tester, cover: false, days: const []);

    expect(picture, findsNothing);
    expect(tester.getSize(header).height, lessThan(180));
  });

  final row = find.byKey(const ValueKey('album-people-row'));
  Finder inRow(Finder finder) => find.descendant(of: row, matching: finder);
  final add = inRow(find.widgetWithText(TextButton, 'Add'));

  testWidgets('a_guest_has_no_share_button_and_sees_who_shared', (
    tester,
  ) async {
    await open(tester, role: 'viewer', accounts: null, shared: true);
    expect(find.byTooltip('Share album Summer by the lake'), findsNothing);
    expect(find.text('12–19 July 2026 · 2 items'), findsOneWidget);
    expect(inRow(find.text('Shared by Robin')), findsOneWidget);
    expect(inRow(find.text('R')), findsOneWidget);
    expect(add, findsNothing);
  });

  for (final (name, accounts, everyone, words, initials) in [
    ('nobody', <String>[], false, 'Only you can see this album', <String>[]),
    (
      'two_people',
      ['jonas', 'ilse'],
      false,
      'Shared with Jonas and Ilse',
      ['J', 'I'],
    ),
    (
      'more_than_three',
      ['jonas', 'ilse', 'kim', 'lea'],
      false,
      'Shared with Jonas, Ilse and 2 others',
      ['J', 'I', 'K'],
    ),
    (
      'the_household',
      <String>[],
      true,
      'Shared with everyone at home',
      <String>[],
    ),
  ]) {
    testWidgets('the_row_names_$name', (tester) async {
      await open(tester, accounts: accounts, everyone: everyone);
      expect(inRow(find.text(words)), findsOneWidget);
      expect(inRow(find.byType(CircleAvatar)), findsNWidgets(initials.length));
      for (final initial in initials) {
        expect(inRow(find.text(initial)), findsOneWidget);
      }
      // Under the cover, above the pictures.
      expect(tester.getTopLeft(row).dy, tester.getSize(header).height);
    });
  }

  testWidgets('an_unknown_audience_promises_nothing', (tester) async {
    // An older server does not say who sees the album.
    await open(tester, accounts: null);

    expect(find.textContaining('Only you'), findsNothing);
  });

  testWidgets('add_opens_the_picker_from_the_row', (tester) async {
    await open(tester);
    expect(tester.getSize(add).height, greaterThanOrEqualTo(48));
    expect(
      tester.getTopRight(add).dx,
      greaterThan(tester.getSize(row).width - 24),
    );
    final semantics = tester.ensureSemantics();
    expect(find.bySemanticsLabel('Add photos'), findsOneWidget);
    semantics.dispose();
    await tester.tap(add);
    await settle(tester);
    expect(find.widgetWithText(AppBar, 'Add photos'), findsOneWidget);
  });

  testWidgets('the_row_fits_large_text_on_a_narrow_phone', (tester) async {
    await open(
      tester,
      size: const Size(320, 640),
      textScale: 2,
      accounts: ['jonas', 'ilse', 'kim', 'lea'],
    );
    expect(tester.takeException(), isNull);
    expect(add.hitTestable(), findsOneWidget);
  });

  testWidgets('the_row_follows_a_change_in_sharing', (tester) async {
    final accounts = <String>[];
    await open(tester, accounts: accounts);
    expect(inRow(find.text('Only you can see this album')), findsOneWidget);
    await tester.tap(find.byTooltip('Share album Summer by the lake'));
    await settle(tester);
    accounts.add('kim');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.tap(
      find
          .byWidgetPredicate((w) => w is StubeIcon && w.name == 'chevron-left')
          .last,
    );
    await settle(tester);
    expect(inRow(find.text('Shared with Kim')), findsOneWidget);
  });

  // Words that say nobody else sees the album may only come from the server.
  final onlyYou = find.textContaining('Only you');

  testWidgets('a_failed_read_after_sharing_claims_nothing', (tester) async {
    var fails = false;
    await open(tester, audienceFails: () => fails);
    await tester.tap(find.byTooltip('Share album Summer by the lake'));
    await settle(tester);
    fails = true;
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.tap(
      find
          .byWidgetPredicate((w) => w is StubeIcon && w.name == 'chevron-left')
          .last,
    );
    await settle(tester);
    expect(onlyYou, findsNothing);
    // What the person may do is still offered.
    expect(add, findsOneWidget);
  });

  for (final (name, shared) in [
    ('shared', true),
    ('not_known_to_be_shared', false),
  ]) {
    testWidgets('an_audience_that_cannot_be_read_of_an_album_$name', (
      tester,
    ) async {
      await open(tester, shared: shared, audienceFails: () => true);
      expect(onlyYou, findsNothing);
      expect(
        find.textContaining('· Shared'),
        shared ? findsOneWidget : findsNothing,
      );
    });
  }

  testWidgets('the_line_under_the_title_says_that_an_own_album_is_shared', (
    tester,
  ) async {
    await open(tester, accounts: ['kim']);
    expect(find.text('12–19 July 2026 · 2 items · Shared'), findsOneWidget);
  });

  testWidgets('a_wide_window_has_no_people_row', (tester) async {
    await open(tester, size: const Size(834, 1194), accounts: ['jonas']);
    expect(row, findsNothing);
    expect(find.byTooltip('Add photos'), findsOneWidget);
  });

  for (final (name, days, cursor, line) in [
    ('one_day', ['2026-07-12', '2026-07-12'], null, '12 Jul'),
    ('two_years', ['2025-12-30', '2026-01-04'], null, '–'),
    ('more_to_load', ['2026-07-12', '2026-07-19'], 'next', '2 items'),
  ]) {
    testWidgets('the_dates_of_$name', (tester) async {
      await open(tester, days: days, nextCursor: cursor);
      expect(
        find.descendant(of: header, matching: find.textContaining(line)),
        findsOneWidget,
      );
      if (cursor != null) {
        expect(find.textContaining('July'), findsNothing);
      }
    });
  }

  testWidgets('a_wide_window_keeps_its_bar', (tester) async {
    await open(tester, size: const Size(834, 1194));
    expect(header, findsNothing);
    expect(find.byType(StubePageBar), findsOneWidget);
  });

  testWidgets('large_text_fits_a_narrow_phone', (tester) async {
    await open(
      tester,
      size: const Size(320, 640),
      textScale: 2,
      title: 'Summer by the lake with everyone',
    );
    expect(tester.takeException(), isNull);
    expect(tester.getSize(header).height, greaterThanOrEqualTo(250));
    // The words stay below the buttons.
    expect(
      tester
          .getTopLeft(
            find.descendant(
              of: header,
              matching: find.textContaining('Summer by'),
            ),
          )
          .dy,
      greaterThanOrEqualTo(24 + kToolbarHeight),
    );
  });

  testWidgets('an_empty_album_keeps_its_cover', (tester) async {
    await open(tester, days: const []);
    expect(header, findsOneWidget);
    expect(find.text('No photos in this album'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  for (final scale in [1.0, 1.3, 2.0]) {
    testWidgets('a_long_album_name_stands_whole_in_the_bar_at_$scale', (
      tester,
    ) async {
      const name = 'Wochenende am See mit Oma und Opa';
      await open(tester, title: name, textScale: scale, days: july28);
      final scroll = tester.state<ScrollableState>(
        find.byType(Scrollable).first,
      );
      scroll.position.jumpTo(shrink(tester));
      await tester.pump();

      final words = find.descendant(
        of: find.byKey(const ValueKey('album-cover-bar-title')),
        matching: find.text(name),
      );
      expect(
        tester.renderObject<RenderParagraph>(words).didExceedMaxLines,
        isFalse,
      );
      // Inside its toolbar, under the status bar.
      final shown = tester.getRect(words);
      expect(shown.top, greaterThanOrEqualTo(24));
      expect(shown.bottom, lessThanOrEqualTo(24 + kToolbarHeight));
    });
  }
}

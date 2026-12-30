import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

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
        return http.Response.bytes(jpegBaseline420, 200);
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
  Color? colourOf(WidgetTester tester, String words) => tester
      .widget<Text>(find.descendant(of: header, matching: find.text(words)))
      .style
      ?.color;
  final white = Color(
    StubeTheme.light().extension<StubeTokens>()!.colors.onMedia,
  );

  testWidgets('the_cover_fills_the_top_of_a_phone', (tester) async {
    final variants = await open(tester);

    expect(tester.getTopLeft(header), Offset.zero);
    expect(tester.getSize(header), const Size(390, 250));
    expect(tester.getSize(picture), const Size(390, 250));
    expect(variants, contains('preview'));
    expect(colourOf(tester, 'Summer by the lake'), white);
    expect(colourOf(tester, '12–19 July 2026 · 2 items'), white);
    expect(find.byType(StubePageBar), findsNothing);
    for (final tooltip in [
      'Back to Albums',
      'Share album Summer by the lake',
      'More actions',
    ]) {
      final button = find.byTooltip(tooltip);
      expect(button, findsOneWidget);
      final target = find.ancestor(
        of: button,
        matching: find.byType(IconButton),
      );
      expect(tester.getSize(target).shortestSide, greaterThanOrEqualTo(48));
      expect(tester.getTopLeft(button).dy, greaterThanOrEqualTo(24));
    }
  });

  /// The dark disc painted behind the button [tooltip], if any.
  Color? backing(WidgetTester tester, String tooltip) {
    final button = find.ancestor(
      of: find.byTooltip(tooltip),
      matching: find.byType(IconButton),
    );
    return tester
        .widget<IconButton>(button)
        .style
        ?.backgroundColor
        ?.resolve({});
  }

  double contrast(Color a, Color b) {
    final high = math.max(a.computeLuminance(), b.computeLuminance());
    final low = math.min(a.computeLuminance(), b.computeLuminance());
    return (high + 0.05) / (low + 0.05);
  }

  const buttons = [
    'Back to Albums',
    'Share album Summer by the lake',
    'More actions',
  ];

  testWidgets('each_button_has_its_own_dark_disc', (tester) async {
    await open(tester);
    for (final tooltip in buttons) {
      final disc = backing(tester, tooltip)!;
      // The icon over the disc over a white picture.
      final behind = Color.alphaBlend(
        disc,
        StubeTheme.light().colorScheme.surfaceBright,
      );
      expect(contrast(white, behind), greaterThanOrEqualTo(3));
      final ink = find.descendant(
        of: find.ancestor(
          of: find.byTooltip(tooltip),
          matching: find.byType(IconButton),
        ),
        matching: find.byType(Material),
      );
      expect(tester.getSize(ink.first), const Size(40, 40));
    }
  });

  testWidgets('only_the_status_bar_has_a_band_at_the_top', (tester) async {
    await open(tester);
    final band = find.byKey(const ValueKey('album-cover-top-shade'));
    expect(tester.getTopLeft(band), Offset.zero);
    expect(tester.getSize(band).height, lessThanOrEqualTo(24 + 8));
  });

  testWidgets('without_a_picture_the_buttons_have_no_disc', (tester) async {
    await open(tester, cover: false, days: const []);
    for (final tooltip in buttons) {
      expect(backing(tester, tooltip)?.a ?? 0, 0);
    }
  });

  testWidgets('the_bar_title_fades_in_as_the_cover_shrinks', (tester) async {
    await open(
      tester,
      days: [for (var i = 1; i <= 28; i++) '2026-07-${10 + i % 9}'],
    );
    final scroll = tester.state<ScrollableState>(find.byType(Scrollable).first);
    // The bar is 24 + 56 high, so the cover shrinks over 170.
    double barTitle(double gone) {
      final opacity = find.byKey(const ValueKey('album-cover-bar-title'));
      return opacity.evaluate().isEmpty
          ? 0
          : tester.widget<Opacity>(opacity).opacity;
    }

    scroll.position.jumpTo(170 * 0.4);
    await tester.pump();
    expect(barTitle(0.4), 0);
    scroll.position.jumpTo(170 * 0.75);
    await tester.pump();
    expect(barTitle(0.75), closeTo(0.5, 0.01));
    scroll.position.jumpTo(170);
    await tester.pump();
    expect(barTitle(1), 1);
    for (final tooltip in buttons) {
      expect(backing(tester, tooltip)?.a ?? 0, 0);
    }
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
    await open(
      tester,
      days: [for (var i = 1; i <= 28; i++) '2026-07-${10 + i % 9}'],
    );
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -500));
    await settle(tester);

    expect(tester.getSize(header), const Size(390, 24 + kToolbarHeight));
    expect(picture, findsNothing);
    expect(
      find.descendant(of: header, matching: find.text('Summer by the lake')),
      findsOneWidget,
    );
    expect(find.byTooltip('Back to Albums').hitTestable(), findsOneWidget);
    expect(find.byTooltip('More actions').hitTestable(), findsOneWidget);
  });

  for (final brightness in Brightness.values) {
    final onSurface = brightness == Brightness.light
        ? Brightness.dark
        : Brightness.light;
    testWidgets('the_status_bar_stays_readable_in_the_${brightness.name}', (
      tester,
    ) async {
      await open(
        tester,
        brightness: brightness,
        days: [for (var i = 1; i <= 28; i++) '2026-07-${10 + i % 9}'],
      );
      // Android reads the icon brightness, iOS the brightness behind them.
      void expectIcons(Brightness icons) {
        final style = SystemChrome.latestStyle!;
        expect(style.statusBarIconBrightness, icons);
        expect(
          style.statusBarBrightness,
          icons == Brightness.light ? Brightness.dark : Brightness.light,
        );
      }

      expectIcons(Brightness.light);

      await tester.drag(find.byType(CustomScrollView), const Offset(0, -500));
      await settle(tester);
      expectIcons(onSurface);

      await tester.drag(find.byType(CustomScrollView), const Offset(0, 800));
      await settle(tester);
      expectIcons(Brightness.light);
    });
  }

  testWidgets('a_band_without_a_picture_has_readable_status_icons', (
    tester,
  ) async {
    await open(tester, cover: false, days: const []);

    expect(SystemChrome.latestStyle!.statusBarIconBrightness, Brightness.dark);
  });

  testWidgets('an_album_without_a_cover_shows_its_first_photo', (tester) async {
    await open(tester, cover: false);

    expect(picture, findsOneWidget);
    expect(tester.getSize(header).height, 250);
  });

  testWidgets('an_empty_album_has_a_low_header', (tester) async {
    await open(tester, cover: false, days: const []);

    expect(picture, findsNothing);
    expect(
      colourOf(tester, 'Summer by the lake'),
      StubeTheme.light().colorScheme.onSurface,
    );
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
    ('nobody', <String>[], false, 'Not shared with anyone at home', <String>[]),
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
      expect(tester.getTopLeft(row).dy, 250);
    });
  }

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
    expect(inRow(find.text('Not shared with anyone at home')), findsOneWidget);
    await tester.tap(find.byTooltip('Share album Summer by the lake'));
    await settle(tester);
    accounts.add('kim');
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.tap(find.byIcon(Icons.arrow_back).last);
    await settle(tester);
    expect(inRow(find.text('Shared with Kim')), findsOneWidget);
  });

  // Words that say nobody else sees the album may only come from the server.
  final notShared = find.textContaining('Not shared');

  testWidgets('a_failed_read_after_sharing_claims_nothing', (tester) async {
    var fails = false;
    await open(tester, audienceFails: () => fails);
    await tester.tap(find.byTooltip('Share album Summer by the lake'));
    await settle(tester);
    fails = true;
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.tap(find.byIcon(Icons.arrow_back).last);
    await settle(tester);
    expect(notShared, findsNothing);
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
      expect(notShared, findsNothing);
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
}

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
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
        return json({
          'audience': {'everyone': false, 'accounts': <String>[]},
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
      return http.Response('', 404);
    });
    addTearDown(client.close);
    final session = await albumSession(
      tester,
      accountId: 'stube:identity:account:alex',
      locks: locks,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumContentsView(
            fillsPage: true,
            album: PhotosAlbumSummary(
              count: days.length,
              description: '',
              id: _album,
              role: role,
              shared: false,
              title: title,
              updatedAt: DateTime.utc(2026, 7, 20),
              cover: cover ? '${_asset}9' : null,
            ),
            ownerName: role == 'owner' ? null : 'Robin',
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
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

  testWidgets('the_buttons_stay_readable_on_a_white_picture', (tester) async {
    await open(tester);
    final shade = find.byKey(const ValueKey('album-cover-top-shade'));
    final bar = tester.getRect(find.byTooltip('More actions'));
    final box = tester.getRect(shade);
    final gradient =
        (tester.widget<DecoratedBox>(shade).decoration as BoxDecoration)
                .gradient!
            as LinearGradient;
    // How dark it is at the lower edge of the buttons.
    final at = (bar.bottom - box.top) / box.height;
    final stops = gradient.stops!;
    final after = stops.indexWhere((stop) => stop >= at);
    final a = gradient.colors[after - 1].a, b = gradient.colors[after].a;
    final there =
        a +
        (b - a) * (at - stops[after - 1]) / (stops[after] - stops[after - 1]);
    // White on this over white is at least 3:1.
    expect(there, greaterThanOrEqualTo(0.55));
    expect(gradient.colors.first.a, greaterThanOrEqualTo(0.55));
  });

  testWidgets('the_other_actions_are_in_the_menu', (tester) async {
    await open(tester);
    await tester.tap(find.byTooltip('More actions'));
    await settle(tester);
    for (final action in [
      'Add photos',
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

  testWidgets('an_album_without_a_cover_uses_the_accent_surface', (
    tester,
  ) async {
    final variants = await open(tester, cover: false);
    final scheme = StubeTheme.light().colorScheme;
    expect(picture, findsNothing);
    expect(variants, isNot(contains('preview')));
    expect(colourOf(tester, 'Summer by the lake'), scheme.onPrimaryContainer);
    expect(tester.getSize(header).height, 250);
  });

  testWidgets('a_guest_has_no_share_button_and_sees_who_shared', (
    tester,
  ) async {
    await open(tester, role: 'viewer');
    expect(find.byTooltip('Share album Summer by the lake'), findsNothing);
    expect(
      find.text('Shared by Robin · 12–19 July 2026 · 2 items'),
      findsOneWidget,
    );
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

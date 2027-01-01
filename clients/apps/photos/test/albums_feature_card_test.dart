import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';
import 'support/search_rig.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4';
const _account = 'stube:core:account:';

void main() {
  late Directory locks;
  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    await loadBundledFont();
  });
  setUp(() => locks = Directory.systemTemp.createTempSync('albums-card'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// One listed album; a later [day] is a more recent change.
  Map<String, Object?> listed(
    String suffix,
    String title,
    int day, {
    bool shared = true,
    bool cover = true,
  }) => {
    'count': 223,
    'description': '',
    'id': '$_album$suffix',
    'role': 'owner',
    'shared': shared,
    'title': title,
    'updated_at': '2026-07-${day}T00:00:00Z',
    'cover': cover
        ? 'stube:photos:asset:00000000-0000-7000-8000-000000000001'
        : null,
  };

  final two = [
    listed('01', 'Winter', 10),
    listed('02', 'Summer by the lake', 20),
  ];

  /// Opens the list of [albums], the newest of them shared with [accounts]; the returned
  /// list holds the reads of single albums.
  Future<List<String>> open(
    WidgetTester tester,
    List<Map<String, Object?>> albums, {
    Size size = const Size(834, 1194),
    double textScale = 1,
    List<String> accounts = const ['jonas', 'lea', 'ilse'],
    bool everyone = false,
    int detailStatus = 200,
    List<String>? thumbnails,
    Future<http.Response> Function()? preview,
    Brightness brightness = Brightness.light,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final details = <String>[];
    http.Response json(Object body, [int status = 200]) => http.Response(
      jsonEncode(body),
      status,
      headers: {'content-type': 'application/json'},
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (path == '/api/photos/v1/albums') {
        return json({
          'items': request.url.queryParameters['filter'] == 'shared'
              ? <Object>[]
              : albums,
          'next_cursor': null,
        });
      }
      if (path == '/api/v1/household/members') {
        return json({
          'items': [
            for (final name in ['Jonas', 'Lea', 'Ilse', 'Robin', 'Kim', ''])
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
      if (path.contains('/thumbnail/')) {
        final variant = path.split('/').last;
        thumbnails?.add(variant);
        if (variant == 'preview') {
          return preview?.call() ?? http.Response.bytes(jpegBaseline420, 200);
        }
        return http.Response.bytes(searchPng, 200);
      }
      final id = path.split('/').last;
      final album = albums.where((a) => (a['id']! as String).endsWith(id));
      if (path.startsWith('/api/photos/v1/albums/') && album.length == 1) {
        details.add(album.single['title']! as String);
        if (detailStatus != 200) {
          return json({'title': 'no', 'status': detailStatus}, detailStatus);
        }
        return json({
          ...album.single,
          'audience': {
            'everyone': everyone,
            'accounts': [for (final name in accounts) '$_account$name'],
          },
          'created_at': '2026-01-01T00:00:00Z',
          'revision': 1,
          'sort': 'taken_desc',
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
        theme: brightness == Brightness.light
            ? StubeTheme.light()
            : StubeTheme.dark(),
        home: Scaffold(
          body: OwnerAlbumsSection(
            fillsPage: true,
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
          ),
        ),
      ),
    );
    await settle(tester);
    return details;
  }

  final card = find.byType(PhotosAlbumFeatureCard);
  Finder inCard(Finder finder) => find.descendant(of: card, matching: finder);
  Finder tile(String title) => find.widgetWithText(PhotosAlbumCard, title);

  testWidgets('the_latest_shared_album_stands_large_on_top', (tester) async {
    final semantics = tester.ensureSemantics();
    final details = await open(tester, two);

    expect(card, findsOneWidget);
    expect(inCard(find.text('Summer by the lake')), findsOneWidget);
    expect(
      inCard(find.text('Shared with Jonas, Lea and Ilse')),
      findsOneWidget,
    );
    expect(inCard(find.text('223 items')), findsOneWidget);
    for (final initial in ['J', 'L', 'I']) {
      expect(inCard(find.text(initial)), findsOneWidget);
    }
    expect(tester.getSize(card).height, 330);
    expect(tile('Summer by the lake'), findsNothing);
    expect(tile('Winter'), findsOneWidget);
    expect(details, ['Summer by the lake']);
    expect(
      tester.getSemantics(card),
      matchesSemantics(
        label: 'Shared with Jonas, Lea and Ilse\nSummer by the lake\n223 items',
        isButton: true,
        hasTapAction: true,
        hasFocusAction: true,
        isFocusable: true,
      ),
    );
    semantics.dispose();
  });

  for (final (name, accounts, everyone, words) in [
    ('two_people', ['jonas', 'lea'], false, 'Shared with Jonas and Lea'),
    (
      'many_people',
      ['jonas', 'lea', 'ilse', 'robin', 'kim'],
      false,
      'Shared with Jonas, Lea and 3 others',
    ),
    ('the_household', <String>[], true, 'Shared with everyone at home'),
  ]) {
    testWidgets('the_card_names_$name', (tester) async {
      await open(tester, two, accounts: accounts, everyone: everyone);
      expect(inCard(find.text(words)), findsOneWidget);
    });
  }

  testWidgets('an_audience_that_cannot_be_read_still_says_shared', (
    tester,
  ) async {
    await open(tester, two, detailStatus: 503);
    expect(inCard(find.text('Shared')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a_phone_has_no_large_card', (tester) async {
    final details = await open(tester, two, size: const Size(390, 844));
    expect(card, findsNothing);
    expect(tile('Summer by the lake'), findsOneWidget);
    expect(details, isEmpty);
  });

  testWidgets('without_a_shared_cover_there_is_no_large_card', (tester) async {
    await open(tester, [
      listed('01', 'Private', 10, shared: false),
      listed('02', 'Bare', 20, cover: false),
    ]);
    expect(card, findsNothing);
  });

  testWidgets('finding_puts_the_album_back_among_the_others', (tester) async {
    await open(tester, [
      ...two,
      for (var i = 10; i < 20; i++) listed('$i', 'Trip $i', 11, shared: false),
    ]);
    await tester.enterText(find.byType(TextField), 'summer');
    await tester.pump();
    expect(card, findsNothing);
    expect(tile('Summer by the lake'), findsOneWidget);
  });

  testWidgets('a_tap_on_the_large_card_opens_the_album', (tester) async {
    await open(tester, two);
    await tester.tap(card);
    await settle(tester);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
  });

  testWidgets('the_words_sit_on_the_dark_part_at_any_text_size', (
    tester,
  ) async {
    await open(tester, two, size: const Size(600, 900), textScale: 2);

    // Behind the topmost line the shade is already dark enough for white words
    // over a white picture.
    final behind = tester.widget<DecoratedBox>(
      find
          .ancestor(
            of: inCard(find.text('Shared with Jonas, Lea and Ilse')),
            matching: find.byType(DecoratedBox),
          )
          .first,
    );
    final gradient =
        (behind.decoration as BoxDecoration).gradient! as LinearGradient;
    for (final colour in gradient.colors) {
      expect(colour.a, greaterThanOrEqualTo(0.65));
    }
  });

  /// The bytes of the picture behind the large card.
  List<int> picture(WidgetTester tester) =>
      (tester.widget<Image>(inCard(find.byType(Image))).image as MemoryImage)
          .bytes;

  testWidgets('the_large_card_alone_reads_the_preview', (tester) async {
    final thumbnails = <String>[];
    await open(tester, two, thumbnails: thumbnails);
    expect(picture(tester), jpegBaseline420);
    expect(thumbnails.where((v) => v == 'preview'), hasLength(1));
  });

  testWidgets('the_thumbnail_shows_until_the_preview_is_there', (tester) async {
    final answer = Completer<http.Response>();
    await open(tester, two, preview: () => answer.future);
    expect(picture(tester), searchPng);

    answer.complete(http.Response.bytes(jpegBaseline420, 200));
    await settle(tester);
    expect(picture(tester), jpegBaseline420);
  });

  testWidgets('a_preview_that_fails_leaves_the_thumbnail', (tester) async {
    await open(tester, two, preview: () async => http.Response('', 404));
    expect(picture(tester), searchPng);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a_person_without_a_name_has_no_initial', (tester) async {
    await open(tester, two, accounts: ['jonas', '']);
    expect(tester.takeException(), isNull);
    expect(inCard(find.byType(CircleAvatar)), findsOneWidget);
  });

  testWidgets('the_card_grows_with_large_text', (tester) async {
    await open(tester, two, size: const Size(600, 900), textScale: 2);
    expect(card, findsOneWidget);
    expect(tester.getSize(card).height, greaterThanOrEqualTo(330));
    // The shade above the words keeps room to darken gently.
    final ramp = inCard(find.byType(DecoratedBox)).evaluate().firstWhere((box) {
      final decoration = (box.widget as DecoratedBox).decoration;
      return decoration is BoxDecoration && decoration.gradient != null;
    });
    expect(
      ramp.size!.height,
      greaterThanOrEqualTo(
        StubeTheme.light().extension<StubeTokens>()!.space16,
      ),
    );
    expect(tester.takeException(), isNull);
  });

  final four = [
    ...two,
    for (var i = 11; i < 15; i++) listed('$i', 'Trip $i', 10, shared: false),
  ];
  Finder heading() => find.text('Your albums');

  testWidgets('on_a_tablet_the_list_is_headed_below_the_large_card', (
    tester,
  ) async {
    await open(tester, four);
    final head = tester.getRect(heading());
    expect(head.top, greaterThanOrEqualTo(tester.getRect(card).bottom));
    final first = tester.getRect(find.byType(PhotosAlbumCard).first);
    expect(first.top, greaterThanOrEqualTo(head.bottom));
    // Nothing but the heading's own line lies between it and the grid.
    expect(first.top - head.bottom, lessThanOrEqualTo(40));
    expect(
      tester.getRect(find.byTooltip('Sort albums')).bottom,
      lessThan(first.top),
    );
  });

  testWidgets('a_tablet_grid_leaves_20_between_rows_and_16_between_columns', (
    tester,
  ) async {
    await open(tester, four, textScale: 2);
    final cards = [
      for (var i = 0; i < 5; i++)
        tester.getRect(find.byType(PhotosAlbumCard).at(i)),
    ];
    // Three to a line, also in large text.
    expect(cards[1].top, cards[0].top);
    expect(cards[2].top, cards[0].top);
    expect(cards[3].top, greaterThan(cards[0].top));
    expect(cards[1].left - cards[0].right, 16);
    final row = cards
        .take(3)
        .map((c) => c.bottom)
        .reduce((a, b) => a > b ? a : b);
    expect(cards[3].top - row, 20);
  });

  testWidgets('a_phone_grid_keeps_its_gaps', (tester) async {
    await open(tester, four, size: const Size(390, 844));
    final first = tester.getRect(find.byType(PhotosAlbumCard).at(0));
    final second = tester.getRect(find.byType(PhotosAlbumCard).at(1));
    final third = tester.getRect(find.byType(PhotosAlbumCard).at(2));
    expect(second.left - first.right, 12);
    final row = first.bottom > second.bottom ? first.bottom : second.bottom;
    expect(third.top - row, 16);
    expect(tester.getRect(heading()).bottom, lessThanOrEqualTo(first.top));
  });

  testWidgets('the_card_darkens_from_above_the_middle_without_an_edge', (
    tester,
  ) async {
    await open(tester, two);
    final shades = [
      for (final box in tester.widgetList<DecoratedBox>(
        inCard(find.byType(DecoratedBox)),
      ))
        if (box.decoration case BoxDecoration(
          gradient: final LinearGradient gradient,
        ))
          (box, gradient),
    ];
    expect(shades, hasLength(2));
    final top = tester.getRect(find.byWidget(shades.first.$1));
    final bottom = tester.getRect(find.byWidget(shades.last.$1));
    final whole = tester.getRect(card);
    expect((top.top - whole.top) / whole.height, closeTo(0.45, 0.01));
    expect(bottom.top, top.bottom);
    expect(bottom.bottom, whole.bottom);
    final ramp = shades.first.$2.colors.map((c) => c.a).toList();
    expect(ramp.first, 0);
    expect(ramp.last, shades.last.$2.colors.first.a);
    // It arrives flat, so the eye finds no line where the two meet.
    expect(ramp.last - ramp[ramp.length - 2], lessThan(0.15));
  });

  for (final brightness in Brightness.values) {
    testWidgets('initials_are_light_with_a_dark_ring_in_${brightness.name}', (
      tester,
    ) async {
      await open(tester, two, brightness: brightness);
      final avatar = tester.widget<CircleAvatar>(
        inCard(find.byType(CircleAvatar)).first,
      );
      expect(
        avatar.backgroundColor,
        StubeTheme.light().colorScheme.primaryContainer,
      );
      final ring = tester
          .widgetList<DecoratedBox>(
            find.ancestor(
              of: find.byWidget(avatar),
              matching: find.byType(DecoratedBox),
            ),
          )
          .map((box) => box.decoration)
          .whereType<ShapeDecoration>()
          .first;
      final side = (ring.shape as CircleBorder).side;
      expect(side.width, 2);
      expect(side.color.a, closeTo(0.5, 0.01));
    });

    for (final (width, columns) in [(834.0, 3), (320.0, 1)]) {
      testWidgets(
        'the_albums_fit_${width.round()}_at_2x_in_${brightness.name}',
        (tester) async {
          await open(
            tester,
            four,
            size: Size(width, 1194),
            textScale: 2,
            brightness: brightness,
          );
          expect(tester.takeException(), isNull);
          final first = tester.getRect(find.byType(PhotosAlbumCard).at(0));
          final second = tester.getRect(find.byType(PhotosAlbumCard).at(1));
          expect(second.top == first.top, columns > 1);
        },
      );
    }
  }
}

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_list_line.dart';
import 'support/album_session.dart';
import 'support/bundled_font.dart';

void main() {
  late Directory locks;
  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    await loadBundledFont();
  });
  setUp(() => locks = Directory.systemTemp.createTempSync('albums-sort'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens the list of [titles]; the returned list counts the reads of it.
  Future<List<Uri>> open(
    WidgetTester tester,
    List<String> titles, {
    Size size = const Size(390, 844),
    double textScale = 1,
    String? more,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final reads = <Uri>[];
    final client = MockClient((request) async {
      if (request.url.path.endsWith('/albums')) reads.add(request.url);
      return http.Response(
        jsonEncode({
          'items': [
            if (request.url.queryParameters['filter'] != 'shared')
              for (final (i, title) in titles.indexed)
                {
                  'count': 3,
                  'description': '',
                  'id': 'a$i',
                  'role': 'owner',
                  'shared': false,
                  'title': title,
                  'updated_at': '2026-01-01T00:00:00Z',
                },
          ],
          'next_cursor': more,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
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
    return reads;
  }

  List<String> many(int count) => [
    for (var i = 0; i < count; i++) 'Album ${i + 10}',
  ];

  bool before(WidgetTester tester, String a, String b) {
    final first = tester.getTopLeft(find.text(a));
    final second = tester.getTopLeft(find.text(b));
    return first.dy < second.dy ||
        first.dy == second.dy && first.dx < second.dx;
  }

  testWidgets('the_line_names_the_list_and_sorts_it_by_words', (tester) async {
    await open(tester, ['Winter', 'Autumn']);

    expect(find.text('Your albums'), findsOneWidget);
    expect(find.text('Sort: Recent'), findsOneWidget);
    expect(before(tester, 'Winter', 'Autumn'), isTrue);
    await sortAlbums(tester, 'Name');
    expect(find.text('Sort: Name'), findsOneWidget);
    expect(before(tester, 'Autumn', 'Winter'), isTrue);
    await sortAlbums(tester, 'Recent');
    expect(before(tester, 'Winter', 'Autumn'), isTrue);

    await tester.tap(find.text('Shared with me'));
    await settle(tester);
    expect(find.text('Shared with you'), findsOneWidget);
    expect(find.text('Your albums'), findsNothing);
    expect(find.textContaining('Sort: '), findsNothing);
  });

  testWidgets('the_filter_waits_for_twelve_albums', (tester) async {
    await open(tester, many(11));
    expect(find.byType(TextField), findsNothing);
  });

  testWidgets('twelve_albums_have_a_filter_with_a_search_icon', (tester) async {
    await open(tester, many(12));
    expect(
      find.descendant(
        of: find.byType(TextField),
        matching: find.byWidgetPredicate(
          (w) => w is StubeIcon && w.name == 'search',
        ),
      ),
      findsOneWidget,
    );
  });

  testWidgets('pulling_down_or_the_menu_reads_the_list_again', (tester) async {
    final reads = await open(tester, ['Winter']);
    expect(reads, hasLength(1));
    expect(find.byIcon(Icons.refresh), findsNothing);

    await tester.fling(find.text('Winter'), const Offset(0, 300), 1000);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(reads, hasLength(2));

    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(reads, hasLength(3));
  });

  testWidgets('the_line_fits_a_small_phone_with_large_text', (tester) async {
    await open(
      tester,
      ['Winter', 'Autumn'],
      size: const Size(320, 568),
      textScale: 2,
    );

    expect(tester.takeException(), isNull);
    for (final finder in [
      find.text('Your albums'),
      find.text('Sort: Recent'),
      find.byTooltip('Album list options'),
    ]) {
      final rect = tester.getRect(finder);
      expect(rect.left, greaterThanOrEqualTo(0));
      expect(rect.right, lessThanOrEqualTo(320));
    }
    final sort = tester.getSize(find.byType(PopupMenuButton<bool>));
    expect(sort.height, greaterThanOrEqualTo(48));
  });

  testWidgets('finding_says_how_far_it_looked_while_albums_remain', (
    tester,
  ) async {
    await open(tester, many(3), more: 'next');
    expect(find.text('Find an album'), findsOneWidget);
    expect(find.textContaining('Showing matches'), findsNothing);

    await tester.enterText(find.byType(TextField), '11');
    await tester.pump();
    expect(
      find.text('Showing matches from the first 3 albums'),
      findsOneWidget,
    );
    expect(find.byTooltip('Clear search'), findsOneWidget);
  });

  testWidgets('finding_in_the_whole_list_says_nothing_about_it', (
    tester,
  ) async {
    await open(tester, many(12));
    await tester.enterText(find.byType(TextField), 'nothing');
    await tester.pump();
    expect(find.text('No matching albums'), findsOneWidget);
    expect(find.textContaining('Showing matches'), findsNothing);
  });
}

// The Library's search screen (photos-online-search group 7, task 7.2): deliberate submit,
// results in the shared grid, paging with the sealed cursor, and at most six thumbnail requests.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;

  Future<SearchRig> open(WidgetTester tester) async {
    final opened = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(opened.dispose));
    return opened;
  }

  testWidgets('photos_search_idle_makes_no_request', (tester) async {
    rig = await open(tester);
    await rig.pump();
    await rig.settle();

    expect(find.text('Search your photos'), findsOneWidget);
    expect(rig.seen, isEmpty);
  });

  testWidgets('photos_search_enter_searches_at_once_and_typing_after_a_pause', (
    tester,
  ) async {
    rig = await open(tester);
    await rig.pump();

    // Typing is searched after a pause, not before.
    await tester.enterText(find.byType(TextField), 'sunset');
    await tester.pump(const Duration(milliseconds: 150));
    expect(rig.seen, isEmpty, reason: 'not before the pause');
    await rig.settle();
    expect(rig.searches, hasLength(1));
    expect(rig.searches.single.url.queryParameters['query'], 'sunset');

    // A blank query is never sent, typed or submitted.
    await tester.enterText(find.byType(TextField), '   ');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await rig.settle();
    expect(rig.searches, hasLength(1), reason: 'a blank query is never sent');

    // Enter sends at once, with no pause, and the typing before it adds no second request.
    await rig.submit('  moon  ');
    expect(rig.searches, hasLength(2));
    final last = rig.searches.last.url;
    expect(last.queryParameters['query'], 'moon');
    expect(last.queryParameters['type'], 'photos/asset');
    expect(last.queryParameters['mode'], 'lexical');
  });

  testWidgets('photos_search_renders_results_in_grid', (tester) async {
    rig = await open(tester);
    await rig.pump();
    await rig.submit('sunset');

    expect(find.byType(StubeMediaGrid), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNWidgets(3));
    expect(find.bySemanticsLabel('Photo 0'), findsOneWidget);
    expect(find.bySemanticsLabel('Photo 2'), findsOneWidget);
  });

  testWidgets('photos_search_pages_with_cursor_and_ends', (tester) async {
    rig = await open(tester);
    rig.thumbnail = (_) async => http.Response('', 404);
    rig.answer = (request) async =>
        switch (request.url.queryParameters['cursor']) {
          null => searchPage(0, 90, next: 'sealed-1'),
          'sealed-1' => searchPage(90, 100),
          _ => fail('an unexpected cursor'),
        };
    await rig.pump();
    await rig.submit('sunset');
    expect(rig.searches, hasLength(1));

    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -3000));
    await rig.settle();
    expect(rig.searches, hasLength(2));
    expect(rig.searches.last.url.queryParameters['cursor'], 'sealed-1');

    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -6000));
    await rig.settle();
    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -6000));
    await rig.settle();
    expect(
      rig.searches,
      hasLength(2),
      reason: 'core said that was the last page',
    );
  });

  testWidgets('photos_search_never_exceeds_six_thumbnail_requests', (
    tester,
  ) async {
    rig = await open(tester);
    final held = <Completer<http.Response>>[];
    rig.answer = (_) async => searchPage(0, 30);
    rig.thumbnail = (_) {
      final gate = Completer<http.Response>();
      held.add(gate);
      return gate.future;
    };
    await rig.pump();
    await rig.submit('sunset');

    expect(rig.thumbsMax, 6, reason: 'the visible tiles ask, six at a time');
    expect(held, hasLength(6));
    while (held.any((g) => !g.isCompleted)) {
      for (final gate in held.where((g) => !g.isCompleted).toList()) {
        gate.complete(http.Response.bytes(searchPng, 200));
      }
      await rig.settle();
    }
    expect(rig.thumbsMax, lessThanOrEqualTo(6));
  });

  Iterable<http.Request> thumbsOf(int n) =>
      rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(n)));

  void Function(StubeMediaItem) shownOf(WidgetTester tester) =>
      tester.widget<StubeMediaGrid>(find.byType(StubeMediaGrid)).onItemShown!;

  testWidgets('photos_search_client_reads_the_screens_generation', (
    tester,
  ) async {
    rig = await open(tester);
    await rig.pump();
    await rig.submit('sunset');
    final first = rig.generationSeen;
    expect(first, isNotNull);
    expect(first, greaterThan(0), reason: 'a real counter, not a placeholder');

    await rig.submit('beach');
    expect(rig.generationSeen, greaterThan(first!));
  });

  testWidgets(
    'photos_search_stale_tile_callbacks_enqueue_nothing_after_the_results_are_replaced',
    (tester) async {
      rig = await open(tester);
      await rig.pump();
      rig.answer = (request) async =>
          request.url.queryParameters['query'] == 'sunset'
          ? searchPage(0, 3)
          : searchPage(100, 103);
      await rig.submit('sunset');
      final stale = shownOf(tester);
      final old = tester
          .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
          .sections
          .single
          .items;
      await rig.submit('beach');
      final before = rig.thumbs.length;

      for (final item in old) {
        stale(item);
      }
      await rig.settle();

      expect(
        rig.thumbs,
        hasLength(before),
        reason: 'nothing for the old results',
      );
      for (final n in [0, 1, 2]) {
        expect(
          thumbsOf(n),
          hasLength(1),
          reason: 'asset $n was asked once, before',
        );
      }
    },
  );

  testWidgets('photos_search_tile_callbacks_after_dispose_enqueue_nothing', (
    tester,
  ) async {
    rig = await open(tester);
    await rig.pump();
    await rig.submit('sunset');
    final stale = shownOf(tester);
    final items = tester
        .widget<StubeMediaGrid>(find.byType(StubeMediaGrid))
        .sections
        .single
        .items;
    await tester.pumpWidget(const SizedBox());
    final before = rig.thumbs.length;

    for (final item in items) {
      stale(item);
    }
    await rig.settle();

    expect(rig.thumbs, hasLength(before));
  });

  testWidgets(
    'photos_search_repeated_tile_callbacks_ask_once_per_tile_and_never_retry_a_failed_tile',
    (tester) async {
      rig = await open(tester);
      await rig.pump();
      rig.thumbnail = (request) async =>
          request.url.path.contains(searchAssetUuid(1))
          ? searchProblem(503, 'unavailable')
          : http.Response.bytes(searchPng, 200);
      await rig.submit('sunset');
      for (var i = 0; i < 4; i++) {
        // A rebuild builds every tile again and reports it again.
        rig.publish(rig.snapshot);
        await rig.settle();
      }

      for (final n in [0, 1, 2]) {
        expect(thumbsOf(n), hasLength(1), reason: 'asset $n');
      }
      expect(
        tester
            .widget<StubeMediaTile>(
              find.byWidgetPredicate(
                (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(1),
              ),
            )
            .item
            .failed,
        isTrue,
      );
    },
  );
}

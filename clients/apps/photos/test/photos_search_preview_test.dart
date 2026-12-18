// Opening one result in the still preview (photos-online-search group 8, task 8.1): the preview
// reads `preview` without a version, offers only Back, keeps nothing, and the results under it
// stay as they were.

import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_search_screen.dart';
import 'package:photos/photos_search_still_preview.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';
import 'support/search_session.dart';

void main() {
  late SearchRig rig;
  late DateTime clock;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    clock = DateTime(2030, 1, 1, 12);
    await rig.pump(now: () => clock);
  }

  Finder tile(int n) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
  );

  Finder shown({bool skipOffstage = true}) =>
      find.byType(PhotosSearchStillPreview, skipOffstage: skipOffstage);

  Finder shownImage() =>
      find.descendant(of: shown(), matching: find.byType(Image));

  Iterable<http.Request> requestsOf(int n) =>
      rig.seen.where((r) => r.url.path.contains(searchAssetUuid(n)));

  Iterable<http.Request> previewsOf(int n) =>
      rig.previews.where((r) => r.url.path.contains(searchAssetUuid(n)));

  bool thumbnailsDone() =>
      find.byType(StubeMediaTile).evaluate().isNotEmpty &&
      find
          .byType(StubeMediaTile)
          .evaluate()
          .every((e) => (e.widget as StubeMediaTile).item.thumb != null);

  /// Searches and waits until the results and their thumbnails are in.
  Future<void> results(WidgetTester tester, {String text = 'sunset'}) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await rig.until(thumbnailsDone, 'the results and their thumbnails');
  }

  Future<void> openPreview(WidgetTester tester, int n) async {
    await tester.tap(tile(n));
    await rig.until(() => shown().evaluate().isNotEmpty, 'the preview route');
  }

  Future<void> backFromPreview(WidgetTester tester) async {
    await tester.tap(find.byType(BackButton));
    await rig.until(() => shown().evaluate().isEmpty, 'Back to leave');
  }

  StubeMediaTile? focusedTile() => FocusManager.instance.primaryFocus?.context
      ?.findAncestorWidgetOfExactType<StubeMediaTile>();

  String? focusedLabel() => FocusManager.instance.primaryFocus?.debugLabel;

  ImageProvider shownProvider(WidgetTester tester) =>
      tester.widget<Image>(shownImage()).image;

  bool cached(ImageProvider provider) {
    final status = PaintingBinding.instance.imageCache.statusForKey(provider);
    return status.tracked;
  }

  group('opening', () {
    testWidgets(
      'photos_search_result_opens_single_result_preview_without_version',
      (tester) async {
        await open(tester);
        await results(tester);
        expect(rig.previews, isEmpty, reason: 'results alone load no preview');

        await openPreview(tester, 1);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );

        expect(rig.previews, hasLength(1));
        final request = rig.previews.single;
        expect(
          request.url.path,
          '/api/photos/v1/assets/${searchAssetUuid(1)}/thumbnail/preview',
        );
        expect(
          request.url.queryParameters.containsKey('v'),
          isFalse,
          reason: 'a hit has no thumb_v, so no version is sent',
        );
        expect(request.url.query, isEmpty);
        expect(requestsOf(1).map((r) => r.url.pathSegments.last).toSet(), {
          'thumb',
          'preview',
        }, reason: 'the tile\'s thumbnail and the preview, never the original');
        expect(tester.widget<Image>(shownImage()).semanticLabel, 'Photo 1');
      },
    );

    testWidgets('photos_search_a_result_that_cannot_open_opens_nothing', (
      tester,
    ) async {
      await open(tester);
      rig.answer = (_) async => searchJson({
        'facets': <Object?>[],
        'facets_exact': true,
        'items': [
          searchItem(0),
          searchItem(1, mime: 'video/mp4'),
          searchItem(2, mime: null),
        ],
      });
      await results(tester);

      for (final n in [1, 2]) {
        await tester.tap(tile(n));
        await tester.pump(const Duration(milliseconds: 400));
        expect(shown(), findsNothing, reason: 'photo $n');
      }
      expect(rig.previews, isEmpty);
    });

    for (final key in [LogicalKeyboardKey.enter, LogicalKeyboardKey.space]) {
      testWidgets(
        'photos_search_${key == LogicalKeyboardKey.enter ? 'enter' : 'space'}_on_a_focused_tile_opens_the_preview_and_back_returns_to_it',
        (tester) async {
          await open(tester);
          await results(tester);
          FocusManager.instance.primaryFocus?.unfocus();
          Focus.of(
            tester.element(
              find
                  .descendant(of: tile(2), matching: find.byType(Container))
                  .first,
            ),
          ).requestFocus();
          await tester.pump();
          expect(focusedTile()?.item.id, searchAssetUuid(2));

          await tester.sendKeyEvent(key);
          await rig.until(() => shown().evaluate().isNotEmpty, 'the preview');
          expect(previewsOf(2), hasLength(1));

          await backFromPreview(tester);
          await rig.until(
            () => focusedTile()?.item.id == searchAssetUuid(2),
            'focus on the opened tile',
          );
        },
      );
    }
  });

  group('Back', () {
    testWidgets(
      'photos_search_preview_back_retains_query_pages_cursor_and_scroll',
      (tester) async {
        await open(tester);
        final third = Completer<http.Response>();
        rig.answer = (request) =>
            switch (request.url.queryParameters['cursor']) {
              null => Future.value(searchPage(0, 90, next: 'sealed-1')),
              'sealed-1' => Future.value(searchPage(90, 180, next: 'sealed-2')),
              'sealed-2' => third.future,
              _ => fail('an unexpected cursor'),
            };
        await results(tester);
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await rig.until(() => rig.searches.length == 2, 'the second page');
        await tester.pump(const Duration(milliseconds: 500));

        double offset() => tester
            .state<ScrollableState>(
              find.descendant(
                of: find.byType(StubeMediaGrid),
                matching: find.byType(Scrollable),
              ),
            )
            .position
            .pixels;
        final tiles = find
            .byType(StubeMediaTile)
            .evaluate()
            .map((e) => (e.widget as StubeMediaTile).item.id)
            .toList();
        final scrolled = offset();
        expect(scrolled, greaterThan(1000), reason: 'the page really scrolled');
        final searches = rig.searches.length;
        expect(
          searches,
          3,
          reason: 'three pages asked, the last still in flight',
        );
        final thumbs = rig.thumbs.length;
        final opened = tiles[tiles.length ~/ 2];
        final n = int.parse(opened.substring(opened.length - 12), radix: 16);

        await openPreview(tester, n);
        await backFromPreview(tester);
        await tester.pump(const Duration(milliseconds: 500));

        expect(rig.searches.length, searches, reason: 'no new search');
        expect(rig.thumbs.length, thumbs, reason: 'no new thumbnail');
        expect(offset(), scrolled, reason: 'the same scroll position');
        expect(
          find
              .byType(StubeMediaTile)
              .evaluate()
              .map((e) => (e.widget as StubeMediaTile).item.id)
              .toList(),
          tiles,
          reason: 'the same pages in the same order',
        );
        expect(find.textContaining('sunset'), findsWidgets);
        expect(
          tester.widget<TextField>(find.byType(TextField)).controller!.text,
          'sunset',
        );

        // The page in flight under the preview is the one the retained cursor asked for: it lands
        // behind the pages already shown and nothing asks twice.
        third.complete(searchPage(180, 190));
        await rig.until(() => rig.searches.length == 3, 'the pages');
        for (var i = 0; i < 40 && tile(189).evaluate().isEmpty; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -600));
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(tile(189), findsOneWidget, reason: 'the page in flight landed');
        expect(rig.searches.map((r) => r.url.queryParameters['cursor']), [
          null,
          'sealed-1',
          'sealed-2',
        ]);
      },
    );

    testWidgets('photos_search_preview_back_returns_focus_to_opened_tile', (
      tester,
    ) async {
      await open(tester);
      await results(tester);

      await openPreview(tester, 1);
      await backFromPreview(tester);

      await rig.until(
        () => focusedTile()?.item.id == searchAssetUuid(1),
        'focus on the opened tile',
      );
      expect(focusedLabel(), isNot('photos-search-results-heading'));
      // And only once: nothing moves it again.
      await tester.pump(const Duration(seconds: 1));
      expect(focusedTile()?.item.id, searchAssetUuid(1));
    });

    testWidgets('photos_search_preview_is_memory_only', (tester) async {
      await open(tester);
      await results(tester);

      await openPreview(tester, 1);
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
      final provider = shownProvider(tester);
      expect(cached(provider), isTrue, reason: 'decoded while it is shown');

      await backFromPreview(tester);
      await rig.until(() => !cached(provider), 'the decoded image to go');

      // Nothing was kept: opening the same result asks the server again.
      await openPreview(tester, 1);
      await rig.until(() => previewsOf(1).length == 2, 'a second request');
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
      expect(previewsOf(1), hasLength(2));
    });

    testWidgets('photos_search_preview_late_body_after_back_is_discarded', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await open(tester);
      await results(tester);
      final body = Completer<http.Response>();
      var answered = false;
      rig.preview = (_) async {
        final response = await body.future;
        answered = true;
        return response;
      };

      await openPreview(tester, 1);
      await rig.until(() => previewsOf(1).isNotEmpty, 'the request');
      await backFromPreview(tester);
      body.complete(http.Response.bytes(searchPng, 200));
      await rig.until(() => answered, 'the body to be delivered');
      await tester.pump(const Duration(milliseconds: 500));

      expect(shown(), findsNothing);
      expect(
        find.bySemanticsLabel(RegExp(r'^Photo 1$')),
        findsOneWidget,
        reason: 'only the result tile announces the photo, no late picture',
      );
      // It was not kept either: opening again asks again and shows nothing before the answer.
      final second = Completer<http.Response>();
      rig.preview = (_) => second.future;
      await openPreview(tester, 1);
      await rig.until(() => previewsOf(1).length == 2, 'a new request');
      expect(
        shownImage(),
        findsNothing,
        reason: 'the late body was not cached',
      );
      second.complete(http.Response.bytes(searchPng, 200));
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
      semantics.dispose();
    });

    testWidgets(
      'photos_search_preview_session_change_clears_results_and_preview',
      (tester) async {
        await open(tester);
        await results(tester);
        await openPreview(tester, 1);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        final provider = shownProvider(tester);

        // The session is replaced: the screen leaves its route, and the preview with it, though
        // the navigator they lived in stays.
        rig.current = false;
        await tester.pumpWidget(
          MaterialApp(theme: StubeTheme.light(), home: const SizedBox()),
        );
        await rig.until(
          () => shown(skipOffstage: false).evaluate().isEmpty,
          'the preview route to leave',
        );

        expect(find.byType(StubeMediaTile), findsNothing);
        await rig.until(() => !cached(provider), 'the decoded image to go');
      },
    );

    testWidgets(
      'photos_search_preview_late_body_for_a_replaced_session_is_discarded',
      (tester) async {
        await open(tester);
        await results(tester);
        final body = Completer<http.Response>();
        rig.preview = (_) => body.future;
        await openPreview(tester, 1);
        await rig.until(() => previewsOf(1).isNotEmpty, 'the request');

        rig.current = false;
        body.complete(http.Response.bytes(searchPng, 200));
        await tester.pump(const Duration(milliseconds: 500));
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await tester.pump(const Duration(milliseconds: 500));

        expect(
          shownImage(),
          findsNothing,
          reason: 'a stale session paints nothing',
        );
      },
    );
  });

  group('what it shows', () {
    testWidgets(
      'photos_search_preview_builds_no_timeline_item_month_or_count',
      (tester) async {
        await open(tester);
        await results(tester);
        await openPreview(tester, 1);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );

        for (final type in <Type>[
          StubeMediaGrid,
          StubeMediaTile,
          StubeMediaSection,
          PageView,
          InteractiveViewer,
          ListView,
          GridView,
        ]) {
          expect(
            find.descendant(of: shown(), matching: find.byType(type)),
            findsNothing,
            reason: '$type would be a timeline, pager or zoom',
          );
        }
        final texts = tester
            .widgetList<Text>(
              find.descendant(of: shown(), matching: find.byType(Text)),
            )
            .map((t) => t.data)
            .toList();
        expect(texts, ['Photo 1'], reason: 'the title, no month and no count');
      },
    );

    testWidgets('photos_search_preview_offers_only_back', (tester) async {
      final semantics = tester.ensureSemantics();
      await open(tester);
      await results(tester);
      await openPreview(tester, 1);
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');

      final appBar = tester.widget<AppBar>(
        find.descendant(of: shown(), matching: find.byType(AppBar)),
      );
      expect(appBar.actions, isNull);
      expect(
        find.descendant(of: shown(), matching: find.byType(ButtonStyleButton)),
        findsNothing,
      );
      expect(
        find.descendant(of: shown(), matching: find.byType(BackButton)),
        findsOneWidget,
      );
      final buttons = <SemanticsNode>[];
      void walk(SemanticsNode node) {
        if (node.getSemanticsData().flagsCollection.isButton) buttons.add(node);
        node.visitChildren((child) {
          walk(child);
          return true;
        });
      }

      walk(
        tester.getSemantics(
          find.descendant(of: shown(), matching: find.byType(Scaffold)).first,
        ),
      );
      expect(buttons.map((n) => n.label), ['Back']);
      semantics.dispose();
    });
  });

  group('focus', () {
    testWidgets(
      'photos_search_preview_back_focus_falls_back_when_tile_removed',
      (tester) async {
        await open(tester);
        final thumb = Completer<http.Response>();
        rig.thumbnail = (request) =>
            request.url.path.contains(searchAssetUuid(1))
            ? thumb.future
            : Future.value(http.Response.bytes(searchPng, 200));
        await tester.enterText(find.byType(TextField), 'sunset');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.until(() => tile(1).evaluate().isNotEmpty, 'the results');
        await openPreview(tester, 1);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );

        // The thumbnail of the opened result is denied while its preview is open.
        thumb.complete(searchProblem(403, 'forbidden'));
        await rig.until(() => tile(1).evaluate().isEmpty, 'the tile to go');
        expect(shown(), findsOneWidget, reason: 'the preview itself was fine');

        await backFromPreview(tester);
        await rig.until(
          () => focusedLabel() == 'photos-search-results-heading',
          'focus on the results heading',
        );
        expect(tile(1), findsNothing);
        expect(tile(0), findsOneWidget);
        expect(previewsOf(1), hasLength(1));
      },
    );
  });

  group('availability', () {
    testWidgets(
      'photos_search_preview_is_dismissed_when_search_stops_being_available',
      (tester) async {
        await open(tester);
        await results(tester);
        await openPreview(tester, 1);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        final provider = shownProvider(tester);

        rig.publish(searchConfirmed(rig.identity, sources: const []));
        await rig.until(
          () => shown(skipOffstage: false).evaluate().isEmpty,
          'the preview to close',
        );

        expect(find.byType(StubeMediaTile), findsNothing);
        await rig.until(() => !cached(provider), 'the decoded image to go');
      },
    );
  });

  group('foreground', () {
    late SignedInSearch app;
    setUp(() async => app = await SignedInSearch.create());
    tearDown(() => app.dispose());

    testWidgets(
      'photos_search_foreground_return_clears_results_pixels_semantics_and_preview_before_the_request',
      (tester) async {
        final semantics = tester.ensureSemantics();
        final net = app.net..healthyThumbnails = true;
        var asked = 0;
        net.searchAnswer = (request) async =>
            asked++ == 0 ? searchPage(0, 3) : searchPage(10, 12);
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');

        Finder resultTile(int n) => find.byWidgetPredicate(
          (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
        );
        Future<void> within(bool Function() done, String what) async {
          for (var i = 0; i < 200 && !done(); i++) {
            await tester.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await tester.pump(const Duration(milliseconds: 20));
          }
          expect(done(), isTrue, reason: 'timed out waiting for $what');
        }

        await within(() => resultTile(1).evaluate().isNotEmpty, 'the results');
        await tester.tap(resultTile(1));
        await within(
          () => find
              .descendant(
                of: find.byType(PhotosSearchStillPreview),
                matching: find.byType(Image),
              )
              .evaluate()
              .isNotEmpty,
          'the picture',
        );
        final provider = tester
            .widget<Image>(
              find.descendant(
                of: find.byType(PhotosSearchStillPreview),
                matching: find.byType(Image),
              ),
            )
            .image;
        expect(
          PaintingBinding.instance.imageCache.statusForKey(provider).tracked,
          isTrue,
        );
        final hold = Completer<void>();
        net.discoveryHold = hold;
        final asks = app.discoveryAsks;

        await app.foreground(tester);

        // The refresh request is in flight, and nothing of what was there is.
        expect(
          app.discoveryAsks,
          greaterThan(asks),
          reason: 'the refresh was asked',
        );
        expect(find.byType(PhotosSearchStillPreview), findsNothing);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.byType(StubeMediaTile), findsNothing);
        expect(find.bySemanticsLabel(RegExp('Photo [0-2]')), findsNothing);
        expect(
          net.searches,
          hasLength(1),
          reason: 'no query while the refresh is pending',
        );
        await within(
          () => !PaintingBinding.instance.imageCache
              .statusForKey(provider)
              .tracked,
          'the decoded image to go',
        );

        net.discoveryHold = null;
        hold.complete();
        await within(() => resultTile(10).evaluate().isNotEmpty, 'the rerun');
        expect(net.searches, hasLength(2), reason: 'one rerun');
        expect(net.searches.last.url.queryParameters['cursor'], isNull);
        expect(
          find.byType(PhotosSearchStillPreview),
          findsNothing,
          reason: 'the preview does not come back',
        );
        expect(resultTile(1), findsNothing);
        semantics.dispose();
      },
    );

    testWidgets(
      'photos_search_preview_sign_out_removes_the_open_preview_route',
      (tester) async {
        app.net.healthyThumbnails = true;
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        Finder preview() =>
            find.byType(PhotosSearchStillPreview, skipOffstage: false);
        Finder opened() => find.descendant(
          of: find.byType(PhotosSearchStillPreview),
          matching: find.byType(Image),
        );
        Future<void> within(bool Function() done, String what) async {
          for (var i = 0; i < 200 && !done(); i++) {
            await tester.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await tester.pump(const Duration(milliseconds: 20));
          }
          expect(done(), isTrue, reason: 'timed out waiting for $what');
        }

        final first = find.byType(StubeMediaTile).first;
        await within(() => first.evaluate().isNotEmpty, 'the results');
        await tester.tap(first);
        await within(() => opened().evaluate().isNotEmpty, 'the picture');
        final provider = tester.widget<Image>(opened()).image;

        await app.signOut(tester);

        expect(
          preview(),
          findsNothing,
          reason: 'the preview left with the session',
        );
        expect(find.byType(PhotosSearchScreen), findsNothing);
        await within(
          () => !PaintingBinding.instance.imageCache
              .statusForKey(provider)
              .tracked,
          'the decoded image to go',
        );
      },
    );
  });
}

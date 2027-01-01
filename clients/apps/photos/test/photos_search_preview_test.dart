// Opening one result in the still preview (photos-online-search group 8, task 8.1): the preview
// reads `preview` without a version, offers local zoom and Back, keeps nothing, and the results under it
// stay as they were.

import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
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
          searchItem(1, mime: 'application/pdf'),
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

    testWidgets('search_zoom_uses_loaded_preview', (tester) async {
      await open(tester);
      await results(tester);
      await openPreview(tester, 1);
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
      await tester.pumpAndSettle();
      final reads = rig.seen.length;
      final fitted = tester.getTopLeft(shownImage());
      await tester.tap(find.text('Zoom in'));
      await tester.pumpAndSettle();
      final zoomed = tester.getTopLeft(shownImage());
      expect(zoomed.dx, lessThan(fitted.dx));
      Focus.of(tester.element(find.text('Reset zoom'))).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(shownImage()).dx, lessThan(zoomed.dx));
      await tester.tap(find.text('Reset zoom'));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(shownImage()), fitted);
      expect(rig.seen, hasLength(reads));
    });

    testWidgets('search_find_selects_query', (tester) async {
      await open(tester);
      await results(tester);
      await openPreview(tester, 1);
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(shownImage(), findsOneWidget);
      await backFromPreview(tester);
      await tester.pumpAndSettle();
      expect(focusedTile()?.item.id, searchAssetUuid(1));
      final reads = rig.seen.length;
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      final field = tester.widget<TextField>(find.byType(TextField));
      expect(field.focusNode!.hasFocus, isTrue);
      expect(
        field.controller!.selection.textInside(field.controller!.text),
        'sunset',
      );
      expect(tile(1), findsOneWidget);
      expect(rig.seen, hasLength(reads));
    });

    testWidgets('photos_search_escape_returns_to_tile', (tester) async {
      await open(tester);
      await results(tester);
      await openPreview(tester, 2);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(shown(), findsNothing);
      expect(focusedTile()?.item.id, searchAssetUuid(2));
    });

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
            reason: '$type would be a timeline, pager or separate viewer',
          );
        }
        final texts = tester
            .widgetList<Text>(
              find.descendant(of: shown(), matching: find.byType(Text)),
            )
            .map((t) => t.data)
            .toList();
        expect(
          texts,
          unorderedEquals(['Photo 1', 'Zoom in']),
          reason: 'the title and zoom, no month or count',
        );
      },
    );

    testWidgets('photos_search_preview_offers_back_and_zoom', (tester) async {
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
      expect(buttons.map((n) => n.label), unorderedEquals(['Back', 'Zoom in']));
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

        // The thumbnail of the opened result is denied while its preview is open: the asset is
        // gone, so the preview closes at once and there is no tile to return to.
        thumb.complete(searchProblem(403, 'forbidden'));
        await rig.until(() => tile(1).evaluate().isEmpty, 'the tile to go');
        await rig.until(
          () => shown().evaluate().isEmpty,
          'the preview to close',
        );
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

  group('what the server says', () {
    Finder retry() =>
        find.descendant(of: shown(), matching: find.byType(FilledButton));
    Finder waiting() =>
        find.descendant(of: shown(), matching: find.textContaining('Retry in'));

    String resultOrder() => find
        .byType(StubeMediaTile)
        .evaluate()
        .map((e) => (e.widget as StubeMediaTile).item.id)
        .join(',');

    testWidgets(
      'photos_search_preview_denial_removes_only_asset_from_results',
      (tester) async {
        final semantics = tester.ensureSemantics();
        await open(tester);
        rig.preview = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(403, 'forbidden')
            : http.Response.bytes(searchPng, 200);
        await results(tester);
        final before = resultOrder();
        final thumbsOfOne = rig.thumbs
            .where((r) => r.url.path.contains(searchAssetUuid(1)))
            .length;

        await tester.tap(tile(1));
        await rig.until(
          () => tile(1).evaluate().isEmpty,
          'the denied tile to go',
        );
        await rig.until(
          () => shown().evaluate().isEmpty,
          'the preview to close',
        );

        expect(tile(0), findsOneWidget);
        expect(tile(2), findsOneWidget);
        expect(
          resultOrder().split(',').length,
          before.split(',').length - 1,
          reason: 'only that asset is gone',
        );
        expect(find.bySemanticsLabel(RegExp(r'^Photo 1$')), findsNothing);
        expect(find.byType(StubeProblemView), findsNothing);
        expect(rig.reauthentications, 0);
        expect(rig.searches, hasLength(1), reason: 'the query is not replayed');

        // Another result opens as before; the denied one is never asked for again.
        await openPreview(tester, 2);
        await backFromPreview(tester);
        await tester.pump(const Duration(seconds: 1));
        expect(tile(1), findsNothing, reason: 'denied across Back');
        expect(find.bySemanticsLabel(RegExp(r'^Photo 1$')), findsNothing);
        expect(
          previewsOf(1),
          hasLength(1),
          reason: 'no reopen, no second request',
        );
        expect(
          rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(1))),
          hasLength(thumbsOfOne),
          reason: 'its thumbnail is not asked for again either',
        );
        semantics.dispose();
      },
    );

    testWidgets('photos_search_asset_hidden_after_search_is_removed_on_open', (
      tester,
    ) async {
      await open(tester);
      rig.preview = (request) async =>
          request.url.path.contains(searchAssetUuid(1))
          ? searchProblem(404, 'not-found')
          : http.Response.bytes(searchPng, 200);
      await results(tester);

      await tester.tap(tile(1));
      await rig.until(() => shown().evaluate().isEmpty, 'the preview to close');
      await rig.until(
        () => tile(1).evaluate().isEmpty,
        'the hidden tile to go',
      );

      expect(tile(0), findsOneWidget);
      expect(tile(2), findsOneWidget);
      await rig.until(
        () => focusedLabel() == 'photos-search-results-heading',
        'focus on the results heading',
      );
      await tester.pump(const Duration(seconds: 1));
      expect(previewsOf(1), hasLength(1));
      expect(rig.searches, hasLength(1));
    });

    testWidgets(
      'photos_search_preview_derivative_unavailable_retries_without_fallback',
      (tester) async {
        await open(tester);
        var ready = false;
        rig.preview = (request) async =>
            ready || !request.url.path.contains(searchAssetUuid(1))
            ? http.Response.bytes(searchPng, 200)
            : searchProblem(404, 'derivative-unavailable');
        await results(tester);
        final thumbs = rig.thumbs.length;

        await tester.tap(tile(1));
        await rig.until(() => retry().evaluate().isNotEmpty, 'the retry');

        expect(tile(1), findsOneWidget, reason: 'the item stays');
        expect(
          shownImage(),
          findsNothing,
          reason: 'no picture to fall back to',
        );
        expect(previewsOf(1), hasLength(1));
        expect(requestsOf(1).map((r) => r.url.pathSegments.last).toSet(), {
          'thumb',
          'preview',
        }, reason: 'no original, no other rendition');
        expect(rig.thumbs.length, thumbs, reason: 'no thumbnail fallback');

        ready = true;
        await tester.tap(retry());
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        expect(previewsOf(1), hasLength(2));
        expect(requestsOf(1).map((r) => r.url.pathSegments.last).toSet(), {
          'thumb',
          'preview',
        });
        expect(rig.thumbs.length, thumbs);
      },
    );

    testWidgets(
      'photos_search_preview_401_closes_the_preview_and_keeps_results_without_signing_out',
      (tester) async {
        await open(tester);
        rig.preview = (_) async => searchProblem(401, 'unauthenticated');
        await results(tester);

        await tester.tap(tile(1));
        await rig.until(
          () => find.text('Sign in again to search').evaluate().isNotEmpty,
          'the sign-in notice',
        );
        await rig.until(
          () => shown().evaluate().isEmpty,
          'the preview to close',
        );

        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(find.byType(StubeMediaTile), findsWidgets);
        expect(
          rig.reauthentications,
          0,
          reason: 'the person signs in; nothing signs out',
        );
        expect(rig.searches, hasLength(1), reason: 'the query is not replayed');
        // The session's own token refresh may resend a 401 once; nothing of Search's own does.
        final asked = previewsOf(1).length;
        expect(asked, lessThanOrEqualTo(2));
        await tester.pump(const Duration(seconds: 2));
        expect(previewsOf(1), hasLength(asked), reason: 'no retry loop');
      },
    );

    testWidgets(
      'photos_search_preview_429_waits_only_for_search_preview_retries_and_ignores_the_library_hold',
      (tester) async {
        await open(tester);
        var limited = true;
        rig.preview = (request) async =>
            limited && request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(429, 'rate-limited', headers: {'retry-after': '60'})
            : http.Response.bytes(searchPng, 200);

        // The Library holds the same asset for ten minutes. It is another loader, on another
        // generation: nothing of it reaches Search.
        final library = PhotosLibraryThumbnailLoader(
          accountKey: 'library',
          now: () => clock,
          fetch:
              ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) =>
                  OwnerAlbumContentsClient(
                    session: rig.session,
                    httpClient: rig.client,
                    isCurrent: () => true,
                    onAuthenticationFailure: (_) async {},
                  ).getAssetThumbnail(
                    assetId: assetId,
                    variant: 'thumb',
                    version: thumbV,
                    transfer: transfer,
                    canSendRequest: canSendRequest,
                  ),
        );
        addTearDown(library.dispose);
        final held = PhotosTimelineBucketItem(
          archived: false,
          favourite: false,
          hasMotion: false,
          id: searchAssetUuid(1),
          kind: 'image',
          takenLocal: '2030-01-01T00:00:00',
          thumbV: 'library',
        );
        rig.thumbnail = (request) async =>
            request.url.queryParameters.containsKey('v')
            ? searchProblem(
                429,
                'rate-limited',
                headers: {'retry-after': '600'},
              )
            : http.Response.bytes(searchPng, 200);
        library.demand(held);
        await rig.until(
          () => library.failureFor(held) is PhotosThumbnailRetryable,
          'the Library hold',
        );
        await results(tester);

        await tester.tap(tile(1));
        await rig.until(() => waiting().evaluate().isNotEmpty, 'the wait');
        expect(
          previewsOf(1),
          hasLength(1),
          reason: 'the Library hold did not delay the first request',
        );
        expect(
          tester.widget<FilledButton>(retry()).onPressed,
          isNull,
          reason: 'its own 429 holds the retry',
        );
        expect(find.text('Retry in 60 s'), findsOneWidget);
        final semantics = tester.ensureSemantics();
        // The problem's words are read out when they appear.
        final title = find
            .descendant(of: shown(), matching: find.byType(Text))
            .first;
        expect(
          tester.getSemantics(title).getSemanticsData().flagsCollection,
          isA<SemanticsFlags>().having(
            (flags) => flags.isLiveRegion,
            'isLiveRegion',
            isTrue,
          ),
        );
        semantics.dispose();
        await tester.tap(retry(), warnIfMissed: false);
        await tester.pump(const Duration(milliseconds: 200));
        expect(previewsOf(1), hasLength(1), reason: 'nothing during the wait');

        // Only that asset waits.
        await backFromPreview(tester);
        await openPreview(tester, 2);
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        expect(previewsOf(2), hasLength(1));
        await backFromPreview(tester);

        // The wait ends with the clock, not with the Library's hold.
        expect(
          (library.failureFor(held) as PhotosThumbnailRetryable).retryAt,
          clock.add(const Duration(minutes: 10)),
        );
        clock = clock.add(const Duration(seconds: 61));
        limited = false;
        await openPreview(tester, 1);
        await rig.until(() => retry().evaluate().isNotEmpty, 'the retry');
        expect(tester.widget<FilledButton>(retry()).onPressed, isNotNull);
        await tester.tap(retry());
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        expect(previewsOf(1), hasLength(2));
      },
    );

    testWidgets(
      'photos_search_preview_429_deadline_survives_back_and_reopen_in_same_generation',
      (tester) async {
        await open(tester);
        var asked = 0;
        rig.preview = (request) async {
          if (!request.url.path.contains(searchAssetUuid(1))) {
            return http.Response.bytes(searchPng, 200);
          }
          asked++;
          return asked == 1
              ? searchProblem(
                  429,
                  'rate-limited',
                  headers: {'retry-after': '600'},
                )
              : http.Response.bytes(searchPng, 200);
        };
        await results(tester);

        await tester.tap(tile(1));
        await rig.until(() => waiting().evaluate().isNotEmpty, 'the wait');
        expect(find.text('Retry in 600 s'), findsOneWidget);
        await backFromPreview(tester);

        clock = clock.add(const Duration(seconds: 100));
        await openPreview(tester, 1);
        await rig.until(
          () => waiting().evaluate().isNotEmpty,
          'the wait again',
        );
        await tester.pump(const Duration(milliseconds: 200));
        expect(
          find.text('Retry in 500 s'),
          findsOneWidget,
          reason: 'the remaining time, not a fresh one',
        );
        expect(previewsOf(1), hasLength(1), reason: 'reopening asked nothing');
        expect(tester.widget<FilledButton>(retry()).onPressed, isNull);
        await backFromPreview(tester);

        // A new search is a new generation: the same asset starts afresh.
        await tester.enterText(find.byType(TextField), 'beach');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.until(() => rig.searches.length == 2, 'the second search');
        await rig.until(thumbnailsDone, 'its results');
        await tester.tap(tile(1));
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        expect(
          previewsOf(1),
          hasLength(2),
          reason: 'the deadline did not carry over',
        );
      },
    );

    testWidgets(
      'photos_search_preview_503_and_transport_retry_only_that_asset',
      (tester) async {
        await open(tester);
        var failure = 0;
        rig.preview = (request) async {
          if (!request.url.path.contains(searchAssetUuid(1))) {
            return http.Response.bytes(searchPng, 200);
          }
          failure++;
          return switch (failure) {
            1 => searchProblem(503, 'unavailable'),
            2 => throw http.ClientException('connection lost'),
            _ => http.Response.bytes(searchPng, 200),
          };
        };
        await results(tester);
        final searches = rig.searches.length;
        final thumbs = rig.thumbs.length;

        await tester.tap(tile(1));
        await rig.until(() => retry().evaluate().isNotEmpty, 'the retry');
        expect(tester.widget<FilledButton>(retry()).onPressed, isNotNull);
        expect(tile(1), findsOneWidget);

        await tester.tap(retry());
        await rig.until(() => previewsOf(1).length == 2, 'a transport failure');
        await rig.until(() => retry().evaluate().isNotEmpty, 'the retry again');
        expect(previewsOf(1), hasLength(2));
        expect(shownImage(), findsNothing);

        await tester.tap(retry());
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture',
        );
        expect(previewsOf(1), hasLength(3));
        expect(previewsOf(2), isEmpty, reason: 'no other asset was asked');
        expect(rig.previews, hasLength(3));
        expect(
          rig.searches.length,
          searches,
          reason: 'the query is not replayed',
        );
        expect(
          rig.thumbs.length,
          thumbs,
          reason: 'no thumbnail was asked again',
        );
        await backFromPreview(tester);
        expect(tile(1), findsOneWidget);
        expect(tile(2), findsOneWidget);
      },
    );

    testWidgets('photos_search_preview_untyped_403_and_404_retry_that_item', (
      tester,
    ) async {
      await open(tester);
      final ready = <int>{};
      rig.preview = (request) async {
        for (final entry in {1: 403, 2: 404}.entries) {
          if (request.url.path.contains(searchAssetUuid(entry.key)) &&
              !ready.contains(entry.key)) {
            return http.Response('', entry.value);
          }
        }
        return http.Response.bytes(searchPng, 200);
      };
      await results(tester);

      for (final (n, status) in [(1, 403), (2, 404)]) {
        await tester.tap(tile(n));
        await rig.until(
          () => retry().evaluate().isNotEmpty,
          'the retry for $status',
        );
        expect(
          tile(n),
          findsOneWidget,
          reason: '$status without a type is not a denial',
        );
        expect(previewsOf(n), hasLength(1));

        ready.add(n);
        await tester.tap(retry());
        await rig.until(
          () => shownImage().evaluate().isNotEmpty,
          'the picture after $status',
        );
        expect(previewsOf(n), hasLength(2));
        await backFromPreview(tester);
        expect(tile(n), findsOneWidget, reason: 'it stays across Back');
      }
      expect(rig.searches, hasLength(1));
    });
  });

  group('a denial of either rendition', () {
    final held = <int, Completer<http.Response>>{};

    Iterable<http.Request> thumbsOf(int n) =>
        rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(n)));

    /// A picture of its own per asset, so no two assets share a cache entry.
    http.Response pictureOf(http.Request request) {
      final n = [
        for (var n = 0; n < 10; n++)
          if (request.url.path.contains(searchAssetUuid(n))) n,
      ].single;
      return http.Response.bytes([...searchPng, n], 200);
    }

    /// Holds the thumbnails of [numbers]; every other one is answered at once.
    void holdThumbs(Iterable<int> numbers) {
      held
        ..clear()
        ..addEntries([for (final n in numbers) MapEntry(n, Completer())]);
      rig.thumbnail = (request) {
        for (final entry in held.entries) {
          if (request.url.path.contains(searchAssetUuid(entry.key))) {
            return entry.value.future;
          }
        }
        return Future.value(pictureOf(request));
      };
    }

    /// Five results; the held thumbnails stay pending.
    Future<void> found(WidgetTester tester) async {
      rig.answer = (_) async => searchPage(0, 5);
      await tester.enterText(find.byType(TextField), 'sunset');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await rig.until(() => tile(4).evaluate().isNotEmpty, 'the results');
    }

    Future<void> openWithPicture(WidgetTester tester, int n) async {
      await openPreview(tester, n);
      await rig.until(() => shownImage().evaluate().isNotEmpty, 'the picture');
    }

    Future<void> goneWithFocusOnHeading(WidgetTester tester, int n) async {
      await rig.until(() => shown().evaluate().isEmpty, 'the preview to close');
      await rig.until(() => tile(n).evaluate().isEmpty, 'the tile to go');
      await rig.until(
        () => focusedLabel() == 'photos-search-results-heading',
        'focus on the results heading',
      );
    }

    testWidgets(
      'photos_search_thumbnail_denial_after_the_preview_opened_closes_that_preview_and_removes_only_that_asset',
      (tester) async {
        await open(tester);
        holdThumbs([1, 2]);
        rig.preview = (request) async => pictureOf(request);
        await found(tester);

        for (final (n, status, type) in [
          (1, 403, 'forbidden'),
          (2, 404, 'not-found'),
        ]) {
          await openWithPicture(tester, n);
          final picture = shownProvider(tester);
          final others = rig.thumbs.length;
          final asked = rig.previews.length;

          held[n]!.complete(searchProblem(status, type));
          await goneWithFocusOnHeading(tester, n);

          await rig.until(() => !cached(picture), 'the picture to be evicted');
          expect(previewsOf(n), hasLength(1));
          expect(rig.previews, hasLength(asked));
          expect(rig.thumbs.length, others, reason: 'nothing else was asked');
          expect(tile(0), findsOneWidget);
          expect(tile(3), findsOneWidget);
          expect(tile(4), findsOneWidget);
          expect(rig.searches, hasLength(1));
          expect(rig.reauthentications, 0);
        }
        expect(tile(1), findsNothing);
        expect(tile(2), findsNothing);
      },
    );

    testWidgets(
      'photos_search_thumbnail_denial_while_the_preview_is_pending_means_it_never_shows_and_its_late_bytes_are_discarded',
      (tester) async {
        final semantics = tester.ensureSemantics();
        await open(tester);
        holdThumbs([1]);
        await found(tester);
        final body = Completer<http.Response>();
        var delivered = false;
        rig.preview = (_) async {
          final response = await body.future;
          delivered = true;
          return response;
        };

        await openPreview(tester, 1);
        await rig.until(() => previewsOf(1).isNotEmpty, 'the request');
        held[1]!.complete(searchProblem(403, 'forbidden'));
        await goneWithFocusOnHeading(tester, 1);

        body.complete(http.Response.bytes(searchPng, 200));
        await rig.until(() => delivered, 'the late bytes');
        await tester.pump(const Duration(seconds: 1));
        expect(shown(skipOffstage: false), findsNothing);
        expect(
          find.byType(Image).evaluate().where((e) {
            final image = e.widget as Image;
            return image.semanticLabel == 'Photo 1';
          }),
          isEmpty,
        );
        expect(find.bySemanticsLabel(RegExp(r'^Photo 1$')), findsNothing);
        expect(tile(1), findsNothing);
        expect(previewsOf(1), hasLength(1), reason: 'no second request');
        expect(thumbsOf(1), hasLength(1));
        semantics.dispose();
      },
    );

    testWidgets(
      'photos_search_preview_denial_evicts_the_thumbnail_and_discards_its_late_body',
      (tester) async {
        await open(tester);
        holdThumbs([1]);
        rig.preview = (request) async =>
            request.url.path.contains(searchAssetUuid(1)) ||
                request.url.path.contains(searchAssetUuid(2))
            ? searchProblem(403, 'forbidden')
            : pictureOf(request);
        await found(tester);
        await rig.until(
          () => tester.widget<StubeMediaTile>(tile(2)).item.thumb != null,
          'the thumbnail of photo 2',
        );
        final decoded = tester.widget<StubeMediaTile>(tile(2)).item.thumb!;
        expect(cached(decoded), isTrue);

        // Photo 1: its thumbnail is still in flight when its preview is denied.
        await tester.tap(tile(1));
        await goneWithFocusOnHeading(tester, 1);
        held[1]!.complete(http.Response.bytes(searchPng, 200));
        await tester.pump(const Duration(seconds: 1));
        expect(
          tile(1),
          findsNothing,
          reason: 'the late thumbnail is discarded',
        );
        expect(thumbsOf(1), hasLength(1));

        // Photo 2: its thumbnail is complete and decoded; the denial evicts it.
        await tester.tap(tile(2));
        await goneWithFocusOnHeading(tester, 2);
        await rig.until(() => !cached(decoded), 'the thumbnail to be evicted');
        expect(tile(2), findsNothing);
        expect(thumbsOf(2), hasLength(1));
        expect(previewsOf(1), hasLength(1));
        expect(previewsOf(2), hasLength(1));
      },
    );

    testWidgets(
      'photos_search_a_denied_asset_is_never_asked_for_again_and_a_stale_tile_action_does_nothing',
      (tester) async {
        await open(tester);
        holdThumbs([1]);
        await found(tester);
        final stale = tester.widget<StubeMediaTile>(tile(1)).onOpen!;
        await openPreview(tester, 1);
        held[1]!.complete(searchProblem(404, 'not-found'));
        await goneWithFocusOnHeading(tester, 1);
        final thumbs = rig.thumbs.length;
        final previews = rig.previews.length;

        stale();
        await tester.pump(const Duration(milliseconds: 500));
        expect(shown(skipOffstage: false), findsNothing);
        for (var i = 0; i < 3; i++) {
          await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -300));
          await tester.pump(const Duration(milliseconds: 300));
          await tester.drag(find.byType(StubeMediaGrid), const Offset(0, 300));
          await tester.pump(const Duration(milliseconds: 300));
        }
        await rig.until(() => true, 'nothing');
        expect(rig.thumbs.length, thumbs, reason: 'never asked for again');
        expect(rig.previews.length, previews, reason: 'never asked for again');
        expect(thumbsOf(1), hasLength(1));
        expect(previewsOf(1), hasLength(1));
        expect(tile(1), findsNothing);
      },
    );

    testWidgets(
      'photos_search_denying_another_asset_leaves_an_open_preview_open',
      (tester) async {
        await open(tester);
        holdThumbs([3]);
        await found(tester);
        await openWithPicture(tester, 2);

        held[3]!.complete(searchProblem(403, 'forbidden'));
        await rig.until(() => tile(3).evaluate().isEmpty, 'the tile to go');
        await tester.pump(const Duration(milliseconds: 500));
        expect(shown(), findsOneWidget, reason: 'the open preview stays');
        expect(shownImage(), findsOneWidget);
        expect(previewsOf(2), hasLength(1));

        await backFromPreview(tester);
        await rig.until(
          () => focusedTile()?.item.id == searchAssetUuid(2),
          'focus on the opened tile',
        );
        expect(tile(3), findsNothing);
        expect(tile(4), findsOneWidget);
      },
    );

    testWidgets(
      'photos_search_late_denials_and_bodies_after_back_or_disposal_are_discarded',
      (tester) async {
        await open(tester);
        holdThumbs([1, 2]);
        await found(tester);
        final body = Completer<http.Response>();
        rig.preview = (_) => body.future;

        // After Back: the preview was closed, the thumbnail is then denied.
        await openPreview(tester, 1);
        await rig.until(() => previewsOf(1).isNotEmpty, 'the request');
        await backFromPreview(tester);
        held[1]!.complete(searchProblem(403, 'forbidden'));
        await rig.until(() => tile(1).evaluate().isEmpty, 'the tile to go');
        body.complete(http.Response.bytes(searchPng, 200));
        await tester.pump(const Duration(seconds: 1));
        expect(shown(skipOffstage: false), findsNothing);
        expect(previewsOf(1), hasLength(1));
        expect(thumbsOf(1), hasLength(1));

        // After disposal: the screen is gone when the denial arrives.
        await tester.pumpWidget(
          MaterialApp(theme: StubeTheme.light(), home: const SizedBox()),
        );
        held[2]!.complete(searchProblem(404, 'not-found'));
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        await tester.pump(const Duration(seconds: 1));
        expect(tester.takeException(), isNull);
        expect(find.byType(StubeMediaTile), findsNothing);
      },
    );

    testWidgets(
      'photos_search_untyped_and_derivative_unavailable_thumbnail_failures_keep_the_item',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? http.Response('', 403)
            : request.url.path.contains(searchAssetUuid(2))
            ? http.Response('', 404)
            : request.url.path.contains(searchAssetUuid(3))
            ? searchProblem(404, 'derivative-unavailable')
            : http.Response.bytes(searchPng, 200);
        await found(tester);
        for (final n in [1, 2, 3]) {
          await rig.until(
            () => tester.widget<StubeMediaTile>(tile(n)).item.failed,
            'photo $n to show it failed',
          );
        }
        await tester.pump(const Duration(seconds: 1));
        for (final n in [1, 2, 3]) {
          expect(tile(n), findsOneWidget, reason: 'photo $n stays');
          expect(thumbsOf(n), hasLength(1));
        }
        expect(previewsOf(1), isEmpty);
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
      'photos_search_foreground_dismisses_the_preview_route_before_the_refresh_is_dispatched',
      (tester) async {
        // One ordered log: the navigator's own report of the preview route leaving, and the
        // transport's report of the refresh the moment it is dispatched.
        final events = <String>[];
        final observer = _RouteLog(events);
        app.net
          ..healthyThumbnails = true
          ..onDispatch = (request) {
            if (request.url.path == '/.well-known/stube') {
              events.add('refresh dispatched');
            }
          };
        await app.open(tester, observers: [observer]);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        final first = find.byType(StubeMediaTile).first;
        Future<void> within(bool Function() done, String what) async {
          for (var i = 0; i < 200 && !done(); i++) {
            await tester.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await tester.pump(const Duration(milliseconds: 20));
          }
          expect(done(), isTrue, reason: 'timed out waiting for $what');
        }

        await within(() => first.evaluate().isNotEmpty, 'the results');
        await tester.tap(first);
        await within(
          () => find.byType(PhotosSearchStillPreview).evaluate().isNotEmpty,
          'the preview',
        );
        observer.watched = ModalRoute.of(
          tester.element(find.byType(PhotosSearchStillPreview)),
        );
        expect(observer.watched, isNotNull);
        events.clear();
        final asks = app.discoveryAsks;
        final hold = Completer<void>();
        app.net.discoveryHold = hold;

        await app.foreground(tester);

        expect(events, [
          'preview route removed',
          'refresh dispatched',
        ], reason: 'the route leaves first; exactly one refresh follows');
        expect(app.discoveryAsks, asks + 1);
        expect(find.byType(PhotosSearchStillPreview), findsNothing);
        expect(find.byType(StubeMediaTile), findsNothing);
        app.net.discoveryHold = null;
        hold.complete();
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

/// Logs, into a shared log, the moment the watched route leaves the navigator.
class _RouteLog extends NavigatorObserver {
  _RouteLog(this.events);

  final List<String> events;
  Route<dynamic>? watched;

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (identical(route, watched)) events.add('preview route removed');
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (identical(route, watched)) events.add('preview route removed');
  }
}

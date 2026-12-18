// What the review of the search screen asked for (photos-online-search group 7, task 7.2): a
// terminal denial or lost sign-in on a later page ends the whole search, a stale call is told
// from an unrelated StateError, a Retry-After holds only its own request even when Enter repeats
// it, and a failed thumbnail that cannot open has its own Retry.

import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_search_controller.dart';
import 'package:photos/photos_search_retry_after.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;
  late DateTime clock;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    clock = DateTime(2030, 1, 1, 15);
    await rig.pump(now: () => clock);
  }

  Future<void> scrollToEnd(WidgetTester tester) async {
    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
    await rig.settle();
  }

  Finder tile(int n) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
  );

  Iterable<http.Request> thumbsOf(int n) =>
      rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(n)));

  /// The screen's typed text field, as a person's Enter reaches it.
  Future<void> enter(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await rig.settle();
  }

  group('terminal access failures on a later page', () {
    for (final (status, name, expected) in [
      (403, 'forbidden', 'Synthetic forbidden'),
      (401, 'unauthenticated', 'Sign in again to search'),
    ]) {
      testWidgets(
        'photos_search_continuation_${status}_clears_every_result_thumbnail_and_the_cursor',
        (tester) async {
          await open(tester);
          rig.answer = (request) async =>
              request.url.queryParameters['cursor'] == null
              ? searchPage(0, 90, next: 'sealed-1')
              : searchProblem(status, name);
          final late = Completer<http.Response>();
          rig.thumbnail = (request) =>
              request.url.path.contains(searchAssetUuid(0))
              ? late.future
              : Future.value(http.Response.bytes(searchPng, 200));
          await rig.submit('sunset');
          expect(find.byType(StubeMediaGrid), findsOneWidget);

          await tester.drag(
            find.byType(StubeMediaGrid),
            const Offset(0, -4000),
          );
          await rig.settle(until: find.text(expected));

          expect(find.text(expected), findsOneWidget);
          expect(
            find.byType(StubeMediaGrid),
            findsNothing,
            reason: 'nothing stays that access no longer allows',
          );
          expect(find.byType(StubeMediaTile), findsNothing);
          expect(find.text('Retry'), findsNothing);
          expect(rig.reauthentications, 0, reason: 'never a sign-out');

          // A body that was still in flight shows nothing, and the cursor is never sent again.
          late.complete(http.Response.bytes(searchPng, 200));
          await rig.settle();
          expect(find.byType(StubeMediaGrid), findsNothing);
          final asked = rig.searches.length;
          await rig.settle();
          expect(rig.searches, hasLength(asked));
          expect(
            rig.searches.where(
              (r) => r.url.queryParameters['cursor'] == 'sealed-1',
            ),
            hasLength(status == 401 ? greaterThanOrEqualTo(1) : 1),
          );
        },
      );
    }

    for (final (status, name, kind) in [
      (403, 'forbidden', PhotosSearchFailureKind.denied),
      (
        401,
        'unauthenticated',
        PhotosSearchFailureKind.reauthenticationRequired,
      ),
    ]) {
      testWidgets(
        'photos_search_controller_continuation_${status}_invalidates_the_generation_and_forgets_the_cursor',
        (tester) async {
          await open(tester);
          late final PhotosSearchController controller;
          final client = PhotosSearchClient(
            session: rig.session,
            httpClient: rig.client,
            isCurrent: () => true,
            searchGeneration: () => controller.generation,
            snapshot: () => rig.snapshot,
          );
          controller = PhotosSearchController(client: client, now: () => clock);
          addTearDown(controller.dispose);
          rig.answer = (request) async =>
              request.url.queryParameters['cursor'] == null
              ? searchPage(0, 3, next: 'sealed-1')
              : searchProblem(status, name);
          controller.submit('sunset');
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 50)),
          );
          expect(controller.hits, hasLength(3));
          final before = controller.generation;

          controller.loadMore();
          for (var i = 0; i < 120 && controller.hits.isNotEmpty; i++) {
            await tester.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await tester.pump(const Duration(milliseconds: 50));
          }

          expect(controller.generation, greaterThan(before));
          expect(controller.hits, isEmpty);
          expect(controller.hasMore, isFalse);
          expect(controller.pageFailure, isNull);
          expect(controller.failure?.kind, kind);
          expect(controller.phase, switch (kind) {
            PhotosSearchFailureKind.denied => PhotosSearchPhase.denied,
            _ => PhotosSearchPhase.reauthenticate,
          });
        },
      );
    }

    testWidgets(
      'photos_search_continuation_503_keeps_the_pages_that_are_loaded',
      (tester) async {
        await open(tester);
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : searchProblem(503, 'unavailable');
        await rig.submit('sunset');
        await scrollToEnd(tester);

        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(find.text('Retry'), findsOneWidget);
      },
    );
  });

  group('a stale call is not an unrelated StateError', () {
    testWidgets(
      'photos_search_unrelated_state_error_on_the_first_page_is_reported_with_a_scoped_retry',
      (tester) async {
        await open(tester);
        rig.answer = (_) => throw StateError('the transport broke');
        await rig.submit('sunset');

        expect(tester.takeException(), isA<StateError>());
        expect(find.text('Retry'), findsOneWidget);
        expect(find.text('No photos match'), findsNothing);

        rig.answer = (_) async => searchPage(0, 3);
        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(rig.searches, hasLength(2), reason: 'only that request again');
      },
    );

    testWidgets(
      'photos_search_unrelated_state_error_on_a_continuation_page_is_reported_with_a_scoped_retry',
      (tester) async {
        await open(tester);
        var pages = 0;
        rig.answer = (request) async {
          if (request.url.queryParameters['cursor'] == null) {
            return searchPage(0, 90, next: 'sealed-1');
          }
          pages++;
          if (pages == 1) throw StateError('the transport broke');
          return searchPage(90, 95);
        };
        await rig.submit('sunset');
        await scrollToEnd(tester);

        expect(tester.takeException(), isA<StateError>());
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(find.text('Retry'), findsOneWidget);
        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(find.text('Retry'), findsNothing);
      },
    );

    testWidgets(
      'photos_search_unrelated_state_error_on_the_probe_retry_is_reported_with_a_scoped_retry',
      (tester) async {
        await open(tester);
        var probes = 0;
        rig.answer = (request) async {
          if (request.url.path == '/api/v1/search') return searchPage(0, 0);
          probes++;
          if (probes == 1) return searchProblem(503, 'unavailable');
          throw StateError('the transport broke');
        };
        await rig.submit('zebra');
        expect(find.text('Retry'), findsOneWidget, reason: 'the probe failed');
        expect(tester.takeException(), isNull);

        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(tester.takeException(), isA<StateError>());
        expect(find.text('Retry'), findsOneWidget);
      },
    );

    testWidgets(
      'photos_search_a_genuinely_stale_call_is_dropped_silently_on_every_path',
      (tester) async {
        // First page: the session ends while the answer is on its way.
        await open(tester);
        var held = Completer<http.Response>();
        rig.answer = (_) => held.future;
        await tester.enterText(find.byType(TextField), 'sunset');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await tester.pump();
        rig.current = false;
        held.complete(searchPage(0, 3));
        await rig.settle();
        expect(
          tester.takeException(),
          isNull,
          reason: 'a stale first page is not an error',
        );
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.text('Retry'), findsNothing);

        // Continuation page.
        rig.current = true;
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : (held = Completer<http.Response>()).future;
        await rig.submit('moon');
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await tester.pump();
        rig.current = false;
        held.complete(searchPage(90, 95));
        await rig.settle();
        expect(
          tester.takeException(),
          isNull,
          reason: 'a stale page is not an error',
        );

        // Probe retry.
        rig.current = true;
        var probes = 0;
        rig.answer = (request) async {
          if (request.url.path == '/api/v1/search') return searchPage(0, 0);
          probes++;
          if (probes == 1) return searchProblem(503, 'unavailable');
          held = Completer<http.Response>();
          return held.future;
        };
        await rig.submit('zebra');
        expect(find.text('Retry'), findsOneWidget);
        await tester.tap(find.text('Retry'));
        await tester.pump();
        rig.current = false;
        held.complete(searchProblem(503, 'unavailable'));
        await rig.settle();
        expect(
          tester.takeException(),
          isNull,
          reason: 'a stale probe is not an error',
        );
      },
    );
  });

  group('a Retry-After holds only the request that received it', () {
    for (final (status, name) in [
      (429, 'rate-limited'),
      (503, 'unavailable'),
    ]) {
      testWidgets(
        'photos_search_repeated_enter_on_the_same_query_waits_for_its_retry_after_$status',
        (tester) async {
          await open(tester);
          rig.answer = (request) async =>
              request.url.queryParameters['query'] == 'sunset'
              ? searchProblem(status, name, headers: {'retry-after': '60'})
              : searchPage(0, 3);
          await rig.submit('sunset');
          expect(rig.searches, hasLength(1));

          await enter(tester, 'sunset');
          await enter(tester, '  sunset  ');
          expect(
            rig.searches,
            hasLength(1),
            reason: 'the same trimmed query waits',
          );

          await enter(tester, 'moon');
          expect(rig.searches, hasLength(2), reason: 'another query sends now');
          expect(find.byType(StubeMediaGrid), findsOneWidget);

          // Another query's answer does not end sunset's wait.
          await enter(tester, 'sunset');
          expect(rig.searches, hasLength(2), reason: 'still inside the wait');

          clock = clock.add(const Duration(seconds: 61));
          await enter(tester, 'sunset');
          expect(rig.searches, hasLength(3), reason: 'the wait is over');
        },
      );
    }

    testWidgets('photos_search_retry_after_is_clamped_and_none_means_no_hold', (
      tester,
    ) async {
      await open(tester);
      rig.answer = (_) async =>
          searchProblem(429, 'rate-limited', headers: {'retry-after': '86400'});
      await rig.submit('sunset');
      await enter(tester, 'sunset');
      expect(rig.searches, hasLength(1), reason: 'inside the held time');

      clock = clock.add(photosSearchRetryAfterCap + const Duration(seconds: 1));
      await enter(tester, 'sunset');
      expect(
        rig.searches,
        hasLength(2),
        reason: 'a day is read as ten minutes',
      );

      clock = clock.add(photosSearchRetryAfterCap + const Duration(seconds: 1));
      rig.answer = (_) async => searchProblem(429, 'rate-limited');
      await enter(tester, 'sunset');
      expect(rig.searches, hasLength(3));
      await enter(tester, 'sunset');
      expect(
        rig.searches,
        hasLength(4),
        reason: 'no Retry-After holds nothing',
      );
    });

    testWidgets(
      'photos_search_controller_retry_of_a_held_page_sends_nothing_until_the_wait_ends',
      (tester) async {
        await open(tester);
        late final PhotosSearchController controller;
        final client = PhotosSearchClient(
          session: rig.session,
          httpClient: rig.client,
          isCurrent: () => true,
          searchGeneration: () => controller.generation,
          snapshot: () => rig.snapshot,
        );
        controller = PhotosSearchController(client: client, now: () => clock);
        addTearDown(controller.dispose);
        var page = 0;
        rig.answer = (request) async {
          if (request.url.queryParameters['cursor'] == null) {
            return searchPage(0, 3, next: 'sealed-1');
          }
          page++;
          return page == 1
              ? searchProblem(
                  429,
                  'rate-limited',
                  headers: {'retry-after': '60'},
                )
              : searchPage(3, 5);
        };
        controller.submit('sunset');
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        controller.loadMore();
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        expect(controller.pageFailure, isNotNull);
        expect(rig.searches, hasLength(2));

        controller.retry();
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        expect(rig.searches, hasLength(2), reason: 'held');

        clock = clock.add(const Duration(seconds: 61));
        controller.retry();
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        expect(rig.searches, hasLength(3));
        expect(controller.hits, hasLength(5));
      },
    );
  });

  group('a failed thumbnail that cannot open', () {
    for (final (name, mime) in [
      ('video', 'video/mp4'),
      ('unknown', 'application/x-thing'),
    ]) {
      testWidgets(
        'photos_search_failed_${name}_thumbnail_has_its_own_retry_and_the_tile_stays_non_openable',
        (tester) async {
          final handle = tester.ensureSemantics();
          await open(tester);
          rig.answer = (_) async => searchPage(0, 3, mime: mime);
          rig.thumbnail = (request) async =>
              request.url.path.contains(searchAssetUuid(1))
              ? searchProblem(503, 'unavailable')
              : http.Response.bytes(searchPng, 200);
          await rig.submit('sunset');

          expect(tester.widget<StubeMediaTile>(tile(1)).item.failed, isTrue);
          final tileNode = tester.getSemantics(tile(1));
          expect(tileNode.flagsCollection.isButton, isFalse);
          final retry = find.bySemanticsLabel(RegExp('^Retry thumbnail'));
          expect(retry, findsOneWidget, reason: 'only the failed tile');
          final node = tester.getSemantics(retry);
          expect(node.flagsCollection.isButton, isTrue);
          expect(
            node.getSemanticsData().hasAction(SemanticsAction.tap),
            isTrue,
          );
          expect(
            node.rect.shortestSide,
            greaterThanOrEqualTo(
              StubeTheme.light().extension<StubeTokens>()!.touchTarget,
            ),
          );

          await tester.tap(retry);
          await rig.settle();
          expect(thumbsOf(1), hasLength(2), reason: 'asked again once');
          expect(thumbsOf(0), hasLength(1));
          expect(thumbsOf(2), hasLength(1));
          handle.dispose();
        },
      );
    }

    testWidgets(
      'photos_search_terminal_thumbnail_failures_have_no_retry_action',
      (tester) async {
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (_) async => searchPage(0, 3, mime: 'video/mp4');
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(403, 'forbidden')
            : request.url.path.contains(searchAssetUuid(2))
            ? searchProblem(404, 'not-found')
            : http.Response.bytes(searchPng, 200);
        await rig.submit('sunset');

        expect(tile(1), findsNothing);
        expect(tile(2), findsNothing);
        expect(find.bySemanticsLabel(RegExp('^Retry thumbnail')), findsNothing);
        handle.dispose();
      },
    );

    testWidgets(
      'photos_search_healthy_non_image_tiles_stay_inert_and_an_image_tile_retries_through_the_tile',
      (tester) async {
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (_) async => searchPage(0, 3, mime: 'video/mp4');
        await rig.submit('sunset');
        expect(find.bySemanticsLabel(RegExp('^Retry thumbnail')), findsNothing);
        for (final n in [0, 1, 2]) {
          expect(
            tester.getSemantics(tile(n)).flagsCollection.isButton,
            isFalse,
          );
        }

        rig.answer = (_) async => searchPage(0, 3);
        rig.thumbnail = (_) async => searchProblem(503, 'unavailable');
        await rig.submit('moon');
        expect(
          find.bySemanticsLabel(RegExp('^Retry thumbnail')),
          findsNothing,
          reason: 'an image tile retries by its own tap',
        );
        handle.dispose();
      },
    );
  });
}

// What the review of the search screen asked for (photos-online-search group 7, task 7.2): a
// terminal denial or lost sign-in on a later page ends the whole search, a stale call is told
// from an unrelated StateError, a Retry-After holds only its own request even when Enter repeats
// it, and a failed thumbnail that cannot open has its own Retry.

import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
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

  PhotosSearchController controllerOver(WidgetTester tester) {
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
    return controller;
  }

  Future<void> wait(WidgetTester tester) => tester.runAsync(
    () => Future<void>.delayed(const Duration(milliseconds: 60)),
  );

  group('terminal access failures on a later page', () {
    for (final (status, name, expected) in [
      (403, 'forbidden', 'Synthetic forbidden'),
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
            hasLength(1),
          );
        },
      );
    }

    for (final (status, name, kind) in [
      (403, 'forbidden', PhotosSearchFailureKind.denied),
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
          expect(controller.phase, PhotosSearchPhase.denied);
        },
      );
    }

    testWidgets(
      'photos_search_continuation_401_keeps_the_results_and_asks_to_sign_in',
      (tester) async {
        await open(tester);
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : searchProblem(401, 'unauthenticated');
        await rig.submit('sunset');
        await scrollToEnd(tester);
        await rig.settle(until: find.text('Sign in again to search'));

        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(find.text('Sign in again to search'), findsOneWidget);
        expect(find.text('Retry'), findsNothing);
        expect(rig.reauthentications, 0, reason: 'never a sign-out');
        final asked = rig.searches.length;
        await rig.settle();
        expect(rig.searches, hasLength(asked), reason: 'no paging loop');
      },
    );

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

  group('waits are kept per exact request', () {
    final now = DateTime(2030, 1, 1, 15);
    Duration after(int seconds) => Duration(seconds: seconds);

    test('photos_search_holds_one_wait_per_exact_request_and_never_replace_each_other', () {
      final holds = PhotosSearchHolds();
      final a = PhotosSearchHolds.first('sunset');
      final b = PhotosSearchHolds.first('moon');
      holds
        ..hold(a, after(60), now)
        ..hold(b, after(5), now);

      expect(holds.isHeld(a, now), isTrue);
      expect(holds.isHeld(b, now), isTrue);
      expect(holds.isHeld(PhotosSearchHolds.first('beach'), now), isFalse);
      final later = now.add(after(6));
      expect(holds.isHeld(b, later), isFalse, reason: 'moon waited its 5 s');
      expect(holds.isHeld(a, later), isTrue, reason: 'sunset still waits');
      expect(holds.isHeld(a, now.add(after(61))), isFalse);
    });

    test(
      'photos_search_holds_tell_first_page_continuation_cursor_and_probe_apart',
      () {
        final holds = PhotosSearchHolds();
        holds.hold(PhotosSearchHolds.page('sunset', 'c1'), after(60), now);
        expect(
          holds.isHeld(PhotosSearchHolds.page('sunset', 'c1'), now),
          isTrue,
        );
        expect(
          holds.isHeld(PhotosSearchHolds.page('sunset', 'c2'), now),
          isFalse,
        );
        expect(holds.isHeld(PhotosSearchHolds.first('sunset'), now), isFalse);
        expect(holds.isHeld(PhotosSearchHolds.probe('sunset'), now), isFalse);

        holds.hold(PhotosSearchHolds.probe('zebra'), after(60), now);
        expect(holds.isHeld(PhotosSearchHolds.probe('zebra'), now), isTrue);
        expect(holds.isHeld(PhotosSearchHolds.first('zebra'), now), isFalse);
        holds.hold(PhotosSearchHolds.first('zebra'), after(30), now);
        expect(
          holds.isHeld(PhotosSearchHolds.probe('zebra'), now.add(after(31))),
          isTrue,
          reason: 'the search wait ending does not end the probe wait',
        );
      },
    );

    test('photos_search_holds_keep_the_longer_wait_of_one_key_and_clamp_every_value', () {
      final holds = PhotosSearchHolds();
      final key = PhotosSearchHolds.first('sunset');
      holds
        ..hold(key, after(60), now)
        ..hold(key, after(5), now);
      expect(
        holds.isHeld(key, now.add(after(30))),
        isTrue,
        reason: 'longer kept',
      );

      for (final unusable in <Duration?>[
        null,
        Duration.zero,
        const Duration(seconds: -5),
      ]) {
        final other = PhotosSearchHolds();
        other.hold(key, unusable, now);
        expect(other.length, 0, reason: '$unusable holds nothing');
      }
      final capped = PhotosSearchHolds()
        ..hold(key, const Duration(days: 3650000), now);
      expect(
        capped.isHeld(
          key,
          now.add(photosSearchRetryAfterCap - const Duration(seconds: 1)),
        ),
        isTrue,
      );
      expect(
        capped.isHeld(key, now.add(photosSearchRetryAfterCap)),
        isFalse,
        reason: 'ten minutes at most, and no overflow',
      );
    });

    test('photos_search_holds_prune_what_ended_on_read_and_on_write_and_stay_bounded', () {
      final holds = PhotosSearchHolds(maxEntries: 3);
      for (var n = 0; n < 3; n++) {
        holds.hold(PhotosSearchHolds.first('q$n'), after(5), now);
      }
      expect(holds.length, 3);

      holds.isHeld(PhotosSearchHolds.first('other'), now.add(after(6)));
      expect(holds.length, 0, reason: 'a read forgets what ended');

      for (var n = 0; n < 3; n++) {
        holds.hold(PhotosSearchHolds.first('q$n'), after(5), now);
      }
      holds.hold(PhotosSearchHolds.first('late'), after(60), now.add(after(6)));
      expect(holds.length, 1, reason: 'a write forgets what ended');

      for (var n = 0; n < 50; n++) {
        holds.hold(PhotosSearchHolds.first('many$n'), after(60 + n), now);
      }
      expect(
        holds.length,
        lessThanOrEqualTo(3),
        reason: 'never grows past its cap',
      );
      expect(
        holds.isHeld(PhotosSearchHolds.first('many49'), now),
        isTrue,
        reason: 'the one ending last is kept',
      );

      holds.clear();
      expect(holds.length, 0);
    });

    testWidgets(
      'photos_search_a_second_query_wait_does_not_replace_the_first',
      (tester) async {
        await open(tester);
        rig.answer = (request) async {
          switch (request.url.queryParameters['query']) {
            case 'sunset':
              return searchProblem(
                429,
                'rate-limited',
                headers: {'retry-after': '60'},
              );
            case 'moon':
              return searchProblem(
                429,
                'rate-limited',
                headers: {'retry-after': '5'},
              );
            default:
              return searchPage(0, 3);
          }
        };
        await rig.submit('sunset');
        await rig.submit('moon');
        expect(rig.searches, hasLength(2));

        await rig.submit('beach');
        expect(rig.searches, hasLength(3), reason: 'a new query is never held');

        clock = clock.add(after(6));
        await rig.submit('moon');
        expect(rig.searches, hasLength(4), reason: 'moon waited its own 5 s');
        await rig.submit('sunset');
        expect(
          rig.searches,
          hasLength(4),
          reason: 'sunset still waits its 60 s',
        );
        await rig.submit('beach');
        expect(rig.searches, hasLength(5));

        clock = clock.add(after(60));
        await rig.submit('sunset');
        expect(rig.searches, hasLength(6), reason: 'sunset waited all of it');
      },
    );

    testWidgets(
      'photos_search_load_more_of_a_held_continuation_waits_even_after_the_same_query_is_submitted_again',
      (tester) async {
        await open(tester);
        var secondPages = 0;
        rig.answer = (request) async {
          final cursor = request.url.queryParameters['cursor'];
          if (cursor == null) {
            return searchPage(0, 90, next: 'sealed-1');
          }
          secondPages++;
          return secondPages == 1
              ? searchProblem(
                  429,
                  'rate-limited',
                  headers: {'retry-after': '60'},
                )
              : searchPage(90, 95);
        };
        await rig.submit('sunset');
        await scrollToEnd(tester);
        expect(rig.searches, hasLength(2));

        // The same query again: the first page is not held, its next page is.
        await rig.submit('sunset');
        expect(rig.searches, hasLength(3));
        await scrollToEnd(tester);
        await scrollToEnd(tester);
        expect(
          rig.searches.where((r) => r.url.queryParameters['cursor'] != null),
          hasLength(1),
          reason: 'the held cursor is not sent inside its wait',
        );

        clock = clock.add(after(61));
        await scrollToEnd(tester);
        expect(
          rig.searches.where((r) => r.url.queryParameters['cursor'] != null),
          hasLength(2),
          reason: 'sent once the wait is over',
        );
      },
    );

    testWidgets(
      'photos_search_a_different_cursor_of_the_same_query_is_not_held',
      (tester) async {
        await open(tester);
        final controller = controllerOver(tester);
        var run = 0;
        rig.answer = (request) async {
          final cursor = request.url.queryParameters['cursor'];
          if (cursor == null) {
            run++;
            return searchPage(0, 3, next: run == 1 ? 'sealed-1' : 'sealed-2');
          }
          return cursor == 'sealed-1'
              ? searchProblem(
                  429,
                  'rate-limited',
                  headers: {'retry-after': '60'},
                )
              : searchPage(3, 5);
        };
        controller.submit('sunset');
        await wait(tester);
        controller.loadMore();
        await wait(tester);
        expect(controller.pageFailure, isNotNull);

        controller.submit('sunset');
        await wait(tester);
        controller.loadMore();
        await wait(tester);
        expect(rig.searches.map((r) => r.url.queryParameters['cursor']), [
          null,
          'sealed-1',
          null,
          'sealed-2',
        ], reason: 'sealed-2 is another request than the held sealed-1');
        expect(controller.hits, hasLength(5));
      },
    );

    Iterable<http.Request> modulesCalls() =>
        rig.seen.where((r) => r.url.path == '/api/v1/household/modules');

    testWidgets(
      'photos_search_probe_and_search_waits_do_not_block_each_other',
      (tester) async {
        await open(tester);
        final controller = controllerOver(tester);
        rig.answer = (request) async => request.url.path == '/api/v1/search'
            ? searchPage(0, 0)
            : searchProblem(503, 'unavailable', headers: {'retry-after': '60'});
        controller.submit('zebra');
        await wait(tester);
        expect(controller.failure, isNotNull, reason: 'the probe failed');
        expect(modulesCalls(), hasLength(1));

        controller.retry();
        await wait(tester);
        expect(
          modulesCalls(),
          hasLength(1),
          reason: 'the probe waits its 60 s',
        );
        expect(rig.searches, hasLength(1));

        controller.submit('zebra');
        await wait(tester);
        expect(
          rig.searches,
          hasLength(2),
          reason: 'the probe wait does not hold the search itself',
        );
        expect(
          modulesCalls(),
          hasLength(1),
          reason: 'but the empty page does not send the waiting probe again',
        );
      },
    );

    testWidgets(
      'photos_search_a_held_probe_is_not_sent_by_a_second_empty_search_and_its_deadline_never_moves',
      (tester) async {
        await open(tester);
        final controller = controllerOver(tester);
        var probes = 0;
        rig.answer = (request) async {
          if (request.url.path == '/api/v1/search') return searchPage(0, 0);
          probes++;
          return probes == 1
              ? searchProblem(
                  503,
                  'unavailable',
                  headers: {'retry-after': '60'},
                )
              : searchModules(photosEnabled: true);
        };
        final start = clock;
        controller.submit('zebra');
        await wait(tester);
        expect((rig.searches.length, modulesCalls().length), (1, 1));

        clock = start.add(after(30));
        controller.submit('zebra');
        await wait(tester);
        expect((rig.searches.length, modulesCalls().length), (2, 1));
        expect(controller.phase, PhotosSearchPhase.failed);
        expect(
          controller.failure!.retryAfter,
          after(30),
          reason: 'what is left of the original 60 s',
        );
        controller.retry();
        await wait(tester);
        expect((rig.searches.length, modulesCalls().length), (2, 1));

        clock = start.add(after(59));
        controller.submit('zebra');
        await wait(tester);
        controller.retry();
        await wait(tester);
        expect((rig.searches.length, modulesCalls().length), (3, 1));
        expect(
          controller.failure!.retryAfter,
          after(1),
          reason: 'a suppressed attempt never moves the deadline',
        );

        clock = start.add(after(61));
        controller.retry();
        await wait(tester);
        expect(
          (rig.searches.length, modulesCalls().length),
          (3, 2),
          reason: 'after the wait only the probe is sent, never the search',
        );
        expect(controller.phase, PhotosSearchPhase.noMatches);
      },
    );

    testWidgets(
      'photos_search_a_held_probe_does_not_block_or_alter_a_search_with_hits',
      (tester) async {
        await open(tester);
        final controller = controllerOver(tester);
        rig.answer = (request) async {
          if (request.url.path != '/api/v1/search') {
            return searchProblem(
              503,
              'unavailable',
              headers: {'retry-after': '60'},
            );
          }
          return request.url.queryParameters['query'] == 'zebra'
              ? searchPage(0, 0)
              : searchPage(0, 3);
        };
        controller.submit('zebra');
        await wait(tester);
        expect(modulesCalls(), hasLength(1));

        controller.submit('sunset');
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.results);
        expect(controller.hits, hasLength(3));
        expect(
          modulesCalls(),
          hasLength(1),
          reason: 'a page with hits probes nothing',
        );
      },
    );

    testWidgets('photos_search_clear_forgets_the_query_and_every_wait', (
      tester,
    ) async {
      await open(tester);
      final controller = controllerOver(tester);
      rig.answer = (_) async =>
          searchProblem(429, 'rate-limited', headers: {'retry-after': '60'});
      controller.submit('sunset');
      await wait(tester);
      controller.submit('moon');
      await wait(tester);
      expect(controller.holdCount, 2);

      controller.clear();
      expect(controller.holdCount, 0);
      expect(controller.query, isEmpty);
      controller.submit('sunset');
      await wait(tester);
      expect(
        rig.searches,
        hasLength(3),
        reason: 'a new session starts with no waits',
      );
    });

    testWidgets(
      'photos_search_a_new_screen_starts_with_no_waits_and_no_query',
      (tester) async {
        await open(tester);
        rig.answer = (_) async =>
            searchProblem(429, 'rate-limited', headers: {'retry-after': '60'});
        await rig.submit('sunset');
        expect(rig.searches, hasLength(1));

        // The screen goes with a sign-out, a switch or a replaced session; a new one is another.
        await tester.pumpWidget(const SizedBox());
        await rig.pump(now: () => clock);
        expect(find.byType(TextField), findsOneWidget);
        expect(
          tester
              .widget<EditableText>(find.byType(EditableText))
              .controller
              .text,
          isEmpty,
        );
        await rig.submit('sunset');
        expect(
          rig.searches,
          hasLength(2),
          reason: 'nothing of the old screen is kept',
        );
      },
    );
  });

  group('a failed thumbnail that cannot open', () {
    for (final (name, mime) in [
      ('document', 'application/pdf'),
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
      'photos_search_healthy_tiles_of_other_types_stay_inert_and_an_image_tile_retries_through_the_tile',
      (tester) async {
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (_) async => searchPage(0, 3, mime: 'application/pdf');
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

// The states of the Library's search screen (photos-online-search group 7, task 7.2): empty,
// denied, disabled, retryable and rate-limited, drawn from the problem `type`, with a retry only
// for a failure that can pass and a Retry-After that holds only the request that received it.

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/search_app_rig.dart';
import 'support/search_rig.dart';
import 'support/search_tab.dart';

const _modulesPath = '/api/v1/household/modules';

/// The words are read out when they appear.
void expectAnnounced(WidgetTester tester, String words) {
  final semantics = tester.ensureSemantics();
  final data = tester.getSemantics(find.text(words)).getSemanticsData();
  expect(data.flagsCollection.isLiveRegion, isTrue, reason: words);
  semantics.dispose();
}

void main() {
  late SearchRig rig;
  late DateTime clock;

  Future<void> open(WidgetTester tester, {bool pump = true}) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    clock = DateTime.now();
    if (pump) await rig.pump(now: () => clock);
  }

  Finder tile(int n) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
  );

  Iterable<http.Request> thumbsOf(int n) =>
      rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(n)));

  group('empty first page', () {
    testWidgets(
      'photos_search_empty_result_is_no_matches_and_does_not_claim_an_empty_library',
      (tester) async {
        await open(tester);
        rig.answer = (request) async => request.url.path == _modulesPath
            ? searchModules(photosEnabled: true)
            : searchPage(0, 0);
        await rig.submit('zebra');

        expect(find.text(photosSearchEmptyTitle), findsOneWidget);
        expect(find.text('No photos yet'), findsNothing);
        expect(find.textContaining('library'), findsNothing);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.text('Retry'), findsNothing);
      },
    );

    testWidgets(
      'photos_search_empty_state_copy_is_exactly_the_scoped_statement_plus_the_owner_admin_line',
      (tester) async {
        const statement =
            'No photos found in these search results. If photos you expect are missing, a household owner or admin can rebuild the search index.';
        expect('$photosSearchEmptyTitle $photosSearchEmptyHint', statement);
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (request) async => request.url.path == _modulesPath
            ? searchModules(photosEnabled: true)
            : searchPage(0, 0);

        // The first page is empty.
        await rig.submit('zebra');
        expect(find.text(photosSearchEmptyTitle), findsOneWidget);
        expect(find.text(photosSearchEmptyHint), findsOneWidget);
        final first = [
          for (final t in tester.widgetList<Text>(find.byType(Text))) ?t.data,
        ];

        // A later empty first page for the 201st-ranked cursor reads the same.
        await rig.submit('zebra again');
        final second = [
          for (final t in tester.widgetList<Text>(find.byType(Text))) ?t.data,
        ];
        expect(
          second.where(first.contains),
          containsAll([photosSearchEmptyTitle, photosSearchEmptyHint]),
        );

        final said = find.bySemanticsLabel(RegExp('No photos found'));
        expect(said, findsWidgets);
        for (final word in [
          'total',
          'complete',
          'hidden',
          'stale',
          'trashed',
          'all results',
        ]) {
          expect(
            find.textContaining(word, findRichText: true),
            findsNothing,
            reason: 'the statement says nothing about "$word"',
          );
        }
        handle.dispose();
      },
    );

    testWidgets('photos_search_disabled_state_from_household_modules_probe', (
      tester,
    ) async {
      await open(tester);
      rig.answer = (request) async => request.url.path == _modulesPath
          ? searchModules(photosEnabled: false)
          : searchPage(0, 0);
      await rig.submit('zebra');

      expect(find.text('Photos is turned off'), findsOneWidget);
      expect(find.text(photosSearchEmptyTitle), findsNothing);
      expect(find.text('Retry'), findsNothing);
      expect(rig.seen.map((r) => r.url.path), contains(_modulesPath));
    });

    testWidgets(
      'photos_search_results_never_claim_completeness_or_a_total_including_a_page_that_may_miss_a_201st',
      (tester) async {
        await open(tester);
        rig.answer = (_) async => searchPage(0, 5);
        await rig.submit('sunset');

        final texts = [
          for (final t in tester.widgetList<Text>(find.byType(Text))) ?t.data,
        ];
        for (final text in texts) {
          final lower = text.toLowerCase();
          for (final word in ['total', 'complete', 'all ', 'of 5', ' 5 ']) {
            expect(lower, isNot(contains(word)), reason: text);
          }
        }
        expect(
          find.bySemanticsLabel(RegExp(r'\d+ (results|photos)')),
          findsNothing,
        );
      },
    );
  });

  group('failures', () {
    testWidgets('photos_search_forbidden_state_does_not_retry', (tester) async {
      await open(tester);
      rig.answer = (_) async => searchProblem(403, 'forbidden');
      await rig.submit('sunset');

      expect(find.text('Synthetic forbidden'), findsOneWidget);
      expectAnnounced(tester, 'Synthetic forbidden');
      expect(find.text('Retry'), findsNothing);
      expect(find.bySubtype<ButtonStyleButton>(), findsNothing);
      expect(rig.searches, hasLength(1));

      // `household-required` is refused the same way.
      rig.answer = (_) async => searchProblem(403, 'household-required');
      await rig.submit('sunset');
      expect(find.text('Retry'), findsNothing);
    });

    testWidgets(
      'photos_search_503_and_transport_retry_only_the_failed_request',
      (tester) async {
        await open(tester);
        var calls = 0;
        rig.answer = (_) async {
          calls++;
          if (calls == 1) return searchProblem(503, 'unavailable');
          if (calls == 2) throw http.ClientException('offline');
          return searchPage(0, 3);
        };

        await rig.submit('sunset');
        expect(find.text('Synthetic unavailable'), findsOneWidget);
        expectAnnounced(tester, 'Synthetic unavailable');
        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(
          find.text('Search is unavailable'),
          findsOneWidget,
          reason: 'transport',
        );
        expect(rig.searches, hasLength(2));
        expect(
          rig.searches.map((r) => r.url.queryParameters['query']),
          everyElement('sunset'),
        );

        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(find.byType(StubeMediaTile), findsNWidgets(3));
        expect(rig.searches, hasLength(3));
      },
    );

    testWidgets('photos_search_429_waits_only_for_its_own_request', (
      tester,
    ) async {
      await open(tester);
      rig.answer = (_) async =>
          searchProblem(429, 'rate-limited', headers: {'retry-after': '30'});
      await rig.submit('sunset');

      expect(find.text('Retry in 30 s'), findsOneWidget);
      final retry = tester.widget<FilledButton>(find.byType(FilledButton));
      expect(retry.onPressed, isNull, reason: 'its own wait holds its Retry');

      // A different query is not held by the first one's wait.
      rig.answer = (_) async => searchPage(0, 2);
      await rig.submit('beach');
      expect(rig.searches.last.url.queryParameters['query'], 'beach');
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      expect(find.textContaining('Retry in'), findsNothing);
    });

    testWidgets(
      'photos_search_retries_only_failed_request_and_honors_retry_after',
      (tester) async {
        await open(tester);
        var calls = 0;
        rig.answer = (_) async {
          calls++;
          return calls == 1
              ? searchProblem(
                  429,
                  'rate-limited',
                  headers: {'retry-after': '2'},
                )
              : searchPage(0, 3);
        };
        await rig.submit('sunset');
        expect(find.text('Retry in 2 s'), findsOneWidget);

        await tester.tap(find.byType(FilledButton), warnIfMissed: false);
        await rig.settle();
        expect(rig.searches, hasLength(1), reason: 'not before Retry-After');

        clock = clock.add(const Duration(seconds: 4));
        await tester.pump(const Duration(seconds: 2));
        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(rig.searches, hasLength(2));
        expect(find.byType(StubeMediaTile), findsNWidgets(3));
      },
    );

    testWidgets(
      'a_retry_after_that_is_negative_huge_or_overflowing_is_clamped',
      (tester) async {
        await open(tester);
        for (final asked in [
          '-5',
          '0',
          '99999999999999',
          '9223372036854775807',
        ]) {
          rig.answer = (_) async => searchProblem(
            429,
            'rate-limited',
            headers: {'retry-after': asked},
          );
          await rig.submit('q $asked');

          final label = find.textContaining('Retry in');
          if (label.evaluate().isNotEmpty) {
            final seconds = int.parse(
              RegExp(r'\d+')
                  .firstMatch(tester.widget<Text>(label).data!)!
                  .group(0)!,
            );
            expect(
              seconds,
              lessThanOrEqualTo(photosSearchRetryAfterCap.inSeconds),
            );
          }
          await tester.pump(photosSearchRetryAfterCap);
        }
      },
    );

    testWidgets(
      'photos_search_page_failure_keeps_loaded_pages_and_retries_only_that_page',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        var secondPage = 0;
        rig.answer = (request) async {
          if (request.url.queryParameters['cursor'] == null) {
            return searchPage(0, 90, next: 'sealed-1');
          }
          secondPage++;
          return secondPage == 1
              ? searchProblem(503, 'unavailable')
              : searchPage(90, 95);
        };
        await rig.submit('sunset');
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await rig.settle();

        expect(rig.searches, hasLength(2));
        expect(
          find.byType(StubeMediaGrid),
          findsOneWidget,
          reason: 'loaded pages stay',
        );
        expect(find.text('Retry'), findsOneWidget);

        await tester.tap(find.text('Retry'));
        await rig.settle();
        final cursors = rig.searches.map(
          (r) => r.url.queryParameters['cursor'],
        );
        expect(cursors, [
          null,
          'sealed-1',
          'sealed-1',
        ], reason: 'only that page again');
        expect(find.text('Retry'), findsNothing);
      },
    );

    testWidgets(
      'photos_search_invalid_cursor_keeps_results_and_offers_new_search',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : searchProblem(400, 'search:invalid-cursor');
        await rig.submit('sunset');
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await rig.settle();

        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(find.text('Start a new search'), findsOneWidget);
        expect(find.text('Retry'), findsNothing);
        final asked = rig.searches.length;
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -9000));
        await rig.settle();
        expect(
          rig.searches,
          hasLength(asked),
          reason: 'the cursor is never resent',
        );

        await tester.tap(find.text('Start a new search'));
        await tester.pump();
        expect(
          tester
              .widget<EditableText>(find.byType(EditableText))
              .focusNode
              .hasFocus,
          isTrue,
        );
      },
    );

    testWidgets(
      'a_401_shows_the_scoped_reauthentication_action_and_does_not_sign_out',
      (tester) async {
        await open(tester);
        rig.answer = (_) async => searchProblem(401, 'unauthenticated');
        await rig.submit('sunset', until: find.text('Sign in again to search'));

        expect(find.text('Sign in again to search'), findsOneWidget);
        await tester.tap(find.text('Sign in again'));
        expect(rig.reauthentications, 1);
        expect(find.text('Retry'), findsNothing);
      },
    );

    testWidgets('a_refused_next_page_keeps_the_results_and_try_again_works', (
      tester,
    ) async {
      await open(tester);
      var refusing = true;
      var firstPages = 0;
      rig.answer = (request) async {
        final first = request.url.queryParameters['cursor'] == null;
        if (first && firstPages++ == 0) return searchPage(0, 3, next: 'next');
        return refusing
            ? searchProblem(401, 'unauthenticated')
            : searchPage(3, 5);
      };
      await rig.submit('sunset', until: find.text('Sign in again to search'));
      expect(find.byType(StubeMediaTile), findsWidgets);

      // Still refused: what was found stays.
      final asked = rig.searches.length;
      await tester.tap(find.text('Try again'));
      await rig.until(() => rig.searches.length > asked, 'another first page');
      await rig.settle();
      expect(find.byType(StubeMediaTile), findsWidgets);

      refusing = false;
      await tester.tap(find.text('Try again'));
      await rig.settle(
        until: find.byWidgetPredicate((widget) => widget is StubeMediaGrid),
      );
      await rig.until(
        () => find.text('Sign in again to search').evaluate().isEmpty,
        'the notice to go',
      );
      expect(find.byType(StubeMediaTile), findsWidgets);
    });

    testWidgets('try_again_after_a_refused_typed_search_asks_what_was_typed', (
      tester,
    ) async {
      await open(tester);
      var refusing = false;
      rig.answer = (_) async =>
          refusing ? searchProblem(401, 'unauthenticated') : searchPage(0, 3);
      await rig.submit('sunset');

      refusing = true;
      await tester.enterText(find.byType(TextField), 'beach');
      await tester.pump(PhotosSearchController.typingPause);
      await rig.settle(until: find.text('Sign in again to search'));

      refusing = false;
      final asked = rig.searches.length;
      await tester.tap(find.text('Try again'));
      await rig.until(() => rig.searches.length > asked, 'another first page');
      await rig.settle();

      expect(
        rig.searches.elementAt(asked).url.queryParameters['query'],
        'beach',
      );
    });

    testWidgets('a_probe_failure_retries_only_the_probe_and_keeps_the_search', (
      tester,
    ) async {
      await open(tester);
      var probes = 0;
      rig.answer = (request) async {
        if (request.url.path == _modulesPath) {
          probes++;
          return probes == 1
              ? searchProblem(503, 'unavailable')
              : searchModules(photosEnabled: true);
        }
        return searchPage(0, 0);
      };
      await rig.submit('zebra');
      expect(find.text('Synthetic unavailable'), findsOneWidget);

      await tester.tap(find.text('Retry'));
      await rig.settle();
      expect(
        rig.searches,
        hasLength(1),
        reason: 'the successful search is not resent',
      );
      expect(probes, 2);
      expect(find.text(photosSearchEmptyTitle), findsOneWidget);
    });

    testWidgets(
      'a_probe_denial_shows_denied_and_a_probe_401_shows_reauthentication',
      (tester) async {
        await open(tester);
        rig.answer = (request) async => request.url.path == _modulesPath
            ? searchProblem(403, 'forbidden')
            : searchPage(0, 0);
        await rig.submit('zebra');
        expect(find.text('Synthetic forbidden'), findsOneWidget);
        expect(find.text('Retry'), findsNothing);

        rig.answer = (request) async => request.url.path == _modulesPath
            ? searchProblem(401, 'unauthenticated')
            : searchPage(0, 0);
        await rig.submit(
          'zebra two',
          until: find.text('Sign in again to search'),
        );
        expect(find.text('Sign in again to search'), findsOneWidget);
      },
    );
  });

  group('tiles', () {
    testWidgets('photos_search_tile_429_holds_only_that_tile', (tester) async {
      await open(tester);
      rig.thumbnail = (request) async =>
          request.url.path.contains(searchAssetUuid(1))
          ? searchProblem(429, 'rate-limited', headers: {'retry-after': '60'})
          : http.Response.bytes(searchPng, 200);
      await rig.submit('sunset');

      expect(thumbsOf(1), hasLength(1));
      expect(tester.widget<StubeMediaTile>(tile(1)).item.failed, isTrue);
      expect(tester.widget<StubeMediaTile>(tile(0)).item.failed, isFalse);

      await tester.tap(tile(1));
      await rig.settle();
      expect(thumbsOf(1), hasLength(1), reason: 'held until its Retry-After');
      expect(thumbsOf(0), hasLength(1));
      expect(thumbsOf(2), hasLength(1));

      clock = clock.add(const Duration(seconds: 61));
      await tester.tap(tile(1));
      await rig.settle();
      expect(thumbsOf(1), hasLength(2), reason: 'then that tile asks again');
      expect(thumbsOf(0), hasLength(1));
    });

    testWidgets(
      'photos_search_tile_retry_after_beyond_ten_minutes_is_held_only_ten',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(
                429,
                'rate-limited',
                headers: {'retry-after': '86400'},
              )
            : http.Response.bytes(searchPng, 200);
        await rig.submit('sunset');
        expect(thumbsOf(1), hasLength(1));

        clock = clock.add(
          photosSearchRetryAfterCap - const Duration(seconds: 1),
        );
        await tester.tap(tile(1));
        await rig.settle();
        expect(thumbsOf(1), hasLength(1), reason: 'still inside the held time');

        clock = clock.add(const Duration(seconds: 2));
        await tester.tap(tile(1));
        await rig.settle();
        expect(
          thumbsOf(1),
          hasLength(2),
          reason: 'a day is read as ten minutes',
        );
      },
    );

    testWidgets('photos_search_tile_503_and_transport_retry_only_that_tile', (
      tester,
    ) async {
      await open(tester);
      rig.thumbnail = (request) async {
        if (request.url.path.contains(searchAssetUuid(1))) {
          return searchProblem(503, 'unavailable');
        }
        if (request.url.path.contains(searchAssetUuid(2))) {
          throw http.ClientException('offline');
        }
        return http.Response.bytes(searchPng, 200);
      };
      await rig.submit('sunset');
      expect(tester.widget<StubeMediaTile>(tile(1)).item.failed, isTrue);
      expect(tester.widget<StubeMediaTile>(tile(2)).item.failed, isTrue);

      await tester.tap(tile(2));
      await rig.settle();
      expect(thumbsOf(2), hasLength(2));
      expect(thumbsOf(1), hasLength(1));
      expect(thumbsOf(0), hasLength(1));
    });

    testWidgets('photos_search_tile_untyped_403_and_404_retry_only_that_tile', (
      tester,
    ) async {
      await open(tester);
      rig.thumbnail = (request) async {
        if (request.url.path.contains(searchAssetUuid(1))) {
          return http.Response('', 403);
        }
        if (request.url.path.contains(searchAssetUuid(2))) {
          return http.Response('', 404);
        }
        return http.Response.bytes(searchPng, 200);
      };
      await rig.submit('sunset');

      for (final n in [1, 2]) {
        expect(
          find.byWidgetPredicate(
            (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
          ),
          findsOneWidget,
          reason: 'an untyped refusal never removes the tile',
        );
        expect(tester.widget<StubeMediaTile>(tile(n)).item.failed, isTrue);
      }
      await tester.tap(tile(1));
      await rig.settle();
      expect(thumbsOf(1), hasLength(2));
      expect(thumbsOf(2), hasLength(1));
      expect(thumbsOf(0), hasLength(1));
    });

    testWidgets('photos_search_image_mime_tile_is_interactive', (tester) async {
      final handle = tester.ensureSemantics();
      await open(tester);
      await rig.submit('sunset');

      final node = tester.getSemantics(tile(0));
      expect(node.flagsCollection.isButton, isTrue);
      expect(node.label, 'Photo 0');
      handle.dispose();
    });

    testWidgets(
      'photos_search_missing_or_unknown_mime_tile_is_non_interactive_unsupported',
      (tester) async {
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (_) async => searchJson({
          'facets': <Object?>[],
          'facets_exact': true,
          'items': [
            searchItem(0, mime: 'application/pdf'),
            searchItem(1, mime: null),
            searchItem(2, mime: 'application/octet-stream'),
            searchItem(3),
            searchItem(4, mime: 'video/mp4'),
          ],
        });
        await rig.submit('sunset');

        for (final n in [0, 1, 2]) {
          final node = tester.getSemantics(tile(n));
          expect(node.flagsCollection.isButton, isFalse, reason: 'photo $n');
        }
        for (final n in [3, 4]) {
          final node = tester.getSemantics(tile(n));
          expect(node.flagsCollection.isButton, isTrue, reason: 'photo $n');
        }
        handle.dispose();
      },
    );

    testWidgets(
      'photos_search_tile_and_state_semantics_are_named_and_announced',
      (tester) async {
        final handle = tester.ensureSemantics();
        await open(tester);
        rig.answer = (_) async => searchProblem(503, 'unavailable');
        await rig.submit('sunset');
        final announced = tester.getSemantics(
          find.text('Synthetic unavailable'),
        );
        expect(
          _isLiveRegion(tester, find.text('Synthetic unavailable')),
          isTrue,
        );
        expect(announced.label, contains('Synthetic unavailable'));

        rig.answer = (_) async => searchPage(0, 2);
        await rig.submit('beach');
        expect(tester.getSemantics(tile(0)).label, 'Photo 0');
        expect(find.bySemanticsLabel('Searching'), findsNothing);
        handle.dispose();
      },
    );
  });

  group('availability', () {
    DiscoverySnapshot failed() => DiscoverySnapshot(
      identity: rig.identity,
      generation: 2,
      status: DiscoveryStatus.failed,
      failure: DiscoveryFailureReason.unreachable,
    );

    DiscoverySnapshot pending() => DiscoverySnapshot(
      identity: rig.identity,
      generation: 2,
      status: DiscoveryStatus.pending,
    );

    bool fieldEnabled(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField)).enabled ?? true;

    testWidgets(
      'photos_search_submit_while_refresh_pending_is_disabled_and_sends_nothing',
      (tester) async {
        await open(tester);
        rig.publish(pending());
        await tester.pump();

        expect(find.text('Checking search'), findsOneWidget);
        expect(fieldEnabled(tester), isFalse);
        expect(find.text('Retry'), findsNothing);
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.settle();
        expect(rig.seen, isEmpty);
      },
    );

    testWidgets(
      'photos_search_submit_after_refresh_failure_shows_cannot_confirm_and_sends_nothing',
      (tester) async {
        await open(tester);
        rig.publish(failed());
        await tester.pump();

        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.text('Retry'), findsOneWidget);
        expect(fieldEnabled(tester), isFalse);
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.settle();
        expect(rig.seen, isEmpty);
      },
    );

    testWidgets(
      'photos_search_launch_and_retry_send_nothing_until_a_successful_refresh',
      (tester) async {
        await open(tester, pump: false);
        rig.publish(pending());
        await rig.pump(now: () => clock);
        expect(fieldEnabled(tester), isFalse);

        rig.publish(failed());
        await tester.pump();
        await tester.tap(find.text('Retry'));
        await tester.pump();
        expect(
          rig.retries,
          1,
          reason: 'Retry asks the coordinator, nothing else',
        );
        expect(rig.seen, isEmpty);
        expect(fieldEnabled(tester), isFalse);

        rig.publish(rig.snapshot);
        rig.publish(searchConfirmed(rig.identity));
        await tester.pump();
        expect(fieldEnabled(tester), isTrue);
        await rig.settle();
        expect(
          rig.seen,
          isEmpty,
          reason: 'confirming starts no search by itself',
        );
      },
    );

    testWidgets(
      'photos_search_pending_submit_is_never_queued_or_sent_after_confirmation',
      (tester) async {
        await open(tester);
        await tester.enterText(find.byType(TextField), 'sunset');
        rig.publish(pending());
        await tester.pump();
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.settle();
        expect(rig.seen, isEmpty);

        rig.publish(searchConfirmed(rig.identity));
        await rig.settle();
        expect(
          rig.seen,
          isEmpty,
          reason: 'a submit made while pending is dropped',
        );
      },
    );

    testWidgets(
      'photos_search_submit_after_a_successful_listed_refresh_sends_one_request',
      (tester) async {
        await open(tester);
        rig.publish(failed());
        await tester.pump();
        rig.publish(searchConfirmed(rig.identity));
        await tester.pump();

        await rig.submit('sunset');
        expect(rig.searches, hasLength(1));
      },
    );

    testWidgets(
      'photos_search_refresh_success_for_a_changed_identity_sends_nothing',
      (tester) async {
        await open(tester);
        final other = DiscoveryIdentity(
          origin: rig.identity.origin,
          accountKey: 'someone-else',
        );
        rig.publish(searchConfirmed(other));
        await tester.pump();

        expect(fieldEnabled(tester), isFalse);
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await rig.settle();
        expect(rig.seen, isEmpty);
      },
    );

    testWidgets(
      'a_success_that_does_not_list_the_photos_source_says_so_without_retry',
      (tester) async {
        await open(tester);
        rig.publish(
          searchConfirmed(rig.identity, sources: const ['files/file']),
        );
        await tester.pump();

        expect(
          find.text("Search isn't available on this server right now"),
          findsOneWidget,
        );
        expect(find.text('Retry'), findsNothing);
        expect(fieldEnabled(tester), isFalse);
      },
    );

    testWidgets('photos_search_makes_no_request_for_guest_or_link_session', (
      tester,
    ) async {
      await open(tester, pump: false);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosSearchScreen(
            accountKey: 'guest',
            session: null,
            createVideoClient: ({required session, required isCurrent}) =>
                throw StateError('no video without a session'),
            identity: rig.identity,
            snapshot: () => rig.snapshot,
            snapshots: rig.snapshots.stream,
            createClient: (generation) => PhotosSearchClient(
              session: null,
              httpClient: rig.client,
              isCurrent: () => true,
              searchGeneration: generation,
              snapshot: () => rig.snapshot,
            ),
            onRetryAvailability: () async {},
            onReauthenticate: () {},
          ),
        ),
      );
      await rig.submit('sunset');

      expect(rig.seen, isEmpty);
      expect(find.text('Search your photos'), findsOneWidget);
    });
  });

  group('against the real registry', () {
    late Phone phone;
    late SearchApp app;

    setUp(() async => phone = await Phone.create());
    tearDown(() => phone.dispose());

    for (final modifier in [
      LogicalKeyboardKey.controlLeft,
      LogicalKeyboardKey.metaLeft,
    ]) {
      testWidgets('photos_library_find_${modifier.keyLabel}', (tester) async {
        app = SearchApp(tester, phone);
        await app.open();
        await settle(tester, done: () => searchTab().evaluate().isNotEmpty);
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
        await tester.sendKeyUpEvent(modifier);
        await tester.pumpAndSettle();
        final field = tester.widget<EditableText>(find.byType(EditableText));
        expect(field.focusNode.hasFocus, isTrue);
        expect(field.controller.text, isEmpty);
        expect(app.searches, isEmpty);
        await tester.pageBack();
        await tester.pumpAndSettle();
        expect(searchTab(), findsOneWidget);
      });
    }

    Future<void> openSearchThenLoseConfirmation(WidgetTester tester) async {
      app = SearchApp(tester, phone);
      await app.open();
      await tester.tap(searchTab());
      await tester.pumpAndSettle();
      expect(find.text('Search your photos'), findsOneWidget);

      app.nextDiscovery.add(() async => http.Response('', 500));
      await app.foreground();
      expect(
        find.text("Can't check whether search is available"),
        findsOneWidget,
      );
      expect(find.text('Retry'), findsOneWidget);
    }

    testWidgets(
      'photos_search_manual_retry_after_cannot_confirm_confirms_the_cycle_and_requires_a_user_submit',
      (tester) async {
        await openSearchThenLoseConfirmation(tester);
        final asks = app.discoveryRequests;

        await tester.tap(find.text('Retry'));
        await elapse(tester);

        expect(
          app.discoveryRequests,
          asks + 1,
          reason: 'Retry fetched discovery',
        );
        expect(
          app.root.discoveryView!.snapshot.status,
          DiscoveryStatus.succeeded,
        );
        expect(find.text('Search your photos'), findsOneWidget);
        expect(app.searches, isEmpty, reason: 'confirming starts no search');
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isTrue,
        );

        await tester.enterText(find.byType(TextField), 'sunset');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await elapse(tester);
        expect(app.searches, hasLength(1));
      },
    );

    testWidgets(
      'photos_search_manual_retry_failure_stays_cannot_confirm_and_sends_nothing',
      (tester) async {
        await openSearchThenLoseConfirmation(tester);
        final asks = app.discoveryRequests;

        app.nextDiscovery.add(() async => http.Response('', 500));
        await tester.tap(find.text('Retry'));
        await elapse(tester);

        expect(app.discoveryRequests, asks + 1);
        expect(app.root.discoveryView!.snapshot.status, DiscoveryStatus.failed);
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isFalse,
        );
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await elapse(tester);
        expect(app.searches, isEmpty);
      },
    );
  });
}

bool _isLiveRegion(WidgetTester tester, Finder finder) {
  SemanticsNode? current = tester.getSemantics(finder);
  while (current != null) {
    if (current.flagsCollection.isLiveRegion) return true;
    current = current.parent;
  }
  return false;
}

// A return to the foreground with Search open (photos-online-search group 7, task 7.3): the screen
// drops what it shows when the return begins, whatever discovery does next, and runs the retained
// query once, from page one, only from its own confirmed round, a round reused from the
// coalescing window included.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/photos_search_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/search_rig.dart';
import 'support/search_session.dart';

void main() {
  late SignedInSearch app;
  late SearchNet net;
  const soon = Duration(milliseconds: 100);

  setUp(() async {
    app = await SignedInSearch.create();
    net = app.net;
  });
  tearDown(() => app.dispose());

  /// Answers the first search with photos 0 to 2 and the next ones with photos 10 and 11, the next
  /// only once [release] completes.
  Completer<void> secondAnswerHeld() {
    final release = Completer<void>();
    var asked = 0;
    net.searchAnswer = (request) async {
      asked++;
      if (asked == 1) return searchPage(0, 3);
      await release.future;
      return searchPage(10, 12);
    };
    return release;
  }

  Finder photos(Iterable<int> numbers) => find.byWidgetPredicate(
    (w) =>
        w is StubeMediaTile &&
        numbers.any((n) => w.item.id == searchAssetUuid(n)),
  );
  Finder oldPhotos() => photos([0, 1, 2]);
  Finder newPhotos() => photos([10, 11]);

  Future<void> openWithResults(WidgetTester tester) async {
    await app.open(tester);
    await app.openSearch(tester);
    await app.search(tester, 'sunset');
    expect(net.searches, hasLength(1));
    expect(find.byType(StubeMediaGrid), findsOneWidget);
  }

  group('a round reused from the coalescing window', () {
    testWidgets(
      'photos_search_foreground_return_reusing_a_round_clears_results_images_and_semantics_at_once_and_reruns_once_from_page_one',
      (tester) async {
        final semantics = tester.ensureSemantics();
        final release = secondAnswerHeld();
        await openWithResults(tester);
        expect(
          find.bySemanticsLabel(RegExp('Photo 0')),
          findsOneWidget,
          reason: 'the precondition: results are on screen and in semantics',
        );
        final statuses = <DiscoveryStatus>[];
        final view = app.state(tester).discoveryView!;
        final listening = view.snapshots.listen((s) => statuses.add(s.status));
        addTearDown(listening.cancel);
        final asks = app.discoveryAsks;

        await app.foreground(tester, after: soon);

        expect(app.discoveryAsks, asks, reason: 'the round was reused');
        expect(
          statuses,
          isNot(contains(DiscoveryStatus.pending)),
          reason: 'no pending snapshot',
        );
        expect(oldPhotos(), findsNothing, reason: 'the old results are gone');
        expect(find.bySemanticsLabel(RegExp('Photo [0-2]')), findsNothing);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(app.fieldText(tester), 'sunset', reason: 'the query stays');
        expect(net.searches, hasLength(2), reason: 'one rerun');
        expect(net.searches.last.url.queryParameters['query'], 'sunset');
        expect(net.searches.last.url.queryParameters['cursor'], isNull);

        release.complete();
        await app.frames(tester);
        expect(newPhotos(), findsNWidgets(2));
        expect(oldPhotos(), findsNothing);
        expect(net.searches, hasLength(2), reason: 'once');
        semantics.dispose();
      },
    );

    testWidgets(
      'photos_search_foreground_return_reusing_a_failed_round_never_reruns_and_never_shows_no_matches',
      (tester) async {
        await openWithResults(tester);
        net.discoveryStatus = 500;
        await app.foreground(tester);
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        final asks = app.discoveryAsks;

        await app.foreground(tester, after: soon);

        expect(app.discoveryAsks, asks, reason: 'the failure was reused');
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.text('Retry'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(
          find.text(photosSearchEmptyTitle),
          findsNothing,
          reason: 'never no matches',
        );
        expect(net.searches, hasLength(1), reason: 'nothing is rerun');
      },
    );

    testWidgets(
      'photos_search_foreground_return_reusing_a_round_without_support_never_reruns_and_shows_the_disabled_reason',
      (tester) async {
        await openWithResults(tester);
        net.nextDiscovery.add(
          () async => searchJson({
            'name': 'Home',
            'version': '0.1.0',
            'modules': const <Object?>[],
            'links': {
              'openid-configuration': '$home/.well-known/openid-configuration',
            },
            'search': {'source_types': <Object?>[]},
          }),
        );
        await app.foreground(tester);
        expect(
          find.text("Search isn't available on this server right now"),
          findsWidgets,
        );
        final asks = app.discoveryAsks;

        await app.foreground(tester, after: soon);

        expect(app.discoveryAsks, asks);
        expect(
          find.text("Search isn't available on this server right now"),
          findsWidgets,
        );
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.text(photosSearchEmptyTitle), findsNothing);
        expect(net.searches, hasLength(1));
      },
    );
  });

  group('a stale round', () {
    testWidgets(
      'photos_search_a_foreground_round_superseded_by_a_newer_return_does_not_rerun_and_the_newer_one_reruns_once',
      (tester) async {
        final release = secondAnswerHeld();
        await openWithResults(tester);
        final first = Completer<void>();
        final second = Completer<void>();
        net.discoveryHold = first;
        await app.foreground(tester);
        net.discoveryHold = second;
        await app.foreground(tester);
        expect(find.text('Checking search'), findsOneWidget);

        // The older round answers first, with a success: it is superseded and applies nothing.
        first.complete();
        await elapse(tester);
        await app.frames(tester);
        expect(
          net.searches,
          hasLength(1),
          reason: 'the older return reruns nothing',
        );
        expect(find.byType(StubeMediaGrid), findsNothing);

        net.discoveryHold = null;
        second.complete();
        await elapse(tester);
        await app.frames(tester);
        expect(
          net.searches,
          hasLength(2),
          reason: 'the latest return reruns once',
        );
        release.complete();
        await app.frames(tester);
        expect(newPhotos(), findsNWidgets(2));
        expect(net.searches, hasLength(2));
      },
    );

    testWidgets(
      'photos_search_a_foreground_round_that_ends_with_the_account_signed_out_does_not_rerun',
      (tester) async {
        secondAnswerHeld();
        await openWithResults(tester);
        final hold = Completer<void>();
        net.discoveryHold = hold;
        await app.foreground(tester);
        expect(find.text('Checking search'), findsOneWidget);

        await app.signOut(tester);
        net.discoveryHold = null;
        hold.complete();
        await elapse(tester);
        await app.frames(tester);

        expect(
          net.searches,
          hasLength(1),
          reason: 'nothing is rerun for a signed-out account',
        );
        expect(find.byType(PhotosSearchScreen), findsNothing);
      },
    );
  });

  group('a round that is joined', () {
    testWidgets(
      'photos_search_foreground_joined_round_reruns_once_when_it_completes_and_confirms',
      (tester) async {
        final release = secondAnswerHeld();
        await openWithResults(tester);
        final hold = Completer<void>();
        net.discoveryHold = hold;
        await app.foreground(tester);
        final asks = app.discoveryAsks;
        expect(find.text('Checking search'), findsOneWidget);

        await app.foreground(tester, after: const Duration(milliseconds: 300));
        expect(
          app.discoveryAsks,
          asks,
          reason: 'the second return joins: one request',
        );
        expect(
          net.searches,
          hasLength(1),
          reason: 'nothing is sent while it is pending',
        );

        net.discoveryHold = null;
        hold.complete();
        await elapse(tester);
        await app.frames(tester);

        expect(
          net.searches,
          hasLength(2),
          reason: 'one rerun, not one per return',
        );
        expect(net.searches.last.url.queryParameters['cursor'], isNull);
        release.complete();
        await app.frames(tester);
        expect(newPhotos(), findsNWidgets(2));
        expect(net.searches, hasLength(2));
      },
    );

    for (final outcome in ['confirmed', 'failed']) {
      testWidgets(
        'photos_search_foreground_under_a_retry_after_hold_joins_an_in_flight_round_and_reruns_only_if_it_confirms_$outcome',
        (tester) async {
          final release = secondAnswerHeld();
          await openWithResults(tester);
          // F1 learns of a Retry-After after F2 superseded it: dropped, but the origin is held
          // while F2 is still in flight.
          final late = Completer<http.Response>();
          net.nextDiscovery.add(() => late.future);
          await app.foreground(tester);
          final second = Completer<void>();
          net.discoveryHold = second;
          await app.foreground(tester);
          late.complete(
            searchProblem(429, 'rate-limited', headers: {'retry-after': '600'}),
          );
          await elapse(tester);
          net.discoveryHold = null;
          final asks = app.discoveryAsks;

          await app.foreground(tester);
          expect(
            app.discoveryAsks,
            asks,
            reason: 'under a hold it joins the round in flight',
          );
          expect(net.searches, hasLength(1));

          net.outcome(outcome);
          second.complete();
          await elapse(tester);
          await app.frames(tester);

          if (outcome == 'confirmed') {
            expect(
              net.searches,
              hasLength(2),
              reason: 'it confirmed: one rerun',
            );
            release.complete();
            await app.frames(tester);
            expect(newPhotos(), findsNWidgets(2));
          } else {
            expect(
              net.searches,
              hasLength(1),
              reason: 'it did not confirm: no rerun',
            );
            expect(
              find.text("Can't check whether search is available"),
              findsOneWidget,
            );
            expect(find.text(photosSearchEmptyTitle), findsNothing);
          }
        },
      );
    }
  });
}

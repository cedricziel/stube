// What ends a search with the session that made it (photos-online-search group 7, task 7.3):
// the Library's read signal is never written late to a replaced or disposed sink, Search is not
// offered while the Library reads again, and the search route, its query, results and requests
// do not outlive a sign-out, a session replacement or an account switch.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/photos_library_read_signal.dart';
import 'package:photos/photos_search_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';
import 'support/search_rig.dart';
import 'support/search_session.dart';

/// Builds, in its own frame, a widget that publishes the way the Library screen does while the
/// framework is building: the write is deferred to the end of the frame.
class _Publishing extends StatelessWidget {
  const _Publishing(this.during);

  final void Function() during;

  @override
  Widget build(BuildContext context) {
    during();
    return const SizedBox();
  }
}

void main() {
  group('the read signal', () {
    testWidgets(
      'photos_library_read_signal_late_write_after_disposal_is_dropped',
      (tester) async {
        final signal = PhotosLibraryReadSignal();
        final publisher = PhotosLibraryReadPublisher(
          sink: () => signal,
          mounted: () => true,
        );
        await tester.pumpWidget(
          _Publishing(() {
            publisher.publish(true);
            signal.dispose();
          }),
        );
        expect(tester.takeException(), isNull);
        expect(signal.isDisposed, isTrue);
        expect(signal.value, isFalse, reason: 'nothing was written');
      },
    );

    testWidgets(
      'photos_library_read_signal_late_write_after_replacement_reaches_neither_sink',
      (tester) async {
        final first = PhotosLibraryReadSignal();
        final second = PhotosLibraryReadSignal();
        addTearDown(first.dispose);
        addTearDown(second.dispose);
        var offered = first;
        final publisher = PhotosLibraryReadPublisher(
          sink: () => offered,
          mounted: () => true,
        );
        await tester.pumpWidget(
          _Publishing(() {
            publisher.publish(true);
            offered = second;
          }),
        );
        expect(
          first.value,
          isFalse,
          reason: 'the replaced sink is not written',
        );
        expect(second.value, isFalse, reason: 'the new one never inherits it');
      },
    );

    testWidgets(
      'photos_library_read_signal_late_write_after_unmount_is_dropped',
      (tester) async {
        final signal = PhotosLibraryReadSignal();
        addTearDown(signal.dispose);
        var mounted = true;
        final publisher = PhotosLibraryReadPublisher(
          sink: () => signal,
          mounted: () => mounted,
        );
        await tester.pumpWidget(
          _Publishing(() {
            publisher.publish(true);
            mounted = false;
          }),
        );
        expect(signal.value, isFalse);
      },
    );

    testWidgets(
      'photos_library_read_signal_writes_the_offered_sink_once_the_frame_ends',
      (tester) async {
        final signal = PhotosLibraryReadSignal();
        addTearDown(signal.dispose);
        final publisher = PhotosLibraryReadPublisher(
          sink: () => signal,
          mounted: () => true,
        );
        final seen = <bool>[];
        signal.addListener(() => seen.add(signal.value));
        await tester.pumpWidget(_Publishing(() => publisher.publish(true)));
        expect(signal.value, isTrue);
        expect(seen, [true]);

        publisher.publish(false);
        expect(
          signal.value,
          isFalse,
          reason: 'outside a frame it is immediate',
        );
        publisher.publish(false);
        expect(seen, [
          true,
          false,
        ], reason: 'an unchanged value is not a change');
      },
    );
  });

  group('on the screen', () {
    late SearchRig rig;

    Future<void> open(WidgetTester tester) async {
      rig = await SearchRig.open(tester);
      addTearDown(() => tester.runAsync(rig.dispose));
      await rig.pump(now: DateTime.now);
    }

    DiscoverySnapshot snapshotOf(
      DiscoveryStatus status, {
      int generation = 2,
      List<Object?> sources = const ['photos/asset'],
    }) {
      final succeeded = status == DiscoveryStatus.succeeded;
      return DiscoverySnapshot(
        identity: rig.identity,
        generation: generation,
        status: status,
        confirmation: succeeded
            ? DiscoveryConfirmation(rig.identity, generation)
            : null,
        capabilities: succeeded
            ? {
                'search': {'source_types': sources},
              }
            : null,
      );
    }

    String fieldText(WidgetTester tester) =>
        tester.widget<EditableText>(find.byType(EditableText)).controller.text;

    testWidgets(
      'photos_search_access_loss_clears_results_but_keeps_the_submitted_text',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(rig.searches, hasLength(1));

        rig.publish(snapshotOf(DiscoveryStatus.succeeded, sources: const []));
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.textContaining('Photo '), findsNothing);
        expect(fieldText(tester), 'sunset');

        rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
        await rig.settle();
        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'what the loss dropped does not come back by itself',
        );
        expect(fieldText(tester), 'sunset');
        expect(rig.searches, hasLength(1), reason: 'nothing is re-asked');
      },
    );

    testWidgets(
      'photos_search_a_pending_round_clears_results_and_shows_checking_and_sends_nothing',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.text('Checking search'), findsOneWidget);
        expect(fieldText(tester), 'sunset');
        expect(rig.searches, hasLength(1));
      },
    );

    testWidgets(
      'photos_search_a_confirming_foreground_reruns_the_retained_query_once_from_page_one',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : searchPage(90, 95);
        await rig.submit('sunset');
        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await rig.settle();
        expect(rig.searches, hasLength(2));

        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsNothing);
        rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
        await rig.settle();
        expect(
          rig.searches,
          hasLength(2),
          reason: 'a snapshot alone asks nothing',
        );

        rig.foreground.add(null);
        await rig.settle();
        expect(rig.searches, hasLength(3));
        expect(
          rig.searches.last.url.queryParameters['cursor'],
          isNull,
          reason: 'from the first page',
        );
        expect(rig.searches.last.url.queryParameters['query'], 'sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        rig.foreground.add(null);
        await rig.settle();
        expect(
          rig.searches,
          hasLength(3),
          reason: 'once: nothing is retained now',
        );
      },
    );

    testWidgets(
      'photos_search_a_foreground_that_does_not_confirm_reruns_nothing',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await rig.settle();
        rig.publish(snapshotOf(DiscoveryStatus.failed));
        await rig.settle();

        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(rig.searches, hasLength(1));
        expect(fieldText(tester), 'sunset');
      },
    );

    testWidgets(
      'photos_search_a_foreground_without_a_retained_query_asks_nothing',
      (tester) async {
        await open(tester);
        rig.foreground.add(null);
        await rig.settle();
        expect(rig.searches, isEmpty);
      },
    );

    testWidgets(
      'photos_search_a_held_submit_sends_nothing_and_leaves_a_different_request_in_flight_running',
      (tester) async {
        await open(tester);
        final moonGate = Completer<void>();
        rig.answer = (request) async {
          switch (request.url.queryParameters['query']) {
            case 'sunset':
              return searchProblem(
                429,
                'rate-limited',
                headers: {'retry-after': '60'},
              );
            default:
              await moonGate.future;
              return searchPage(0, 3);
          }
        };
        await rig.submit('sunset');
        expect(rig.searches, hasLength(1));

        await tester.enterText(find.byType(TextField), 'moon');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await tester.pump();
        expect(rig.searches, hasLength(2));
        expect(find.text('Searching'), findsOneWidget);

        // sunset is still inside its Retry-After: nothing is sent, and moon is not replaced.
        await rig.submit('sunset');
        expect(
          rig.searches,
          hasLength(2),
          reason: 'a held submit sends nothing',
        );
        expect(
          find.text('Searching'),
          findsOneWidget,
          reason: 'moon still runs',
        );

        moonGate.complete();
        await rig.settle();
        expect(find.byType(StubeMediaTile), findsNWidgets(3));
        expect(rig.searches, hasLength(2), reason: 'moon was never cancelled');
      },
    );

    testWidgets(
      'photos_search_new_query_discards_earlier_results_and_replaces_one_in_flight',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        final firstGate = Completer<void>();
        rig.answer = (request) async {
          if (request.url.queryParameters['query'] == 'sunset') {
            await firstGate.future;
            return searchPage(0, 3);
          }
          return searchPage(10, 12);
        };
        await tester.enterText(find.byType(TextField), 'sunset');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await tester.pump();
        expect(find.text('Searching'), findsOneWidget);

        await rig.submit('beach');
        expect(fieldText(tester), 'beach', reason: 'the new text is kept');
        expect(rig.searches, hasLength(2), reason: 'replaced, not queued');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        firstGate.complete();
        await rig.settle();
        expect(
          find.byType(StubeMediaTile),
          findsNWidgets(2),
          reason: 'only the new query\'s two photos are shown',
        );
        expect(rig.searches, hasLength(2));
      },
    );

    testWidgets(
      'photos_search_unauthenticated_on_a_later_page_clears_every_result',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        rig.answer = (request) async =>
            request.url.queryParameters['cursor'] == null
            ? searchPage(0, 90, next: 'sealed-1')
            : searchProblem(401, 'unauthenticated');
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
        await rig.settle(until: find.text('Sign in again to search'));
        expect(find.text('Sign in again to search'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(
          rig.reauthentications,
          0,
          reason: 'the account is not signed out',
        );
      },
    );
  });

  group('in the signed-in app', () {
    late SignedInSearch app;
    late FakeBrowser browser;
    late SearchNet net;

    setUp(() async {
      app = await SignedInSearch.create();
      browser = app.browser;
      net = app.net;
    });
    tearDown(() => app.dispose());

    Future<void> frames(WidgetTester tester) => app.frames(tester);
    bool shows(String who) => app.shows(who);
    Future<AppRootState> open(WidgetTester tester, {bool bea = false}) =>
        app.open(tester, bea: bea);
    Future<void> openSearch(WidgetTester tester) => app.openSearch(tester);
    Future<void> search(WidgetTester tester, String text) =>
        app.search(tester, text);
    Future<void> showAlbumsAndLibrary(WidgetTester tester) =>
        app.showAlbumsAndLibrary(tester);
    Future<void> accountSheetUnderSearch(WidgetTester tester) =>
        app.accountSheetUnderSearch(tester);
    Future<void> signOut(WidgetTester tester) => app.signOut(tester);
    Future<void> foreground(WidgetTester tester) => app.foreground(tester);
    String fieldText(WidgetTester tester) => app.fieldText(tester);

    testWidgets(
      'photos_search_action_is_hidden_during_a_library_refresh_and_offered_again_on_success',
      (tester) async {
        await open(tester);
        expect(find.byTooltip('Search'), findsOneWidget);

        net.bucketHolds[home] = Completer<void>();
        await showAlbumsAndLibrary(tester);
        expect(
          find.byTooltip('Search'),
          findsNothing,
          reason: 'the Library is reading again',
        );

        net.bucketHolds[home]!.complete();
        await frames(tester);
        expect(find.byTooltip('Search'), findsOneWidget);
      },
    );

    testWidgets(
      'photos_search_action_is_not_offered_again_when_the_library_refresh_fails',
      (tester) async {
        await open(tester);
        net.bucketStatus[home] = 403;
        await showAlbumsAndLibrary(tester);
        await frames(tester);

        expect(find.byTooltip('Search'), findsNothing);
        net.bucketStatus[home] = 200;
        await showAlbumsAndLibrary(tester);
        await frames(tester);
        expect(
          find.byTooltip('Search'),
          findsOneWidget,
          reason: 'a later successful read offers it again',
        );
      },
    );

    testWidgets(
      'photos_search_foreground_in_the_app_clears_then_reruns_once_after_its_own_confirmed_result',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        await search(tester, 'sunset');
        expect(net.searches, hasLength(1));
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        net.discoveryHold = Completer<void>();
        await foreground(tester);
        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'cleared first',
        );
        expect(find.text('Checking search'), findsOneWidget);
        expect(fieldText(tester), 'sunset');
        expect(
          net.searches,
          hasLength(1),
          reason: 'nothing is sent while pending',
        );

        net.discoveryHold!.complete();
        await elapse(tester);
        await frames(tester);
        expect(net.searches, hasLength(2));
        expect(net.searches.last.url.queryParameters['query'], 'sunset');
        expect(net.searches.last.url.queryParameters['cursor'], isNull);
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(fieldText(tester), 'sunset');
      },
    );

    testWidgets(
      'photos_search_a_held_foreground_over_a_confirmed_snapshot_shows_cannot_confirm_with_the_time_and_releases',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        await search(tester, 'sunset');
        expect(net.searches, hasLength(1));
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        // F1 is superseded by F2, and learns of a Retry-After only after that: dropped, but held.
        final late = Completer<http.Response>();
        net.nextDiscovery.add(() => late.future);
        await foreground(tester);
        expect(find.text('Checking search'), findsOneWidget);
        await foreground(tester);
        late.complete(
          searchProblem(429, 'rate-limited', headers: {'retry-after': '600'}),
        );
        await elapse(tester);
        await frames(tester);
        expect(
          find.byType(StubeMediaGrid),
          findsOneWidget,
          reason: 'F2 confirmed, and its rerun brought the results back',
        );
        final discoveries = net.asked
            .where((r) => r.url.path == '/.well-known/stube')
            .length;
        final searches = net.searches.length;

        await foreground(tester);
        await frames(tester);
        expect(
          net.asked.where((r) => r.url.path == '/.well-known/stube'),
          hasLength(discoveries),
          reason: 'a held foreground sends nothing',
        );
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.textContaining('Try again after'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(searches), reason: 'nothing is sent');
        expect(fieldText(tester), 'sunset', reason: 'the text is kept');

        // Past the hold, the next foreground confirms and the gate releases.
        app.clock = app.clock.add(const Duration(minutes: 11));
        await foreground(tester);
        await frames(tester);
        expect(
          find.text("Can't check whether search is available"),
          findsNothing,
        );
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(
          net.searches.length,
          searches + 1,
          reason: 'one rerun, not more',
        );
      },
    );

    testWidgets(
      'photos_search_foreground_refresh_failure_stays_cannot_confirm_and_reruns_nothing',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        await search(tester, 'sunset');

        net.discoveryStatus = 500;
        await foreground(tester);
        await frames(tester);
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(fieldText(tester), 'sunset');
        expect(
          net.searches,
          hasLength(1),
          reason: 'never a rerun, never no matches',
        );
        expect(find.text(photosSearchEmptyTitle), findsNothing);
      },
    );

    testWidgets(
      'photos_search_a_retry_after_wait_does_not_survive_a_sign_out_and_the_next_sign_in',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        net.searchRateLimited = true;
        await search(tester, 'sunset');
        await search(tester, 'sunset');
        expect(net.searches, hasLength(1), reason: 'the same query waits');

        await signOut(tester);
        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(tester, done: () => shows('Alex'));
        await settle(
          tester,
          done: () => find.byTooltip('Search').evaluate().isNotEmpty,
        );
        await elapse(tester);
        await openSearch(tester);
        await search(tester, 'sunset');

        expect(
          net.searches,
          hasLength(2),
          reason: 'a new session starts with no waits',
        );
      },
    );

    testWidgets(
      'photos_search_sign_out_removes_the_route_and_the_next_sign_in_starts_empty',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        await search(tester, 'sunset');
        expect(net.searches, hasLength(1));

        await signOut(tester);
        expect(find.byType(PhotosSearchScreen), findsNothing);
        expect(find.text('sunset'), findsNothing);
        expect(find.byTooltip('Search'), findsNothing);
        final asked = net.searches.length;

        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(tester, done: () => shows('Alex'));
        await settle(
          tester,
          done: () => find.byTooltip('Search').evaluate().isNotEmpty,
        );
        await elapse(tester);
        await openSearch(tester);

        expect(
          tester
              .widget<EditableText>(find.byType(EditableText))
              .controller
              .text,
          isEmpty,
          reason: 'nothing of the old query carries over',
        );
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(asked), reason: 'nothing is re-asked');
      },
    );

    testWidgets(
      'photos_search_reauthentication_for_the_same_identity_keeps_search_open_and_starts_empty',
      (tester) async {
        await open(tester);
        await openSearch(tester);
        net
          ..searchUnauthorized = true
          ..refuseRefresh = true;
        await search(tester, 'sunset');
        await settle(
          tester,
          done: () =>
              find.text('Sign in again to search').evaluate().isNotEmpty,
        );
        expect(find.text('Sign in again to search'), findsOneWidget);
        final asked = net.searches.length;

        net
          ..searchUnauthorized = false
          ..refuseRefresh = false;
        browser.answer = FakeBrowser.approveOwn;
        await tester.tap(find.text('Sign in again'));
        await frames(tester);
        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(
          tester,
          done: () => find.text('Sign in again to search').evaluate().isEmpty,
        );
        await settle(
          tester,
          done: () => find.text('Search your photos').evaluate().isNotEmpty,
        );
        await elapse(tester);

        expect(find.byType(PhotosSearchScreen), findsOneWidget);
        expect(fieldText(tester), isEmpty, reason: 'the old query is not kept');
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(asked), reason: 'nothing is replayed');

        await search(tester, 'beach');
        expect(
          net.searches,
          hasLength(asked + 1),
          reason: 'a deliberate submit',
        );
        expect(net.searches.last.url.queryParameters['query'], 'beach');
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(
          net.searches.last.headers['authorization'],
          'Bearer ${net.issued.last}',
          reason: 'the new session\'s credentials',
        );
        expect(net.issued.last, contains('.signin'));
        expect(
          net.searches.last.headers['authorization'],
          isNot(net.searches.first.headers['authorization']),
          reason: 'not the session that was replaced',
        );
      },
    );

    testWidgets(
      'photos_search_account_switch_removes_the_route_and_the_new_identity_waits_for_its_own_library_read',
      (tester) async {
        await open(tester, bea: true);
        await openSearch(tester);
        await search(tester, 'sunset');
        final alexSearches = net.searches.length;
        expect(alexSearches, 1);

        net.bucketHolds[secondOrigin] = Completer<void>();
        await accountSheetUnderSearch(tester);
        await tester.tap(find.text('Bea on $secondOrigin'));
        await settle(tester, done: () => shows('Bea'));
        await elapse(tester);

        expect(find.byType(PhotosSearchScreen), findsNothing);
        expect(find.text('sunset'), findsNothing);
        expect(
          find.byTooltip('Search'),
          findsNothing,
          reason: 'Alex had read the Library; Bea has not read hers',
        );
        expect(net.searches, hasLength(alexSearches));

        net.bucketHolds[secondOrigin]!.complete();
        await frames(tester);
        expect(find.byTooltip('Search'), findsOneWidget);
        await openSearch(tester);
        expect(
          tester
              .widget<EditableText>(find.byType(EditableText))
              .controller
              .text,
          isEmpty,
        );
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(alexSearches));
      },
    );
  });
}

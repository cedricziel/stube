// What the open Search screen and the Library do with each trigger's result, in the signed-in app
// over the real coordinator, registry and gate (photos-online-search group 7, task 7.3): a hold
// that stops a foreground or a Retry, a Retry that ends rate limited, a bind that lands on a hold,
// a Retry that is pending while Search is closed and a foreground that joins or supersedes it.

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/search_rig.dart';
import 'support/search_session.dart';
import 'support/search_tab.dart';

const _cannotConfirm = "Can't check whether search is available";
const _disabledReason = "Search isn't available on this server right now";

final shownSecondOrigin = secondOrigin.replaceFirst('https://', '');

void main() {
  late SignedInSearch app;
  late SearchNet net;

  setUp(() async {
    app = await SignedInSearch.create();
    net = app.net;
  });
  tearDown(() => app.dispose());

  /// The "Try again after <time>" sentence on the screen, null when there is none.
  String? tryAgainAfter() {
    final found = find.textContaining('Try again after');
    if (found.evaluate().isEmpty) return null;
    return (found.evaluate().first.widget as Text).data;
  }

  Future<void> cannotConfirmFromAFailedRound(WidgetTester tester) async {
    net.discoveryStatus = 500;
    await app.foreground(tester);
    await app.frames(tester);
    net.discoveryStatus = null;
    expect(find.text(_cannotConfirm), findsOneWidget);
  }

  group('a hold that stops a trigger', () {
    testWidgets(
      'photos_search_held_foreground_over_a_succeeded_snapshot_shows_cannot_confirm_with_held_until_and_the_library_still_offers_search',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        expect(net.searches, hasLength(1));
        await app.holdOrigin(tester);
        final asks = app.discoveryAsks;
        final searches = net.searches.length;
        expect(
          app.snapshot(tester).status,
          DiscoveryStatus.succeeded,
          reason: 'the precondition: a confirmed success and a hold',
        );

        await app.foreground(tester);
        await app.frames(tester);

        expect(
          app.discoveryAsks,
          asks,
          reason: 'a held foreground sends nothing',
        );
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), isNotNull, reason: 'the held time is shown');
        expect(find.text('Retry'), findsOneWidget);
        expect(net.searches, hasLength(searches));
        expect(app.snapshot(tester).status, DiscoveryStatus.succeeded);

        await app.back(tester);
        expect(
          app.offered,
          isTrue,
          reason: 'the snapshot, and the offer, are as they were',
        );
      },
    );

    testWidgets(
      'photos_search_held_foreground_while_search_is_closed_opens_into_cannot_confirm_and_submit_sends_nothing',
      (tester) async {
        await app.open(tester);
        await app.holdOrigin(tester);
        final asks = app.discoveryAsks;

        await app.foreground(tester);
        expect(app.discoveryAsks, asks, reason: 'held, so nothing is sent');
        expect(app.offered, isTrue, reason: 'the offer is what it was');
        expect(app.gate(tester).cannotConfirm, isTrue);
        expect(app.gate(tester).heldUntil, isNotNull);

        await app.openSearch(tester);
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), isNotNull);
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isFalse,
        );
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await app.frames(tester);
        expect(net.searches, isEmpty, reason: 'a submit sends nothing');
        expect(app.discoveryAsks, asks);
      },
    );

    testWidgets(
      'photos_search_reopening_from_the_library_keeps_cannot_confirm_and_sends_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        await app.foreground(tester);
        await app.frames(tester);
        expect(find.text(_cannotConfirm), findsOneWidget);
        final shown = tryAgainAfter();
        final asks = app.discoveryAsks;

        await app.back(tester);
        expect(app.offered, isTrue);
        await app.openSearch(tester);

        expect(
          find.text(_cannotConfirm),
          findsOneWidget,
          reason: 'the gate, not the screen',
        );
        expect(tryAgainAfter(), shown, reason: 'the same stored time');
        expect(find.text('Retry'), findsOneWidget);
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await app.frames(tester);
        expect(net.searches, isEmpty);
        expect(app.discoveryAsks, asks, reason: 'reopening asks nothing');
      },
    );

    testWidgets(
      'photos_search_foreground_while_search_is_closed_sets_the_gate_on_held_or_failed_and_clears_it_on_a_confirming_result',
      (tester) async {
        await app.open(tester);
        final gate = app.gate(tester);
        expect(gate.cannotConfirm, isFalse);

        // Held.
        await app.holdOrigin(tester);
        await app.foreground(tester);
        expect(gate.cannotConfirm, isTrue);
        expect(gate.heldUntil, isNotNull);

        // A confirming result after the hold clears it, with Search closed.
        app.clock = app.clock.add(const Duration(minutes: 11));
        await app.foreground(tester);
        expect(app.snapshot(tester).status, DiscoveryStatus.succeeded);
        expect(gate.cannotConfirm, isFalse);
        expect(gate.heldUntil, isNull);
        await app.openSearch(tester);
        expect(find.text('Search your photos'), findsOneWidget);
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isTrue,
        );
        await app.back(tester);

        // Failed.
        net.discoveryStatus = 500;
        await app.foreground(tester);
        expect(gate.cannotConfirm, isTrue);
        expect(gate.heldUntil, isNull, reason: 'no usable Retry-After');
        expect(
          app.offered,
          isFalse,
          reason: 'a failed snapshot offers nothing',
        );

        net.discoveryStatus = null;
        await app.foreground(tester);
        expect(gate.cannotConfirm, isFalse);
        expect(app.offered, isTrue);
      },
    );

    testWidgets(
      'photos_search_retry_stopped_by_an_existing_hold_is_held_sends_nothing_and_shows_the_stored_held_until',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        await app.foreground(tester);
        await app.frames(tester);
        final shown = tryAgainAfter();
        expect(shown, isNotNull);
        final stored = app.gate(tester).heldUntil;
        final asks = app.discoveryAsks;
        final snapshot = app.snapshot(tester);

        await tester.tap(find.text('Retry'));
        await app.frames(tester);

        expect(app.discoveryAsks, asks, reason: 'a held Retry sends nothing');
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), shown, reason: 'the stored held time');
        expect(app.gate(tester).heldUntil, stored);
        expect(identical(app.snapshot(tester), snapshot), isTrue);
        await app.back(tester);
        expect(app.offered, isTrue, reason: 'the offer is unchanged');
      },
    );

    testWidgets(
      'photos_search_held_foreground_then_held_retry_preserve_the_existing_offer_and_submit_sends_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        final asks = app.discoveryAsks;

        await app.foreground(tester);
        await tester.tap(find.text('Retry'));
        await app.frames(tester);
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await app.frames(tester);

        expect(app.discoveryAsks, asks, reason: 'zero requests');
        expect(net.searches, isEmpty);
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), isNotNull);
        await app.back(tester);
        expect(
          app.offered,
          isTrue,
          reason: 'over a confirmed success both keep the offer',
        );
      },
    );

    testWidgets(
      'photos_search_held_foreground_then_held_retry_over_a_failed_rate_limited_snapshot_offer_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        net.nextDiscovery.add(
          () async => searchProblem(
            429,
            'rate-limited',
            headers: {'retry-after': '600'},
          ),
        );
        await app.foreground(tester);
        await app.frames(tester);
        final snapshot = app.snapshot(tester);
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, isNotNull);
        final asks = app.discoveryAsks;

        await app.foreground(tester);
        await tester.tap(find.text('Retry'));
        await app.frames(tester);

        expect(app.discoveryAsks, asks, reason: 'both are held: zero requests');
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), isNotNull);
        expect(net.searches, isEmpty);
        await app.back(tester);
        expect(
          app.offered,
          isFalse,
          reason: 'over a failed snapshot neither offers',
        );
      },
    );
  });

  group('a Retry or a foreground that is sent', () {
    testWidgets(
      'photos_search_a_pending_retry_that_gets_429_ends_failed_rate_limited_and_the_library_offers_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await cannotConfirmFromAFailedRound(tester);
        net.nextDiscovery.add(
          () async => searchProblem(
            429,
            'rate-limited',
            headers: {'retry-after': '600'},
          ),
        );
        final gate = Completer<void>();
        net.discoveryHold = gate;
        await tester.tap(find.text('Retry'));
        await app.frames(tester);
        expect(app.snapshot(tester).status, DiscoveryStatus.pending);
        expect(find.text('Checking search'), findsOneWidget);

        gate.complete();
        net.discoveryHold = null;
        await elapse(tester);
        await app.frames(tester);

        final snapshot = app.snapshot(tester);
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(snapshot.retryAt, isNotNull);
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(tryAgainAfter(), isNotNull);
        await app.back(tester);
        expect(app.offered, isFalse);
      },
    );

    testWidgets(
      'photos_search_rate_limited_without_retry_after_shows_cannot_confirm_with_retry_and_no_time_and_the_next_trigger_sends',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        for (final status in [429, 503]) {
          net.nextDiscovery.add(() async => http.Response('', status));
          await app.foreground(tester);
          await app.frames(tester);
          final snapshot = app.snapshot(tester);
          expect(snapshot.status, DiscoveryStatus.failed, reason: '$status');
          expect(
            snapshot.retryAt,
            isNull,
            reason: '$status: no usable Retry-After',
          );
          expect(find.text(_cannotConfirm), findsOneWidget);
          expect(find.text('Retry'), findsOneWidget);
          expect(tryAgainAfter(), isNull, reason: '$status: no time sentence');

          final asks = app.discoveryAsks;
          await tester.tap(find.text('Retry'));
          await elapse(tester);
          await app.frames(tester);
          expect(
            app.discoveryAsks,
            asks + 1,
            reason: '$status: the next trigger sends at once',
          );
          expect(find.text('Search your photos'), findsOneWidget);
        }
      },
    );

    testWidgets(
      'photos_search_confirmed_but_unlisted_removes_the_library_action_and_shows_the_disabled_reason_without_retry',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        expect(net.searches, hasLength(1));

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
        await app.frames(tester);

        expect(find.text(_disabledReason), findsWidgets);
        expect(find.text('Retry'), findsNothing);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(1), reason: 'nothing is rerun');
        expect(
          find.textContaining('turned off for your household'),
          findsNothing,
          reason: 'not the household-disabled wording',
        );
        await app.back(tester);
        expect(
          app.offered,
          isFalse,
          reason: 'the Library loses its Search action',
        );
      },
    );
  });

  group('a refused later page', () {
    for (final (ended, kept) in [(false, true), (true, false)]) {
      testWidgets(
        'photos_search_results_${kept ? 'stay' : 'go'}_when_a_sign_in_is_'
        '${ended ? 'ended' : 'refused'}',
        (tester) async {
          await app.open(tester);
          await app.openSearch(tester);
          app.net.refuseRefresh = ended;
          app.net.searchAnswer = (request) async =>
              request.url.queryParameters['cursor'] == null
              ? searchPage(0, 3, next: 'sealed-1')
              : searchProblem(401, 'unauthenticated');
          await app.search(tester, 'sunset');
          await settle(
            tester,
            done: () =>
                find.text('Sign in again to search').evaluate().isNotEmpty,
          );

          expect(
            find.byType(StubeMediaTile),
            kept ? findsWidgets : findsNothing,
          );
        },
      );
    }
  });

  group('a bind that lands on a hold, and the gate across binds', () {
    testWidgets(
      'photos_search_a_held_bind_sets_failed_rate_limited_clears_the_confirmation_and_offers_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        expect(app.snapshot(tester).confirmation, isNotNull);
        await app.searchUntilSignInIsNeeded(tester, 'sunset');
        final asks = app.discoveryAsks;

        await app.signInAgain(tester);

        expect(app.discoveryAsks, asks, reason: 'a held bind sends nothing');
        final snapshot = app.snapshot(tester);
        expect(snapshot.status, DiscoveryStatus.failed);
        expect(snapshot.failure, DiscoveryFailureReason.rateLimited);
        expect(
          snapshot.confirmation,
          isNull,
          reason: 'the confirmation is cleared',
        );
        expect(snapshot.retryAt, isNotNull);
        await app.back(tester);
        expect(app.offered, isFalse, reason: 'the Library offers nothing');
      },
    );

    testWidgets(
      'photos_search_a_bind_that_lands_on_a_hold_is_held_shows_cannot_confirm_with_the_binds_held_until_not_disabled',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        await app.searchUntilSignInIsNeeded(tester, 'sunset');

        await app.signInAgain(tester);

        expect(find.byType(PhotosSearchScreen), findsOneWidget);
        final gate = app.gate(tester);
        expect(
          gate.cannotConfirm,
          isTrue,
          reason: "the bind's result is applied",
        );
        expect(
          gate.heldUntil,
          app.snapshot(tester).retryAt,
          reason: "copied from the held bind's own result",
        );
        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(
          find.text(_disabledReason),
          findsNothing,
          reason: 'cannot confirm, not disabled',
        );
        expect(find.text('Retry'), findsOneWidget);
        final until = app.snapshot(tester).retryAt!.toLocal();
        final context = tester.element(find.byType(PhotosSearchScreen));
        expect(
          tryAgainAfter(),
          'Try again after ${MaterialLocalizations.of(context).formatTimeOfDay(TimeOfDay.fromDateTime(until))}',
          reason: "the bind's own held time",
        );
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isFalse,
        );
      },
    );

    testWidgets(
      'photos_search_a_held_bind_then_the_release_recovers_the_gate_and_offers_search_again',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        await app.searchUntilSignInIsNeeded(tester, 'sunset');
        await app.signInAgain(tester);
        final gate = app.gate(tester);
        expect(gate.cannotConfirm, isTrue);
        expect(app.snapshot(tester).confirmation, isNull);
        final asks = app.discoveryAsks;

        app.clock = app.clock.add(const Duration(minutes: 11));
        await tester.tap(find.text('Retry'));
        await elapse(tester);
        await app.frames(tester);

        expect(
          app.discoveryAsks,
          asks + 1,
          reason: 'past the hold the Retry sends',
        );
        expect(app.snapshot(tester).status, DiscoveryStatus.succeeded);
        expect(gate.cannotConfirm, isFalse);
        expect(gate.heldUntil, isNull);
        expect(find.text('Search your photos'), findsOneWidget);
        await app.back(tester);
        expect(app.offered, isTrue, reason: 'Search is offered again');
      },
    );

    testWidgets(
      'photos_search_a_bind_within_one_identity_resets_only_the_gate',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.searchUntilSignInIsNeeded(tester, 'sunset');
        final gate = app.gate(tester);
        final generation = app.snapshot(tester).generation;

        await app.signInAgain(
          tester,
          whileOpen: () async {
            // A held result of a trigger that started before the bind.
            final snapshot = app.snapshot(tester);
            gate.apply(
              gate.begin(),
              DiscoveryResult(
                snapshot,
                snapshot.generation,
                heldUntil: app.clock.add(const Duration(minutes: 5)),
              ),
              listed: true,
            );
            expect(gate.cannotConfirm, isTrue);
            expect(gate.heldUntil, isNotNull);
          },
        );

        expect(gate.cannotConfirm, isFalse, reason: 'the flag starts over');
        expect(gate.heldUntil, isNull);
        expect(
          gate.sequence,
          1,
          reason:
              "the sequence starts over: the bind's own trigger is the first",
        );
        expect(
          find.byType(PhotosSearchScreen),
          findsOneWidget,
          reason: 'the route stays',
        );
        expect(
          app.snapshot(tester).generation,
          greaterThan(generation),
          reason: 'a fresh cycle',
        );
        expect(app.fieldText(tester), isEmpty, reason: 'the query starts over');
      },
    );

    testWidgets(
      'photos_search_an_identity_change_resets_the_gate_and_clears_the_results',
      (tester) async {
        await app.open(tester, bea: true);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        await app.holdOrigin(tester);
        await app.foreground(tester);
        final gate = app.gate(tester);
        expect(gate.cannotConfirm, isTrue);
        final searches = net.searches.length;

        await app.accountSheetUnderSearch(tester);
        await tester.tap(
          find.byKey(
            ValueKey<String>('photos-account:Bea on $shownSecondOrigin'),
          ),
        );
        await settle(tester, done: () => app.shows('Bea'));
        await elapse(tester);

        expect(gate.cannotConfirm, isFalse);
        expect(gate.heldUntil, isNull);
        expect(find.byType(PhotosSearchScreen), findsNothing);
        expect(find.text('sunset'), findsNothing);
        expect(net.searches, hasLength(searches));
      },
    );
  });

  group('a Retry that is pending while Search is closed', () {
    Completer<void> retryWhilePending() =>
        net.discoveryHold = Completer<void>();

    Future<void> retryThenBack(WidgetTester tester) async {
      await app.open(tester);
      await app.openSearch(tester);
      await app.search(tester, 'sunset');
      await cannotConfirmFromAFailedRound(tester);
      expect(app.fieldText(tester), 'sunset');
    }

    testWidgets(
      'photos_search_retry_pending_then_back_then_confirming_while_search_is_closed_restores_the_library_offer_and_reopens_idle_with_submit_enabled_no_query_no_discovery_request_and_no_old_screen_data',
      (tester) async {
        await retryThenBack(tester);
        final hold = retryWhilePending();
        await tester.tap(find.text('Retry'));
        await app.frames(tester);
        await app.back(tester);
        expect(app.snapshot(tester).status, DiscoveryStatus.pending);
        expect(
          app.offered,
          isFalse,
          reason: 'the Library offers no Search while pending',
        );

        hold.complete();
        net.discoveryHold = null;
        await elapse(tester);
        await app.frames(tester);
        expect(app.offered, isTrue, reason: 'the offer returns');
        final searches = net.searches.length;
        final asks = app.discoveryAsks;

        await app.openSearch(tester);

        expect(find.text('Search your photos'), findsOneWidget);
        expect(
          tester.widget<TextField>(find.byType(TextField)).enabled,
          isTrue,
        );
        expect(app.fieldText(tester), isEmpty, reason: 'no query');
        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'no old screen data',
        );
        expect(net.searches, hasLength(searches), reason: 'no automatic query');
        expect(
          app.discoveryAsks,
          asks,
          reason: 'no discovery request on reopening',
        );
      },
    );

    for (final status in [429, 500]) {
      testWidgets(
        'photos_search_retry_that_fails_including_429_while_search_is_closed_leaves_no_library_offer_and_never_ends_held_$status',
        (tester) async {
          await retryThenBack(tester);
          final hold = retryWhilePending();
          net.nextDiscovery.add(
            () async => status == 429
                ? searchProblem(
                    429,
                    'rate-limited',
                    headers: {'retry-after': '600'},
                  )
                : http.Response('', status),
          );
          await tester.tap(find.text('Retry'));
          await app.frames(tester);
          await app.back(tester);
          hold.complete();
          net.discoveryHold = null;
          await elapse(tester);
          await app.frames(tester);

          final snapshot = app.snapshot(tester);
          expect(snapshot.status, DiscoveryStatus.failed, reason: '$status');
          expect(snapshot.confirmation, isNull);
          expect(
            snapshot.failure,
            status == 429
                ? DiscoveryFailureReason.rateLimited
                : isNot(DiscoveryFailureReason.rateLimited),
          );
          expect(app.offered, isFalse, reason: 'the Library offers nothing');
          expect(app.gate(tester).cannotConfirm, isTrue);
        },
      );
    }

    for (final outcome in ['confirmed', 'failed', 'unlisted']) {
      testWidgets(
        'photos_search_closed_f2_soon_after_s1_joins_and_both_get_s1_result_$outcome',
        (tester) async {
          await retryThenBack(tester);
          final hold = retryWhilePending();
          await tester.tap(find.text('Retry'));
          await app.frames(tester);
          await app.back(tester);
          final asks = app.discoveryAsks;

          await app.foreground(
            tester,
            after: const Duration(milliseconds: 300),
          );
          expect(app.discoveryAsks, asks, reason: 'F2 joins S1: one request');
          expect(app.offered, isFalse);

          net.outcome(outcome);
          hold.complete();
          net.discoveryHold = null;
          await elapse(tester);
          await app.frames(tester);

          expect(app.discoveryAsks, asks, reason: 'both got S1\'s result');
          expect(app.offered, outcome == 'confirmed');
          expect(
            app.gate(tester).cannotConfirm,
            outcome == 'failed',
            reason: 'F2 applied S1\'s result',
          );
        },
      );

      testWidgets(
        'photos_search_closed_f2_after_the_join_window_sends_once_discards_s1_superseded_and_f2_is_latest_$outcome',
        (tester) async {
          await retryThenBack(tester);
          final first = retryWhilePending();
          await tester.tap(find.text('Retry'));
          await app.frames(tester);
          await app.back(tester);
          final asks = app.discoveryAsks;
          final second = net.discoveryHold = Completer<void>();

          await app.foreground(tester);
          expect(app.discoveryAsks, asks + 1, reason: 'F2 sends once');

          // S1 answers first, with a success that would offer Search: it is superseded.
          first.complete();
          await elapse(tester);
          await app.frames(tester);
          expect(
            app.offered,
            isFalse,
            reason: 'S1 is discarded; F2 is the latest',
          );
          expect(app.snapshot(tester).status, DiscoveryStatus.pending);

          net.outcome(outcome);
          second.complete();
          net.discoveryHold = null;
          await elapse(tester);
          await app.frames(tester);

          expect(app.discoveryAsks, asks + 1);
          expect(app.offered, outcome == 'confirmed');
          expect(app.gate(tester).cannotConfirm, outcome == 'failed');
        },
      );
    }

    testWidgets(
      'photos_search_closed_f2_with_the_stored_server_missing_ends_unbound_with_no_offer',
      (tester) async {
        await retryThenBack(tester);
        final hold = retryWhilePending();
        await tester.tap(find.text('Retry'));
        await app.frames(tester);
        await app.back(tester);
        final asks = app.discoveryAsks;

        app.storedGone = true;
        await app.foreground(tester);

        expect(app.discoveryAsks, asks, reason: 'row 6 sends nothing');
        expect(app.snapshot(tester).status, DiscoveryStatus.idle);
        expect(app.snapshot(tester).identity, isNull);
        expect(app.offered, isFalse);
        expect(app.gate(tester).cannotConfirm, isFalse);

        hold.complete();
        net.discoveryHold = null;
        await elapse(tester);
        await app.frames(tester);
        expect(
          app.snapshot(tester).status,
          DiscoveryStatus.idle,
          reason: 'S1 is harmless',
        );
        expect(app.offered, isFalse);
      },
    );
  });

  group('a binding that is gone', () {
    testWidgets(
      'photos_search_a_row_6_unbind_resets_the_gate_from_binding_state_while_the_discarded_result_itself_is_never_applied',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.holdOrigin(tester);
        await app.foreground(tester);
        final gate = app.gate(tester);
        expect(gate.cannotConfirm, isTrue);
        final trigger = app.state(tester).lastDiscoveryTrigger;
        final asks = app.discoveryAsks;

        app.storedGone = true;
        await app.foreground(tester);
        await app.frames(tester);

        expect(app.discoveryAsks, asks, reason: 'row 6 sends nothing');
        expect(app.snapshot(tester).status, DiscoveryStatus.idle);
        expect(app.snapshot(tester).identity, isNull);
        expect(
          app.state(tester).lastDiscoveryTrigger,
          trigger,
          reason: 'the app made no bind or unbind call: the coordinator unbound itself',
        );
        expect(
          gate.cannotConfirm,
          isFalse,
          reason: 'reset by the idle snapshot',
        );
        expect(gate.heldUntil, isNull);
        expect(find.text(_disabledReason), findsWidgets);
        expect(find.text('Retry'), findsNothing);
        expect(find.text('Checking search'), findsNothing);
        expect(net.searches, isEmpty);
        await app.back(tester);
        expect(app.offered, isFalse, reason: 'no Search action in the Library');
      },
    );

    testWidgets(
      'photos_search_loading_ends_when_actually_unbound_or_stored_server_changed_and_sends_nothing',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        final hold = Completer<void>();
        net.discoveryHold = hold;
        await app.foreground(tester);
        expect(find.text('Checking search'), findsOneWidget);
        final searches = net.searches.length;

        // The stored server changes while the request is out: the reply finds it gone.
        app.storedGone = true;
        net.discoveryHold = null;
        hold.complete();
        await elapse(tester);
        await app.frames(tester);

        expect(
          find.text('Checking search'),
          findsNothing,
          reason: 'loading ends',
        );
        expect(
          find.text(_disabledReason),
          findsWidgets,
          reason: 'the readable reason',
        );
        expect(find.text('Retry'), findsNothing);
        expect(app.snapshot(tester).status, DiscoveryStatus.idle);
        expect(net.searches, hasLength(searches));
        await app.back(tester);
        expect(app.offered, isFalse);
      },
    );

    testWidgets(
      'photos_search_stored_server_changed_ends_unbound_and_does_not_recover_from_an_earlier_stale_success',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        final searches = net.searches.length;
        final first = Completer<void>();
        net.discoveryHold = first;
        await app.foreground(tester);
        net.discoveryHold = null;

        app.storedGone = true;
        await app.foreground(tester);
        expect(app.snapshot(tester).status, DiscoveryStatus.idle);

        // The earlier round's success arrives now; it belongs to a binding that is gone.
        first.complete();
        await elapse(tester);
        await app.frames(tester);

        expect(
          app.snapshot(tester).status,
          DiscoveryStatus.idle,
          reason: 'no recovery',
        );
        expect(find.text(_disabledReason), findsWidgets);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(net.searches, hasLength(searches), reason: 'nothing is rerun');
        await app.back(tester);
        expect(app.offered, isFalse);
      },
    );

    testWidgets(
      'photos_search_sign_out_and_confirmed_switch_unbind_availability_until_sign_in_shows_no_previous_account',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        final before = app.snapshot(tester);
        expect(before.identity, isNotNull);
        final gate = app.gate(tester);

        await app.signOut(tester);

        final signedOut = app.snapshot(tester);
        expect(signedOut.status, DiscoveryStatus.idle, reason: 'unbound');
        expect(signedOut.identity, isNull, reason: 'no previous account');
        expect(signedOut.capabilities, isNull);
        expect(gate.cannotConfirm, isFalse);
        expect(app.offered, isFalse);
        expect(find.byType(PhotosSearchScreen), findsNothing);

        await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
        await settle(tester, done: () => app.shows('Alex'));
        await settle(tester, done: () => searchTab().evaluate().isNotEmpty);
        await elapse(tester);
        final next = app.snapshot(tester);
        expect(
          next.generation,
          greaterThan(before.generation),
          reason: 'a fresh cycle',
        );
        expect(next.status, DiscoveryStatus.succeeded);
        expect(next.confirmation!.generation, next.generation);
      },
    );
  });

  group('an account switch', () {
    testWidgets(
      'photos_search_account_switch_starts_a_fresh_pending_cycle_and_allows_submit_after_confirmation',
      (tester) async {
        await app.open(tester, bea: true);
        await app.openSearch(tester);
        await app.search(tester, 'sunset');
        final alex = app.snapshot(tester);
        final focusBefore = FocusManager.instance.primaryFocus;
        expect(focusBefore, isNotNull);

        final discovery = Completer<void>();
        net.discoveryHold = discovery;
        net.bucketHolds[secondOrigin] = Completer<void>();
        await app.accountSheetUnderSearch(tester);
        await tester.tap(
          find.byKey(
            ValueKey<String>('photos-account:Bea on $shownSecondOrigin'),
          ),
        );
        await settle(tester, done: () => app.shows('Bea'));
        await app.frames(tester);

        final pending = app.snapshot(tester);
        expect(pending.identity!.origin, Uri.parse(secondOrigin));
        expect(
          pending.status,
          DiscoveryStatus.pending,
          reason: 'a fresh pending cycle',
        );
        expect(pending.confirmation, isNull);
        expect(pending.generation, isNot(alex.generation));
        expect(find.byType(PhotosSearchScreen), findsNothing);
        expect(
          FocusManager.instance.primaryFocus?.debugLabel ?? '',
          isNot(startsWith('photos-search')),
          reason: 'no focus is carried into the new identity',
        );

        net.discoveryHold = null;
        discovery.complete();
        net.bucketHolds[secondOrigin]!.complete();
        await elapse(tester);
        await app.frames(tester);
        final confirmed = app.snapshot(tester);
        expect(confirmed.status, DiscoveryStatus.succeeded);
        expect(confirmed.confirmation!.identity, confirmed.identity);
        expect(app.offered, isTrue);

        final asked = net.searches.length;
        await app.openSearch(tester);
        await app.search(tester, 'beach');
        expect(
          net.searches,
          hasLength(asked + 1),
          reason: 'submit is allowed after confirmation',
        );
        expect(net.searches.last.url.origin, secondOrigin);
      },
    );
  });

  group('the screen and the gate', () {
    testWidgets('photos_search_the_screens_generation_never_resets_the_gate', (
      tester,
    ) async {
      await app.open(tester);
      final gate = app.gate(tester);
      await app.openSearch(tester);
      await app.search(tester, 'sunset');
      await app.search(tester, 'beach');
      expect(net.searches, hasLength(2));
      expect(gate.cannotConfirm, isFalse);
      final sequence = gate.sequence;
      await app.back(tester);

      await app.holdOrigin(tester);
      await app.foreground(tester);
      expect(gate.cannotConfirm, isTrue);
      final held = gate.heldUntil;
      final sequenceHeld = gate.sequence;
      expect(sequenceHeld, greaterThan(sequence));

      // Back and reopen make a new screen with a new generation; the gate is the app's.
      await app.openSearch(tester);
      await app.back(tester);
      await app.openSearch(tester);
      expect(gate.cannotConfirm, isTrue);
      expect(gate.heldUntil, held);
      expect(
        gate.sequence,
        sequenceHeld,
        reason: 'the sequence carries across Back',
      );
      expect(find.text(_cannotConfirm), findsOneWidget);
    });
  });

  group('focus across a session replacement', () {
    testWidgets(
      'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_session_replacement_bind_removes_the_focused_reauthentication_action',
      (tester) async {
        await app.open(tester);
        await app.openSearch(tester);
        await app.searchUntilSignInIsNeeded(tester, 'sunset');

        // The scoped reauthentication action has focus.
        for (var i = 0; i < 14; i++) {
          final context = FocusManager.instance.primaryFocus?.context;
          if (context?.findAncestorWidgetOfExactType<FilledButton>() != null) {
            break;
          }
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
          await tester.pump();
        }
        expect(
          FocusManager.instance.primaryFocus?.context
              ?.findAncestorWidgetOfExactType<FilledButton>(),
          isNotNull,
          reason: 'the precondition: the action has focus',
        );

        // The dialog is awaited and popped, and the bind that follows stays pending.
        final bind = Completer<void>();
        net.discoveryHold = bind;
        await app.signInAgain(tester);

        expect(find.text('Checking search'), findsOneWidget);
        expect(
          find.text('Sign in again to search'),
          findsNothing,
          reason: 'the action is gone',
        );
        expect(
          FocusManager.instance.primaryFocus?.debugLabel,
          'photos-search-loading-heading',
        );
        await app.frames(tester);
        expect(
          FocusManager.instance.primaryFocus?.debugLabel,
          'photos-search-loading-heading',
          reason: 'once: focus stays where it was put',
        );

        net.discoveryHold = null;
        bind.complete();
        await elapse(tester);
        await app.frames(tester);
        expect(find.text('Search your photos'), findsOneWidget);
        expect(
          FocusManager.instance.primaryFocus?.debugLabel,
          isNot('photos-search-field'),
          reason: 'a recovery after a bind does not take focus either',
        );
      },
    );
  });
}

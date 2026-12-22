// The states a person reads and moves through on the search screen (photos-online-search group 7,
// task 7.3): "cannot confirm" with the held time, the disabled states, one focus destination per
// change, thumbnail failures, and text scale 2.0 in both themes.

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

const _cannotConfirm = "Can't check whether search is available";

void main() {
  late SearchRig rig;
  late DateTime clock;

  Future<void> open(
    WidgetTester tester, {
    double textScale = 1,
    bool use24Hour = false,
    ThemeData? theme,
    Size size = const Size(390, 844),
    Future<void> Function()? onRetryAvailability,
  }) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    clock = DateTime(2030, 1, 1, 15);
    await rig.pump(
      now: () => clock,
      textScale: textScale,
      use24Hour: use24Hour,
      theme: theme,
      size: size,
      onRetryAvailability: onRetryAvailability,
    );
  }

  DiscoverySnapshot snapshotOf(
    DiscoveryStatus status, {
    int generation = 2,
    List<Object?> sources = const ['photos/asset'],
    DateTime? retryAt,
  }) {
    final succeeded = status == DiscoveryStatus.succeeded;
    return DiscoverySnapshot(
      identity: rig.identity,
      generation: generation,
      status: status,
      retryAt: retryAt,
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

  DiscoveryResult held(DateTime until) => DiscoveryResult(
    snapshotOf(DiscoveryStatus.succeeded),
    2,
    heldUntil: until,
  );

  void hold(DateTime? until) => rig.gate.apply(
    rig.gate.begin(),
    until == null
        ? DiscoveryResult(snapshotOf(DiscoveryStatus.failed), 2)
        : held(until),
    listed: true,
  );

  String? focused() => FocusManager.instance.primaryFocus?.debugLabel;

  bool fieldEnabled(WidgetTester tester) =>
      tester.widget<TextField>(find.byType(TextField)).enabled ?? true;

  Future<void> focusWithin<T extends Widget>(WidgetTester tester) async {
    for (var i = 0; i < 14; i++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final context = FocusManager.instance.primaryFocus?.context;
      if (context != null &&
          (context.widget is T ||
              context.findAncestorWidgetOfExactType<T>() != null)) {
        return;
      }
    }
    fail('focus never reached a $T');
  }

  Future<void> focusRetry(WidgetTester tester) =>
      focusWithin<FilledButton>(tester);

  group('cannot confirm and the disabled states', () {
    for (final (use24, expected) in [
      (false, 'Try again after 3:05 PM'),
      (true, 'Try again after 15:05'),
    ]) {
      testWidgets(
        'photos_search_disabled_submit_is_announced_and_held_until_is_shown_in_local_time_${use24 ? '24h' : '12h'}',
        (tester) async {
          await open(tester, use24Hour: use24);
          hold(DateTime(2030, 1, 1, 15, 5));
          await tester.pump();

          expect(find.text(_cannotConfirm), findsOneWidget);
          expect(find.text(expected), findsOneWidget);
          expect(fieldEnabled(tester), isFalse);
          expect(
            find.text('Search is off until the server confirms it'),
            findsOneWidget,
            reason: 'a readable reason, not a silent no-op',
          );
          expect(
            find.byWidgetPredicate(
              (w) => w is Semantics && w.properties.liveRegion == true,
            ),
            findsOneWidget,
            reason: 'announced through one live region',
          );
        },
      );
    }

    testWidgets(
      'photos_search_submit_on_the_cannot_confirm_screen_sends_nothing_even_if_the_guard_allows',
      (tester) async {
        await open(tester);
        hold(DateTime(2030, 1, 1, 15, 5));
        await tester.pump();

        // The snapshot is a confirmed success, so the SDK's own guard would allow a send.
        expect(rig.snapshot.status, DiscoveryStatus.succeeded);
        expect(fieldEnabled(tester), isFalse);
        tester.widget<TextField>(find.byType(TextField)).onSubmitted!('sunset');
        await rig.settle();
        expect(rig.searches, isEmpty);
      },
    );

    testWidgets(
      'photos_search_rate_limited_without_retry_after_shows_cannot_confirm_with_retry_and_no_time',
      (tester) async {
        await open(tester);
        hold(null);
        await tester.pump();

        expect(find.text(_cannotConfirm), findsOneWidget);
        expect(find.textContaining('Try again after'), findsNothing);
        expect(find.text('Retry'), findsOneWidget);
        expect(
          find.text('Search sends nothing until the server confirms it.'),
          findsOneWidget,
        );
      },
    );

    testWidgets('a_held_time_that_has_passed_or_is_absurd_shows_a_safe_time', (
      tester,
    ) async {
      await open(tester);
      hold(DateTime(2030, 1, 1, 14, 59));
      await tester.pump();
      expect(find.textContaining('Try again after'), findsNothing);

      hold(DateTime.utc(9999));
      await tester.pump();
      expect(
        find.text('Try again after 3:10 PM'),
        findsOneWidget,
        reason: 'clamped to the ten minute cap',
      );
    });

    testWidgets(
      'photos_search_repeated_retry_with_an_unchanged_held_or_failed_result_announces_once_per_retry',
      (tester) async {
        final gate = Completer<void>();
        await open(tester, onRetryAvailability: () => gate.future);
        hold(DateTime(2030, 1, 1, 15, 5));
        await tester.pump();

        Key? liveKey() => tester
            .widget(
              find.byWidgetPredicate(
                (w) =>
                    w.key is ValueKey &&
                    (w.key! as ValueKey).value is (String, int),
              ),
            )
            .key;
        // The Retry's own run keeps the same state; each Retry renews the live region once.
        final first = liveKey();
        await tester.tap(find.text('Retry'));
        await tester.pump();
        final second = liveKey();
        gate.complete();
        await tester.pump();
        await tester.pump();
        expect(second, isNot(first));
        await tester.tap(find.text('Retry'));
        await tester.pump();
        expect(liveKey(), isNot(second));
        expect(
          find.byWidgetPredicate(
            (w) => w is Semantics && w.properties.liveRegion == true,
          ),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'photos_search_pending_retry_shows_loading_with_submit_and_retry_disabled_and_the_library_offers_no_search_while_pending',
      (tester) async {
        await open(tester);
        hold(DateTime(2030, 1, 1, 15, 5));
        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await tester.pump();

        expect(find.text('Checking search'), findsOneWidget);
        expect(find.text('Retry'), findsNothing);
        expect(fieldEnabled(tester), isFalse);
        expect(rig.searches, isEmpty);
      },
    );

    testWidgets(
      'photos_search_confirmed_but_unlisted_clears_shows_disabled_and_sends_nothing',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        rig.publish(snapshotOf(DiscoveryStatus.succeeded, sources: const []));
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(
          find.text("Search isn't available on this server right now"),
          findsOneWidget,
        );
        expect(find.text('Photos is turned off'), findsNothing);
        expect(find.text('Retry'), findsNothing);
        expect(fieldEnabled(tester), isFalse);
        expect(rig.searches, hasLength(1));
      },
    );
  });

  group('focus', () {
    testWidgets(
      'photos_search_focus_goes_to_the_cannot_confirm_heading_on_held_or_failed_including_when_the_focused_field_is_disabled',
      (tester) async {
        await open(tester);
        await rig.submit('sunset');
        await tester.tap(find.byType(TextField));
        await tester.pump();

        hold(DateTime(2030, 1, 1, 15, 5));
        await tester.pump();
        await tester.pump();
        expect(focused(), 'photos-search-cannot-confirm-heading');
      },
    );

    testWidgets(
      'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_foreground_disables_the_focused_search_field',
      (tester) async {
        await open(tester);
        await rig.submit('sunset');
        await tester.tap(find.byType(TextField));
        await tester.pump();

        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await tester.pump();
        await tester.pump();
        expect(focused(), 'photos-search-loading-heading');

        // Once: the person moves on, and a repeated pending event does not take focus back.
        await tester.tap(find.byType(TextField), warnIfMissed: false);
        FocusManager.instance.primaryFocus?.unfocus();
        rig.publish(snapshotOf(DiscoveryStatus.pending, generation: 3));
        await tester.pump();
        await tester.pump();
        expect(focused(), isNot('photos-search-loading-heading'));
      },
    );

    testWidgets(
      'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_foreground_disables_the_focused_retry',
      (tester) async {
        await open(tester);
        rig.publish(snapshotOf(DiscoveryStatus.failed));
        await tester.pump();
        await tester.pump();
        await focusRetry(tester);

        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await tester.pump();
        await tester.pump();
        expect(focused(), 'photos-search-loading-heading');
      },
    );

    testWidgets(
      'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_retry_disables_the_focused_retry',
      (tester) async {
        await open(
          tester,
          onRetryAvailability: () async =>
              rig.publish(snapshotOf(DiscoveryStatus.pending)),
        );
        rig.publish(snapshotOf(DiscoveryStatus.failed));
        await tester.pump();
        await tester.pump();
        await focusRetry(tester);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pump();
        await tester.pump();
        await tester.pump();

        expect(focused(), 'photos-search-loading-heading');
      },
    );

    /// Results with a failed next page, whose own Retry is the one focusable control in the body.
    Future<void> resultsWithAFailedPage(WidgetTester tester) async {
      await open(tester);
      rig.thumbnail = (_) async => http.Response('', 404);
      rig.answer = (request) async =>
          request.url.queryParameters['cursor'] == null
          ? searchPage(0, 90, next: 'sealed-1')
          : searchProblem(503, 'unavailable');
      await rig.submit('sunset');
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
      await rig.settle();
      expect(
        find.text('Retry'),
        findsOneWidget,
        reason: 'the next page failed',
      );
      // The tiles are focusable too, so the Retry is far down the tab order: focus it directly.
      Focus.of(tester.element(find.text('Retry'))).requestFocus();
      await tester.pump();
    }

    testWidgets(
      'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_foreground_removes_the_focused_results_control',
      (tester) async {
        await resultsWithAFailedPage(tester);

        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await tester.pump();
        await tester.pump();

        expect(focused(), 'photos-search-loading-heading');
        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'the control went with the results',
        );
      },
    );

    testWidgets(
      'photos_search_focus_goes_to_the_cannot_confirm_heading_when_a_failed_foreground_removes_the_focused_results_control',
      (tester) async {
        await resultsWithAFailedPage(tester);

        rig.publish(snapshotOf(DiscoveryStatus.failed));
        await tester.pump();
        await tester.pump();

        expect(focused(), 'photos-search-cannot-confirm-heading');
        expect(find.byType(StubeMediaGrid), findsNothing);
      },
    );

    group('with a real focused results tile', () {
      Finder tile(int n) => find.byWidgetPredicate(
        (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
      );

      /// The tile that holds the primary focus, if any.
      StubeMediaTile? focusedTile() => FocusManager
          .instance
          .primaryFocus
          ?.context
          ?.findAncestorWidgetOfExactType<StubeMediaTile>();

      Future<void> resultsWithAFocusedTile(WidgetTester tester) async {
        await open(tester);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaTile), findsWidgets);
        // Typing focused the field, and a removed tile would hand focus back to it: drop that, so
        // the tile is the only thing focus can be lost from.
        FocusManager.instance.primaryFocus?.unfocus();
        await tester.pump();
        Focus.of(
          tester.element(
            find
                .descendant(
                  of: find.byType(StubeMediaTile).first,
                  matching: find.byType(Container),
                )
                .first,
          ),
        ).requestFocus();
        await tester.pump();
        expect(focusedTile(), isNotNull, reason: 'a tile holds the focus');
      }

      /// The labels focus visits while [act] runs, in order and without repeats.
      Future<List<String>> visited(
        WidgetTester tester,
        Future<void> Function() act,
      ) async {
        final seen = <String>[];
        void note() {
          final label = FocusManager.instance.primaryFocus?.debugLabel;
          if (label != null && (seen.isEmpty || seen.last != label)) {
            seen.add(label);
          }
        }

        FocusManager.instance.addListener(note);
        await act();
        await tester.pump();
        await tester.pump();
        FocusManager.instance.removeListener(note);
        return seen;
      }

      testWidgets(
        'photos_search_focus_moves_once_to_the_loading_heading_when_a_pending_foreground_removes_the_focused_results_tile',
        (tester) async {
          await resultsWithAFocusedTile(tester);

          final seen = await visited(tester, () async {
            rig.publish(snapshotOf(DiscoveryStatus.pending));
          });

          expect(seen, ['photos-search-loading-heading'], reason: 'once');
          expect(find.byType(StubeMediaGrid), findsNothing);
          expect(focusedTile(), isNull, reason: 'never on a removed tile');
          await tester.pump(const Duration(seconds: 1));
          expect(focused(), 'photos-search-loading-heading');
        },
      );

      testWidgets(
        'photos_search_focus_goes_to_the_cannot_confirm_heading_when_a_failed_foreground_removes_the_focused_results_tile',
        (tester) async {
          await resultsWithAFocusedTile(tester);

          final seen = await visited(tester, () async {
            rig.publish(snapshotOf(DiscoveryStatus.failed));
          });

          expect(seen, [
            'photos-search-cannot-confirm-heading',
          ], reason: 'once');
          expect(find.byType(StubeMediaGrid), findsNothing);
          expect(focusedTile(), isNull);
        },
      );

      for (final held in [false, true]) {
        testWidgets(
          'photos_search_focus_goes_to_the_cannot_confirm_heading_on_held_or_failed_including_when_a_focused_tile_is_removed_${held ? 'held' : 'failed'}',
          (tester) async {
            await resultsWithAFocusedTile(tester);

            final seen = await visited(tester, () async {
              if (held) {
                hold(DateTime(2030, 1, 1, 15, 5));
              } else {
                rig.publish(snapshotOf(DiscoveryStatus.failed));
              }
            });

            expect(seen.last, 'photos-search-cannot-confirm-heading');
            expect(seen.where((label) => label.startsWith('photos-search-')), [
              'photos-search-cannot-confirm-heading',
            ], reason: 'once, and never on a removed tile');
            expect(find.byType(StubeMediaGrid), findsNothing);
            expect(focusedTile(), isNull);
          },
        );
      }

      // A foreground return clears the results the moment it begins, before discovery's pending
      // snapshot: a frame can pass in between, with the focused control already gone.
      group('a clear that comes before the pending snapshot', () {
        final subjects = <String, Future<void> Function(WidgetTester)>{
          'tile': resultsWithAFocusedTile,
          'retry': resultsWithAFailedPage,
        };

        /// The return begins and one frame passes: the results and the focused control are gone.
        Future<void> beginAndLetAFrameGo(WidgetTester tester) async {
          rig.foregroundStart.add(null);
          await tester.pump();
          await tester.pump();
          expect(find.byType(StubeMediaGrid), findsNothing);
          expect(focusedTile(), isNull);
          expect(focused(), isNot('photos-search-loading-heading'));
        }

        /// A control outside the Search body that a person can move focus to.
        FocusNode outside(WidgetTester tester) {
          final node = FocusNode(debugLabel: 'outside-the-body');
          addTearDown(node.dispose);
          Overlay.of(tester.element(find.byType(PhotosSearchScreen))).insert(
            OverlayEntry(
              builder: (_) => Focus(focusNode: node, child: const SizedBox()),
            ),
          );
          return node;
        }

        for (final entry in subjects.entries) {
          testWidgets(
            'photos_search_a_foreground_that_clears_before_its_pending_snapshot_moves_focus_once_to_the_loading_heading_${entry.key}',
            (tester) async {
              await entry.value(tester);
              await beginAndLetAFrameGo(tester);

              final seen = await visited(tester, () async {
                rig.publish(snapshotOf(DiscoveryStatus.pending));
              });

              expect(seen, ['photos-search-loading-heading'], reason: 'once');
              await tester.pump(const Duration(seconds: 1));
              expect(focused(), 'photos-search-loading-heading');
            },
          );

          testWidgets(
            'photos_search_a_foreground_with_nothing_focused_in_the_body_never_moves_focus_to_the_loading_heading_across_a_frame_gap_${entry.key}',
            (tester) async {
              await entry.value(tester);
              FocusManager.instance.primaryFocus?.unfocus();
              await tester.pump();
              await beginAndLetAFrameGo(tester);

              final seen = await visited(tester, () async {
                rig.publish(snapshotOf(DiscoveryStatus.pending));
              });

              expect(seen, isEmpty, reason: 'no focus theft');
              expect(focused(), isNot('photos-search-loading-heading'));
            },
          );
        }

        testWidgets(
          'photos_search_a_person_who_moves_focus_elsewhere_after_the_clear_is_not_pulled_back_to_the_loading_heading',
          (tester) async {
            await resultsWithAFocusedTile(tester);
            final elsewhere = outside(tester);
            await tester.pump();
            await beginAndLetAFrameGo(tester);

            elsewhere.requestFocus();
            await tester.pump();
            final seen = await visited(tester, () async {
              rig.publish(snapshotOf(DiscoveryStatus.pending));
            });

            expect(seen, isEmpty);
            expect(focused(), 'outside-the-body');
          },
        );

        testWidgets(
          'photos_search_the_intent_is_consumed_so_a_second_loading_takes_no_focus',
          (tester) async {
            await resultsWithAFocusedTile(tester);
            await beginAndLetAFrameGo(tester);
            rig.publish(snapshotOf(DiscoveryStatus.pending));
            await tester.pump();
            await tester.pump();
            expect(focused(), 'photos-search-loading-heading');

            FocusManager.instance.primaryFocus?.unfocus();
            rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
            await tester.pump();
            await tester.pump();
            final seen = await visited(tester, () async {
              rig.publish(snapshotOf(DiscoveryStatus.pending, generation: 4));
            });

            expect(seen, isEmpty, reason: 'a later unrelated loading');
          },
        );

        testWidgets(
          'photos_search_a_reused_round_that_confirms_leaves_no_intent_for_a_later_loading',
          (tester) async {
            await resultsWithAFocusedTile(tester);
            await beginAndLetAFrameGo(tester);

            rig.foreground.add(null);
            await rig.settle();
            FocusManager.instance.primaryFocus?.unfocus();
            await tester.pump();
            final seen = await visited(tester, () async {
              rig.publish(snapshotOf(DiscoveryStatus.pending, generation: 4));
            });

            expect(seen, isEmpty);
          },
        );

        for (final held in [false, true]) {
          testWidgets(
            'photos_search_a_${held ? 'held' : 'failed'}_return_takes_the_cannot_confirm_heading_once_and_leaves_no_intent_for_a_later_loading',
            (tester) async {
              await resultsWithAFocusedTile(tester);
              await beginAndLetAFrameGo(tester);

              final first = await visited(tester, () async {
                if (held) {
                  hold(DateTime(2030, 1, 1, 15, 5));
                } else {
                  rig.publish(snapshotOf(DiscoveryStatus.failed));
                }
              });
              expect(first, ['photos-search-cannot-confirm-heading']);

              FocusManager.instance.primaryFocus?.unfocus();
              await tester.pump();
              final seen = await visited(tester, () async {
                rig.publish(snapshotOf(DiscoveryStatus.pending, generation: 4));
              });

              expect(seen, isEmpty, reason: 'the intent went with the return');
            },
          );
        }

        testWidgets(
          'photos_search_a_screen_that_goes_away_with_an_intent_leaves_nothing_behind',
          (tester) async {
            await resultsWithAFocusedTile(tester);
            await beginAndLetAFrameGo(tester);

            final node = FocusNode(debugLabel: 'after-the-screen');
            addTearDown(node.dispose);
            await tester.pumpWidget(
              MaterialApp(
                home: Focus(focusNode: node, child: const SizedBox()),
              ),
            );
            node.requestFocus();
            await tester.pump();
            rig.publish(snapshotOf(DiscoveryStatus.pending));
            await tester.pump();

            expect(tester.takeException(), isNull);
            expect(focused(), 'after-the-screen');
          },
        );
      });

      testWidgets(
        'photos_search_a_foreground_that_removes_a_tile_nobody_focused_takes_no_focus',
        (tester) async {
          await open(tester);
          await rig.submit('sunset');
          FocusManager.instance.primaryFocus?.unfocus();
          await tester.pump();
          expect(focusedTile(), isNull);

          final seen = await visited(tester, () async {
            rig.publish(snapshotOf(DiscoveryStatus.pending));
          });

          expect(seen, isEmpty, reason: 'no focus theft');
          expect(focused(), isNot('photos-search-loading-heading'));
        },
      );

      testWidgets(
        'photos_search_the_results_tiles_are_reached_by_keyboard_in_reading_order_with_one_semantics_node_each',
        (tester) async {
          final handle = tester.ensureSemantics();
          await open(tester);
          rig.answer = (_) async => searchJson({
            'facets': <Object?>[],
            'facets_exact': true,
            'items': [
              searchItem(0),
              searchItem(1, mime: 'application/pdf'),
              searchItem(2),
            ],
          });
          await rig.submit('sunset');
          final nodes = find.bySemanticsLabel(RegExp(r'^Photo \d'));
          expect(nodes, findsNWidgets(3));

          final order = <String>[];
          while (order.length < 3) {
            await focusWithin<StubeMediaTile>(tester);
            order.add(focusedTile()!.item.id);
          }
          expect(order, [for (var n = 0; n < 3; n++) searchAssetUuid(n)]);
          expect(nodes, findsNWidgets(3), reason: 'focus adds no second node');
          expect(
            tester.getSemantics(tile(1)).flagsCollection.isButton,
            isFalse,
            reason: 'a focused tile of another type still is not a button',
          );
          expect(tester.getSemantics(tile(0)).flagsCollection.isButton, isTrue);
          handle.dispose();
        },
      );
    });

    testWidgets(
      'photos_search_focus_goes_to_the_disabled_heading_when_search_is_removed',
      (tester) async {
        await open(tester);
        rig.publish(snapshotOf(DiscoveryStatus.succeeded, sources: const []));
        await tester.pump();
        await tester.pump();
        expect(focused(), 'photos-search-disabled-heading');
      },
    );

    testWidgets(
      'photos_search_foreground_focus_moves_to_heading_but_not_over_a_covering_route',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await rig.settle();
        rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
        await rig.settle();

        rig.foreground.add(null);
        await rig.settle();
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        expect(
          focused(),
          'photos-search-results-heading',
          reason: 'a foreground recovery with a retained query',
        );
      },
    );

    testWidgets(
      'photos_search_focus_and_announcements_defer_while_the_reauthentication_route_covers_the_screen_and_never_apply_to_a_previous_instance',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        rig.publish(snapshotOf(DiscoveryStatus.pending));
        await rig.settle();
        rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
        await rig.settle();

        // The reauthentication dialog covers the screen when the result lands.
        final navigator = tester.state<NavigatorState>(find.byType(Navigator));
        unawaited(
          navigator.push<void>(
            MaterialPageRoute<void>(
              builder: (_) => const Scaffold(body: Text('Sign in dialog')),
            ),
          ),
        );
        await tester.pumpAndSettle();
        rig.foreground.add(null);
        await rig.settle();
        expect(focused(), isNot('photos-search-results-heading'));

        navigator.pop();
        await tester.pumpAndSettle();
        await rig.settle();
        expect(
          focused(),
          'photos-search-results-heading',
          reason: 'applied once, to the visible instance, after the cover went',
        );
      },
    );

    testWidgets(
      'photos_search_focus_after_a_manual_retry_recovery_goes_to_the_search_field',
      (tester) async {
        await open(
          tester,
          onRetryAvailability: () async {
            rig.publish(snapshotOf(DiscoveryStatus.pending));
            rig.publish(snapshotOf(DiscoveryStatus.succeeded, generation: 3));
          },
        );
        rig.publish(snapshotOf(DiscoveryStatus.failed));
        await tester.pump();
        await tester.pump();
        await tester.tap(find.text('Retry'));
        await rig.settle();
        expect(focused(), 'photos-search-field');
        expect(rig.searches, isEmpty, reason: 'a Retry starts no search');
      },
    );
  });
}

// A repeated Enter for the query that is already loading (photos-online-search group 7, task 7.2):
// it is ignored before anything is bumped or cleared, so one request is sent and its own answer is
// the one rendered; any other submit still starts a new search.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_search_controller.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    await rig.pump(now: DateTime.now);
  }

  Future<void> wait(WidgetTester tester) => tester.runAsync(
    () => Future<void>.delayed(const Duration(milliseconds: 50)),
  );

  /// Answers the first page of every query only when its gate is opened, in order of arrival.
  final gates = <Completer<void>>[];
  void delayed() {
    gates.clear();
    rig.answer = (request) async {
      final gate = Completer<void>();
      gates.add(gate);
      await gate.future;
      return searchPage(0, 3);
    };
  }

  Future<void> enterOnly(WidgetTester tester, String text) async {
    await tester.enterText(find.byType(TextField), text);
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pump();
  }

  group('on the controller', () {
    testWidgets(
      'photos_search_repeated_enter_for_the_same_trimmed_query_while_loading_sends_one_request_and_keeps_the_generation',
      (tester) async {
        await open(tester);
        delayed();
        final controller = rig.controller();
        var notified = 0;
        controller.addListener(() => notified++);

        controller.submit('sunset');
        await wait(tester);
        final generation = controller.generation;
        final changes = notified;
        expect(controller.phase, PhotosSearchPhase.loading);
        expect(rig.searches, hasLength(1));

        controller
          ..submit('sunset')
          ..submit(' sunset ')
          ..submit('sunset\n');
        await wait(tester);

        expect(rig.searches, hasLength(1), reason: 'one request');
        expect(
          controller.generation,
          generation,
          reason: 'the same generation',
        );
        expect(controller.phase, PhotosSearchPhase.loading);
        expect(
          notified,
          changes,
          reason: 'nothing is announced, cleared or reset',
        );

        gates.single.complete();
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.results);
        expect(
          controller.hits,
          hasLength(3),
          reason: 'the original answer is kept',
        );
        expect(rig.searches, hasLength(1));
      },
    );

    testWidgets(
      'photos_search_a_different_query_still_replaces_the_one_in_flight_and_drops_its_answer',
      (tester) async {
        await open(tester);
        delayed();
        final controller = rig.controller();
        controller.submit('sunset');
        await wait(tester);
        final generation = controller.generation;

        controller.submit('beach');
        await wait(tester);

        expect(controller.generation, greaterThan(generation));
        expect(rig.searches, hasLength(2));
        gates.first.complete();
        await wait(tester);
        expect(
          controller.phase,
          PhotosSearchPhase.loading,
          reason: 'the old answer is dropped',
        );
        expect(controller.hits, isEmpty);
        gates.last.complete();
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.results);
        expect(controller.query, 'beach');
      },
    );

    testWidgets(
      'photos_search_the_same_query_after_it_completed_or_failed_is_a_normal_new_submit',
      (tester) async {
        await open(tester);
        final controller = rig.controller();
        controller.submit('sunset');
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.results);
        final done = controller.generation;

        controller.submit('sunset');
        await wait(tester);
        expect(rig.searches, hasLength(2), reason: 'after it completed');
        expect(controller.generation, greaterThan(done));

        rig.answer = (_) async => searchProblem(503, 'unavailable');
        controller.submit('moon');
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.failed);
        final failed = controller.generation;
        final asked = rig.searches.length;

        controller.submit('moon');
        await wait(tester);
        expect(rig.searches.length, asked + 1, reason: 'after it failed');
        expect(controller.generation, greaterThan(failed));
      },
    );

    testWidgets(
      'photos_search_a_rerun_after_clearing_runs_the_retained_query_once_even_if_it_was_loading',
      (tester) async {
        await open(tester);
        delayed();
        final controller = rig.controller();
        controller.submit('sunset');
        await wait(tester);
        expect(controller.phase, PhotosSearchPhase.loading);
        final before = controller.generation;

        controller.clearResults();
        expect(controller.generation, greaterThan(before));
        expect(controller.retainedQuery, 'sunset');
        controller.rerun();
        await wait(tester);

        expect(
          rig.searches,
          hasLength(2),
          reason: 'the retained query runs again',
        );
        expect(rig.searches.last.url.queryParameters['cursor'], isNull);
        expect(controller.phase, PhotosSearchPhase.loading);
        controller.rerun();
        await wait(tester);
        expect(
          rig.searches,
          hasLength(2),
          reason: 'once: nothing is retained now',
        );
      },
    );

    testWidgets(
      'photos_search_a_held_submit_is_not_taken_for_a_repeat_and_still_sends_nothing',
      (tester) async {
        await open(tester);
        var now = DateTime(2030, 1, 1, 15);
        final controller = rig.controller(now: () => now);
        final gate = Completer<void>();
        rig.answer = (request) async {
          if (request.url.queryParameters['query'] == 'sunset') {
            return searchProblem(
              429,
              'rate-limited',
              headers: {'retry-after': '60'},
            );
          }
          await gate.future;
          return searchPage(0, 3);
        };
        controller.submit('sunset');
        await wait(tester);
        controller.submit('moon');
        await wait(tester);
        expect(rig.searches, hasLength(2));
        final generation = controller.generation;

        controller.submit('sunset');
        await wait(tester);

        expect(rig.searches, hasLength(2), reason: 'held: nothing is sent');
        expect(controller.generation, generation, reason: 'moon is untouched');
        expect(controller.phase, PhotosSearchPhase.loading);
        gate.complete();
        await wait(tester);
        expect(controller.query, 'moon');
        expect(controller.hits, hasLength(3));
        now = now.add(const Duration(minutes: 5));
      },
    );
  });

  group('on the screen', () {
    testWidgets(
      'photos_search_repeated_enter_on_the_screen_while_loading_renders_the_original_answer_and_moves_nothing',
      (tester) async {
        await open(tester);
        delayed();
        await enterOnly(tester, 'sunset');
        await wait(tester);
        await tester.pump();
        expect(rig.searches, hasLength(1));
        final generation = rig.generationSeen;
        final focus = FocusManager.instance.primaryFocus;
        expect(find.text('Searching'), findsOneWidget);

        await enterOnly(tester, 'sunset');
        await enterOnly(tester, ' sunset ');
        await wait(tester);
        await tester.pump();

        expect(rig.searches, hasLength(1), reason: 'one request');
        expect(rig.generationSeen, generation, reason: 'the same generation');
        expect(find.text('Searching'), findsOneWidget);
        expect(
          FocusManager.instance.primaryFocus,
          focus,
          reason: 'focus is not moved',
        );

        gates.single.complete();
        await rig.settle();
        expect(find.byType(StubeMediaTile), findsNWidgets(3));
        expect(
          rig.searches,
          hasLength(1),
          reason: 'the original request, not a restart',
        );
      },
    );

    testWidgets(
      'photos_search_repeated_enter_on_the_screen_after_the_results_arrived_searches_again',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        await rig.submit('sunset');

        expect(rig.searches, hasLength(2), reason: 'a normal new submit');
        expect(find.byType(StubeMediaGrid), findsOneWidget);
      },
    );
  });
}

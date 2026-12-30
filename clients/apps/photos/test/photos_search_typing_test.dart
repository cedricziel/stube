// Search while typing (photos-online-search, "Search sends a typed query after a pause"): the text
// is sent 200 ms after the last edit, from two characters; a replaced request is closed on the
// wire; the previous results stay while a typed query loads; a wait the server asks for stays
// quiet while typing; Enter still searches at once.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/search_rig.dart';

/// A transport that answers each request when the test opens its gate, and closes a request the
/// client aborts, as a real connection is closed.
class _Wire extends http.BaseClient {
  final requests = <Uri>[];
  final aborted = <Uri>[];
  final _gates = <Uri, List<Completer<http.Response>>>{};

  /// Every search sent, as the text asked for.
  List<String> get asked => [
    for (final url in requests)
      if (url.path == '/api/v1/search' && url.queryParameters['cursor'] == null)
        url.queryParameters['query']!,
  ];

  int get modules =>
      requests.where((url) => url.path == '/api/v1/household/modules').length;

  /// The gate of the next unanswered request for [text].
  Completer<http.Response> gate(String text) =>
      _gates[_key(text)]!.firstWhere((gate) => !gate.isCompleted);

  static Uri _key(String text) => Uri(
    path: '/api/v1/search',
    queryParameters: {'query': text, 'type': 'photos/asset'},
  );

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final url = request.url;
    if (url.path == photosStatusPath) {
      return http.StreamedResponse(const Stream.empty(), 404);
    }
    requests.add(url);
    final Future<http.Response> answer;
    if (url.path == '/api/v1/search') {
      final gate = Completer<http.Response>();
      (_gates[_key(url.queryParameters['query']!)] ??= []).add(gate);
      answer = gate.future;
    } else {
      answer = Future.value(searchModules(photosEnabled: true));
    }
    final trigger = request is http.Abortable ? request.abortTrigger : null;
    final first = await Future.any<Object>([
      answer,
      if (trigger != null) trigger.then((_) => 'aborted'),
    ]);
    if (first == 'aborted') {
      aborted.add(url);
      throw http.RequestAbortedException(url);
    }
    final response = first as http.Response;
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
    );
  }
}

void main() {
  late SearchRig rig;
  late _Wire wire;
  late PhotosSearchController controller;
  var elapsed = Duration.zero;
  final start = DateTime.utc(2026, 12, 26, 9);
  DateTime now() => start.add(elapsed);

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    wire = _Wire();
    elapsed = Duration.zero;
    late final PhotosSearchController made;
    made = controller = PhotosSearchController(
      client: PhotosSearchClient(
        session: rig.session,
        httpClient: wire,
        isCurrent: () => rig.current,
        searchGeneration: () => made.generation,
        snapshot: () => rig.snapshot,
      ),
      now: now,
    );
    addTearDown(controller.dispose);
  }

  /// Moves the clock and the timers on by [by], then lets answered requests complete.
  Future<void> tick(WidgetTester tester, Duration by) async {
    elapsed += by;
    await tester.pump(by);
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
  }

  const pause = Duration(milliseconds: 200);

  /// Answers the oldest unanswered request for [text] with the synthetic photos [from] to [to].
  Future<void> answer(
    WidgetTester tester,
    String text,
    int from,
    int to,
  ) async {
    wire.gate(text).complete(searchPage(from, to));
    await tick(tester, Duration.zero);
  }

  group('a typed query', () {
    testWidgets(
      'photos_search_typing_sends_one_request_200ms_after_the_last_edit',
      (tester) async {
        await open(tester);
        controller.typing('su');
        await tick(tester, const Duration(milliseconds: 100));
        controller.typing('sun');
        await tick(tester, const Duration(milliseconds: 150));
        expect(wire.asked, isEmpty, reason: '200 ms are not over for "sun"');
        await tick(tester, const Duration(milliseconds: 60));
        expect(wire.asked, ['sun']);
        expect(controller.phase, PhotosSearchPhase.loading);
        await answer(tester, 'sun', 0, 3);
        expect(controller.phase, PhotosSearchPhase.results);
        expect(controller.query, 'sun');
        expect(controller.hits, hasLength(3));
      },
    );

    testWidgets('photos_search_typing_under_two_characters_sends_nothing', (
      tester,
    ) async {
      await open(tester);
      controller
        ..typing('s')
        ..typing('  s ');
      await tick(tester, const Duration(seconds: 1));
      expect(wire.requests, isEmpty);
      expect(controller.phase, PhotosSearchPhase.idle);
    });

    testWidgets('photos_search_typing_unchanged_text_sends_nothing', (
      tester,
    ) async {
      await open(tester);
      controller.typing('sun');
      await tick(tester, pause);
      await answer(tester, 'sun', 0, 3);
      controller
        ..typing('sun')
        ..typing(' sun ');
      await tick(tester, const Duration(seconds: 1));
      expect(wire.asked, ['sun']);
      expect(controller.phase, PhotosSearchPhase.results);
      expect(controller.hits, hasLength(3));
    });

    testWidgets(
      'photos_search_typing_while_loading_the_same_text_keeps_the_one_request',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        controller.typing('sun');
        await tick(tester, const Duration(seconds: 1));
        expect(wire.asked, ['sun']);
        expect(wire.aborted, isEmpty);
      },
    );

    testWidgets(
      'photos_search_the_previous_results_stay_while_the_typed_query_loads_and_then_go',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        await answer(tester, 'sun', 0, 3);
        final shown = controller.generation;

        controller.typing('sunset');
        await tick(tester, pause);
        expect(wire.asked, ['sun', 'sunset']);
        expect(controller.phase, PhotosSearchPhase.results);
        expect(controller.query, 'sun', reason: 'the results are still sun');
        expect(controller.pendingQuery, 'sunset');
        expect(controller.hits, hasLength(3));
        expect(
          controller.generation,
          shown,
          reason: 'the results on screen did not change yet',
        );

        await answer(tester, 'sunset', 10, 12);
        expect(controller.pendingQuery, isNull);
        expect(controller.query, 'sunset');
        expect(controller.hits.map((hit) => hit.title), [
          'Photo 10',
          'Photo 11',
        ]);
        expect(controller.generation, isNot(shown));
      },
    );

    testWidgets(
      'photos_search_an_empty_answer_to_a_typed_query_replaces_the_old_results',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        await answer(tester, 'sun', 0, 3);
        controller.typing('sunx');
        await tick(tester, pause);
        await answer(tester, 'sunx', 0, 0);
        expect(controller.phase, PhotosSearchPhase.noMatches);
        expect(controller.hits, isEmpty);
        expect(controller.pendingQuery, isNull);
      },
    );

    testWidgets(
      'photos_search_a_replaced_request_is_closed_on_the_wire_and_its_late_answer_is_dropped',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        expect(wire.asked, ['sun']);

        controller.typing('suns');
        await tick(tester, pause);
        expect(wire.asked, ['sun', 'suns']);
        expect(wire.aborted.map((url) => url.queryParameters['query']), [
          'sun',
        ], reason: 'the replaced request was closed, not only ignored');

        // Even a transport that answers an old request late shows nothing of it.
        await answer(tester, 'suns', 20, 22);
        expect(controller.query, 'suns');
        expect(controller.hits, hasLength(2));
      },
    );

    testWidgets(
      'photos_search_going_under_two_characters_clears_the_results_at_once_and_closes_the_request',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        await answer(tester, 'sun', 0, 3);

        controller.typing('sunset');
        await tick(tester, pause);
        expect(controller.pendingQuery, 'sunset');

        controller.typing('s');
        expect(controller.phase, PhotosSearchPhase.idle, reason: 'at once');
        expect(controller.hits, isEmpty);
        expect(controller.pendingQuery, isNull);
        await tick(tester, const Duration(seconds: 1));
        expect(wire.aborted.map((url) => url.queryParameters['query']), [
          'sunset',
        ]);
        expect(wire.asked, ['sun', 'sunset'], reason: 'nothing more was sent');

        controller.typing('');
        expect(controller.phase, PhotosSearchPhase.idle);
      },
    );

    testWidgets(
      'photos_search_clearing_the_field_before_the_pause_sends_nothing',
      (tester) async {
        await open(tester);
        controller
          ..typing('sunset')
          ..typing('');
        await tick(tester, const Duration(seconds: 1));
        expect(wire.requests, isEmpty);
      },
    );

    testWidgets(
      'photos_search_enter_sends_at_once_and_the_pause_adds_nothing',
      (tester) async {
        await open(tester);
        controller.typing('sunset');
        controller.submit('sunset');
        await tick(tester, Duration.zero);
        expect(wire.asked, ['sunset'], reason: 'no wait for Enter');
        await tick(tester, const Duration(seconds: 1));
        expect(wire.asked, ['sunset'], reason: 'the typing timer is gone');
      },
    );

    testWidgets(
      'photos_search_losing_confirmation_stops_a_typed_query_that_was_waiting',
      (tester) async {
        await open(tester);
        controller.typing('sunset');
        controller.clearResults();
        await tick(tester, const Duration(seconds: 1));
        expect(wire.requests, isEmpty);
      },
    );
  });

  group('a wait the server asks for', () {
    http.Response limited(int seconds) => searchProblem(
      429,
      'rate-limited',
      headers: {'retry-after': '$seconds'},
    );

    testWidgets(
      'photos_search_a_429_while_typing_is_quiet_keeps_the_results_and_sends_the_latest_text_after_the_wait',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        await answer(tester, 'sun', 0, 3);

        controller.typing('sunset');
        await tick(tester, pause);
        wire.gate('sunset').complete(limited(5));
        await tick(tester, Duration.zero);

        expect(controller.phase, PhotosSearchPhase.results, reason: 'quiet');
        expect(controller.failure, isNull);
        expect(controller.hits, hasLength(3));
        expect(controller.query, 'sun');

        // More typing during the wait sends nothing, and only the latest text goes after it.
        controller.typing('sunsets');
        await tick(tester, const Duration(seconds: 3));
        controller.typing('sunsets!');
        await tick(tester, const Duration(seconds: 1));
        expect(wire.asked, ['sun', 'sunset'], reason: 'honours Retry-After');
        await tick(tester, const Duration(milliseconds: 1100));
        expect(wire.asked, ['sun', 'sunset', 'sunsets!']);
        await answer(tester, 'sunsets!', 30, 31);
        expect(controller.query, 'sunsets!');
        expect(controller.phase, PhotosSearchPhase.results);
      },
    );

    testWidgets(
      'photos_search_a_429_without_a_retry_after_waits_two_seconds_quietly',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        wire.gate('sun').complete(searchProblem(429, 'rate-limited'));
        await tick(tester, Duration.zero);
        expect(controller.phase, PhotosSearchPhase.loading);
        expect(controller.failure, isNull);
        await tick(tester, const Duration(seconds: 1));
        expect(wire.asked, ['sun']);
        await tick(tester, const Duration(milliseconds: 1100));
        expect(wire.asked, ['sun', 'sun']);
      },
    );

    testWidgets(
      'photos_search_enter_during_the_wait_shows_it_and_sends_nothing_before_it_is_over',
      (tester) async {
        await open(tester);
        controller.typing('sun');
        await tick(tester, pause);
        await answer(tester, 'sun', 0, 3);
        controller.typing('sunset');
        await tick(tester, pause);
        wire.gate('sunset').complete(limited(30));
        await tick(tester, Duration.zero);

        controller.submit('sunset');
        expect(controller.phase, PhotosSearchPhase.failed);
        expect(controller.failure?.kind, PhotosSearchFailureKind.rateLimited);
        expect(controller.failure?.retryAfter, const Duration(seconds: 30));
        expect(wire.asked, ['sun', 'sunset']);

        controller.retry();
        await tick(tester, const Duration(seconds: 10));
        expect(wire.asked, ['sun', 'sunset'], reason: 'Retry waits too');
      },
    );

    testWidgets('photos_search_the_fourth_wait_in_a_row_is_shown', (
      tester,
    ) async {
      await open(tester);
      controller.typing('sun');
      await tick(tester, pause);
      for (var i = 0; i < PhotosSearchController.maxQuietWaits; i++) {
        wire.gate('sun').complete(limited(1));
        await tick(tester, Duration.zero);
        expect(controller.failure, isNull, reason: 'wait ${i + 1} is quiet');
        await tick(tester, const Duration(milliseconds: 1100));
      }
      wire.gate('sun').complete(limited(1));
      await tick(tester, Duration.zero);
      expect(controller.phase, PhotosSearchPhase.failed);
      expect(controller.failure?.kind, PhotosSearchFailureKind.rateLimited);
    });

    testWidgets('photos_search_an_unrelated_failure_while_typing_is_shown', (
      tester,
    ) async {
      await open(tester);
      controller.typing('sun');
      await tick(tester, pause);
      await answer(tester, 'sun', 0, 3);
      controller.typing('sunset');
      await tick(tester, pause);
      wire.gate('sunset').complete(searchProblem(503, 'unavailable'));
      await tick(tester, Duration.zero);
      expect(controller.phase, PhotosSearchPhase.failed);
      expect(
        controller.hits,
        isEmpty,
        reason: 'old results do not stay on a failure',
      );
      expect(controller.pendingQuery, isNull);
    });
  });

  group('the household probe of an empty answer', () {
    testWidgets(
      'photos_search_typing_asks_whether_photos_is_on_once_and_enter_asks_again',
      (tester) async {
        await open(tester);
        controller.typing('zebra');
        await tick(tester, pause);
        await answer(tester, 'zebra', 0, 0);
        expect(controller.phase, PhotosSearchPhase.noMatches);
        expect(wire.modules, 1);

        controller.typing('zebras');
        await tick(tester, pause);
        await answer(tester, 'zebras', 0, 0);
        expect(controller.phase, PhotosSearchPhase.noMatches);
        expect(wire.modules, 1, reason: 'known on, not asked again');

        controller.submit('zebras!');
        await tick(tester, Duration.zero);
        await answer(tester, 'zebras!', 0, 0);
        expect(wire.modules, 2, reason: 'Enter asks again');
      },
    );

    testWidgets(
      'photos_search_a_photos_is_off_answer_is_never_kept_for_the_next_typed_query',
      (tester) async {
        await open(tester);
        final off = _Wire();
        wire = off;
        late final PhotosSearchController made;
        made = controller = PhotosSearchController(
          client: PhotosSearchClient(
            session: rig.session,
            httpClient: _OffWire(off),
            isCurrent: () => rig.current,
            searchGeneration: () => made.generation,
            snapshot: () => rig.snapshot,
          ),
          now: now,
        );
        addTearDown(controller.dispose);
        controller.typing('zebra');
        await tick(tester, pause);
        await answer(tester, 'zebra', 0, 0);
        expect(controller.phase, PhotosSearchPhase.disabled);
        controller.typing('zebras');
        await tick(tester, pause);
        await answer(tester, 'zebras', 0, 0);
        expect(off.modules, 2, reason: 'asked again: only "on" is kept');
      },
    );
  });
}

/// Answers the household probe as Photos being off.
class _OffWire extends http.BaseClient {
  _OffWire(this._inner);

  final _Wire _inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (request.url.path == '/api/v1/household/modules') {
      _inner.requests.add(request.url);
      final response = searchModules(photosEnabled: false);
      return http.StreamedResponse(
        Stream.value(response.bodyBytes),
        response.statusCode,
        headers: response.headers,
      );
    }
    return _inner.send(request);
  }
}

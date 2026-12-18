// A 200 whose JSON parses but has the wrong shape (photos-online-search group 7, task 7.2): the
// person gets the scoped, retryable failure of the one request that received it, never an idle
// screen, a lost result or a paging loop, and an error that is not a failure of the request is
// reported instead of swallowed.

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/photos_search_screen.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

const _modulesPath = '/api/v1/household/modules';

http.Response _wrongShape([Object body = const {'items': 'nope'}]) =>
    http.Response(
      jsonEncode(body),
      200,
      headers: {'content-type': 'application/json'},
    );

void main() {
  late SearchRig rig;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    await rig.pump(now: DateTime.now);
  }

  final scoped = find.text('Something went wrong');

  Future<void> scrollToEnd(WidgetTester tester) async {
    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
    await rig.settle();
  }

  testWidgets(
    'photos_search_a_wrong_shape_first_page_is_a_scoped_generic_retryable_failure',
    (tester) async {
      await open(tester);
      rig.answer = (_) async => _wrongShape();
      await rig.submit('sunset');

      expect(scoped, findsOneWidget, reason: 'never a silent idle');
      expect(find.text('Retry'), findsOneWidget);
      expect(find.byType(StubeMediaGrid), findsNothing);
      for (var i = 0; i < 3; i++) {
        await tester.pump(const Duration(seconds: 1));
      }
      await rig.settle();
      expect(rig.searches, hasLength(1), reason: 'nothing re-asks by itself');

      rig.answer = (_) async => searchPage(0, 3);
      await tester.tap(find.text('Retry'));
      await rig.settle();
      expect(rig.searches, hasLength(2));
      expect(find.byType(StubeMediaGrid), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
    },
  );

  testWidgets(
    'photos_search_a_wrong_shape_continuation_keeps_hits_and_cursor_and_never_auto_retries',
    (tester) async {
      await open(tester);
      rig.thumbnail = (_) async => http.Response('', 404);
      var second = 0;
      rig.answer = (request) async {
        if (request.url.queryParameters['cursor'] == null) {
          return searchPage(0, 90, next: 'sealed-1');
        }
        second++;
        return second == 1 ? _wrongShape() : searchPage(90, 95);
      };
      await rig.submit('sunset');
      await scrollToEnd(tester);

      expect(rig.searches, hasLength(2));
      expect(find.byType(StubeMediaGrid), findsOneWidget, reason: 'hits stay');
      expect(scoped, findsOneWidget, reason: 'the failure is the page\'s');
      expect(find.text('Retry'), findsOneWidget);

      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -9000));
      await rig.settle();
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, 9000));
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -9000));
      await rig.settle();
      expect(rig.searches, hasLength(2), reason: 'no auto-fetch loop');

      await tester.tap(find.text('Retry'));
      await rig.settle();
      expect(rig.searches.map((r) => r.url.queryParameters['cursor']), [
        null,
        'sealed-1',
        'sealed-1',
      ], reason: 'only that page again, with the same cursor');
      expect(find.text('Retry'), findsNothing);
      expect(scoped, findsNothing);
    },
  );

  testWidgets('photos_search_a_wrong_shape_probe_retries_only_the_probe', (
    tester,
  ) async {
    await open(tester);
    var probes = 0;
    rig.answer = (request) async {
      if (request.url.path == _modulesPath) {
        probes++;
        return probes == 1 ? _wrongShape() : searchModules(photosEnabled: true);
      }
      return searchPage(0, 0);
    };
    await rig.submit('zebra');
    expect(scoped, findsOneWidget);
    expect(find.text('Retry'), findsOneWidget);
    await rig.settle();
    expect((rig.searches.length, probes), (1, 1), reason: 'no loop');

    await tester.tap(find.text('Retry'));
    await rig.settle();
    expect(rig.searches, hasLength(1), reason: 'the search is never resent');
    expect(probes, 2);
    expect(find.text(photosSearchEmptyTitle), findsOneWidget);
  });

  testWidgets(
    'photos_search_an_unrelated_programming_error_is_reported_and_still_leaves_a_retry_not_a_loop',
    (tester) async {
      await open(tester);
      rig.thumbnail = (_) async => http.Response('', 404);

      // The first page.
      rig.answer = (_) async => throw ArgumentError('programming');
      await rig.submit('sunset');
      expect(tester.takeException(), isA<ArgumentError>());
      expect(find.text('Retry'), findsOneWidget);

      // A continuation page.
      var second = 0;
      rig.answer = (request) async {
        if (request.url.queryParameters['cursor'] == null) {
          return searchPage(0, 90, next: 'sealed-1');
        }
        second++;
        throw UnsupportedError('programming $second');
      };
      await tester.tap(find.text('Retry'));
      await rig.settle();
      await scrollToEnd(tester);
      expect(tester.takeException(), isA<UnsupportedError>());
      expect(find.byType(StubeMediaGrid), findsOneWidget);
      expect(find.text('Retry'), findsOneWidget);
      final asked = rig.searches.length;
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -9000));
      await rig.settle();
      expect(rig.searches, hasLength(asked), reason: 'no paging loop');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'photos_search_stale_support_lost_and_auth_failures_stay_distinct_from_a_decode_failure',
    (tester) async {
      await open(tester);
      rig.answer = (_) async => searchProblem(403, 'forbidden');
      await rig.submit('sunset');
      expect(find.text('Synthetic forbidden'), findsOneWidget);
      expect(scoped, findsNothing, reason: 'denied is not generic');
      expect(find.text('Retry'), findsNothing);
      expect(tester.takeException(), isNull);

      rig.answer = (_) async => searchProblem(401, 'unauthenticated');
      await rig.submit(
        'sunset again',
        until: find.text('Sign in again to search'),
      );
      expect(find.text('Sign in again to search'), findsOneWidget);
      expect(scoped, findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
}

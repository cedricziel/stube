// Thumbnail failures and text scale on the search screen (photos-online-search group 7, task 7.3):
// a typed refusal removes only its tile, a lost session never signs out from a tile, a late body
// after a clear is dropped, and every state reads at text scale 2.0 in Day and Evening, wide and
// compact.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_search_controller.dart';
import 'package:photos/photos_search_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;

  Future<void> open(
    WidgetTester tester, {
    double textScale = 1,
    ThemeData? theme,
    Size size = const Size(390, 844),
  }) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    await rig.pump(textScale: textScale, theme: theme, size: size);
  }

  Finder tile(int n) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
  );

  Iterable<http.Request> thumbsOf(int n) =>
      rig.thumbs.where((r) => r.url.path.contains(searchAssetUuid(n)));

  group('thumbnail failures', () {
    testWidgets('photos_search_thumbnail_forbidden_removes_only_asset', (
      tester,
    ) async {
      await open(tester);
      rig.thumbnail = (request) async =>
          request.url.path.contains(searchAssetUuid(1))
          ? searchProblem(403, 'forbidden')
          : http.Response.bytes(searchPng, 200);
      await rig.submit('sunset');

      expect(tile(1), findsNothing, reason: 'a typed refusal removes the tile');
      expect(tile(0), findsOneWidget);
      expect(tile(2), findsOneWidget);
      expect(thumbsOf(1), hasLength(1), reason: 'never asked again');
      expect(rig.reauthentications, 0);
      expect(rig.searches, hasLength(1), reason: 'no new search');
    });

    testWidgets(
      'photos_search_thumbnail_not_found_removes_only_asset_and_evicts_image',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(2))
            ? searchProblem(404, 'not-found')
            : http.Response.bytes(searchPng, 200);
        await rig.submit('sunset');

        expect(tile(2), findsNothing);
        expect(tile(0), findsOneWidget);
        expect(tile(1), findsOneWidget);
        expect(thumbsOf(2), hasLength(1));
        // Repeated frames never bring it back or ask again.
        await rig.settle();
        expect(tile(2), findsNothing);
        expect(thumbsOf(2), hasLength(1));
      },
    );

    testWidgets(
      'photos_search_thumbnail_derivative_unavailable_keeps_the_tile_with_retry',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(503, 'derivative-unavailable')
            : http.Response.bytes(searchPng, 200);
        await rig.submit('sunset');

        expect(tile(1), findsOneWidget);
        expect(tester.widget<StubeMediaTile>(tile(1)).item.failed, isTrue);
        await tester.tap(tile(1));
        await rig.settle();
        expect(thumbsOf(1), hasLength(2), reason: 'one deliberate retry');
        await rig.settle();
        expect(thumbsOf(1), hasLength(2), reason: 'no loop of its own');
        expect(rig.reauthentications, 0);
      },
    );

    testWidgets(
      'photos_search_unauthenticated_thumbnail_clears_without_signing_out',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(1))
            ? searchProblem(401, 'unauthenticated')
            : http.Response.bytes(searchPng, 200);
        await rig.submit('sunset', until: find.text('Sign in again to search'));

        expect(find.text('Sign in again to search'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(
          rig.reauthentications,
          0,
          reason:
              'the tile only asks the person; the sign-in is theirs to start',
        );
        final asked = thumbsOf(1).length;
        await rig.settle();
        expect(thumbsOf(1), hasLength(asked), reason: 'no retry loop');
        expect(rig.searches, hasLength(1), reason: 'the query is not replayed');
      },
    );

    testWidgets(
      'photos_search_a_thumbnail_401_that_arrives_after_a_new_query_is_ignored_and_the_new_results_stay',
      (tester) async {
        await open(tester);
        final late = Completer<http.Response>();
        rig.thumbnail = (request) =>
            request.url.path.contains(searchAssetUuid(1))
            ? late.future
            : Future.value(http.Response.bytes(searchPng, 200));
        rig.answer = (request) async =>
            request.url.queryParameters['query'] == 'sunset'
            ? searchPage(0, 3)
            : searchPage(10, 12);
        await rig.submit('sunset');
        expect(tile(1), findsOneWidget);
        await rig.submit('beach');
        expect(tile(10), findsOneWidget);

        late.complete(searchProblem(401, 'unauthenticated'));
        await rig.settle();

        expect(find.text('Sign in again to search'), findsNothing);
        expect(tile(10), findsOneWidget, reason: 'the new results stay');
        expect(tile(11), findsOneWidget);
        expect(rig.reauthentications, 0);
        expect(rig.searches, hasLength(2));
      },
    );

    testWidgets(
      'photos_search_a_thumbnail_401_of_the_current_search_still_asks_the_person_to_sign_in',
      (tester) async {
        await open(tester);
        rig.thumbnail = (request) async =>
            request.url.path.contains(searchAssetUuid(10))
            ? searchProblem(401, 'unauthenticated')
            : http.Response.bytes(searchPng, 200);
        rig.answer = (request) async =>
            request.url.queryParameters['query'] == 'sunset'
            ? searchPage(0, 3)
            : searchPage(10, 12);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        await rig.submit('beach', until: find.text('Sign in again to search'));

        expect(find.text('Sign in again to search'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(
          rig.reauthentications,
          0,
          reason: 'the person signs in; nothing signs out',
        );
      },
    );

    testWidgets(
      'photos_search_the_controller_ignores_a_reauthentication_of_an_older_generation',
      (tester) async {
        await open(tester);
        rig.answer = (request) async =>
            request.url.queryParameters['query'] == 'sunset'
            ? searchPage(0, 3)
            : searchPage(10, 12);
        final controller = rig.controller();
        Future<void> pause() => tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 50)),
        );
        controller.submit('sunset');
        await pause();
        final older = controller.generation;
        controller.submit('beach');
        await pause();
        expect(controller.phase, PhotosSearchPhase.results);
        expect(controller.hits, hasLength(2));

        controller.requireReauthentication(older);

        expect(
          controller.phase,
          PhotosSearchPhase.results,
          reason: 'the older image is ignored',
        );
        expect(controller.hits, hasLength(2));
        controller.requireReauthentication(controller.generation);
        expect(
          controller.phase,
          PhotosSearchPhase.reauthenticate,
          reason: 'the current one is not',
        );
        expect(controller.hits, isEmpty);
      },
    );

    testWidgets('photos_search_late_thumbnail_body_after_clear_is_discarded', (
      tester,
    ) async {
      await open(tester);
      final late = Completer<http.Response>();
      rig.thumbnail = (request) => request.url.path.contains(searchAssetUuid(0))
          ? late.future
          : Future.value(http.Response.bytes(searchPng, 200));
      await rig.submit('sunset');
      expect(find.byType(StubeMediaGrid), findsOneWidget);

      // Search is cleared (the server stops confirming it) while one body is still in flight.
      rig.publish(
        DiscoverySnapshot(
          identity: rig.identity,
          generation: 3,
          status: DiscoveryStatus.pending,
        ),
      );
      await rig.settle();
      expect(find.byType(StubeMediaGrid), findsNothing);

      late.complete(http.Response.bytes(searchPng, 200));
      await rig.settle();
      expect(
        find.byType(StubeMediaGrid),
        findsNothing,
        reason: 'a body for results that are gone shows nothing',
      );
      expect(tester.takeException(), isNull);
      expect(rig.searches, hasLength(1));
    });
  });

  group('text scale 2.0 and compact', () {
    final themes = <String, ThemeData Function()>{
      'day': StubeTheme.light,
      'evening': StubeTheme.dark,
    };
    final sizes = <String, Size>{
      'wide': const Size(390, 844),
      'compact': const Size(320, 568),
    };

    Future<void> idle(WidgetTester tester) async {}

    Future<void> results(WidgetTester tester) => rig.submit('sunset');

    Future<void> noMatches(WidgetTester tester) async {
      rig.answer = (_) async => searchPage(0, 0);
      await rig.submit('zebra');
    }

    Future<void> cannotConfirm(WidgetTester tester) async {
      rig.gate.apply(
        rig.gate.begin(),
        DiscoveryResult(
          searchConfirmed(rig.identity),
          2,
          heldUntil: DateTime.now().add(const Duration(minutes: 5)),
        ),
        listed: true,
      );
      await tester.pump();
    }

    Future<void> denied(WidgetTester tester) async {
      rig.answer = (_) async => searchProblem(403, 'forbidden');
      await rig.submit('sunset');
    }

    final states = <String, Future<void> Function(WidgetTester)>{
      'idle': idle,
      'results': results,
      'no_matches': noMatches,
      'held_cannot_confirm': cannotConfirm,
      'denied': denied,
    };

    for (final MapEntry(key: themeName, value: theme) in themes.entries) {
      for (final MapEntry(key: sizeName, value: size) in sizes.entries) {
        for (final MapEntry(key: stateName, value: arrange) in states.entries) {
          testWidgets(
            'photos_search_${stateName}_reads_at_text_scale_2_in_${themeName}_$sizeName',
            (tester) async {
              final handle = tester.ensureSemantics();
              await open(tester, textScale: 2, theme: theme(), size: size);
              await arrange(tester);

              final ex = tester.takeException();
              expect(ex, isNull, reason: 'no overflow or layout error');
              expect(find.byType(PhotosSearchScreen), findsOneWidget);
              final field = find.byType(TextField);
              expect(field, findsOneWidget);
              expect(
                tester.getRect(field).right,
                lessThanOrEqualTo(size.width),
                reason: 'the field stays on the screen',
              );
              await expectLater(tester, meetsGuideline(textContrastGuideline));
              await expectLater(
                tester,
                meetsGuideline(androidTapTargetGuideline),
              );
              await expectLater(
                tester,
                meetsGuideline(labeledTapTargetGuideline),
              );
              handle.dispose();
            },
          );
        }
      }
    }
  });
}

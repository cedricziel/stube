// What the screen drops, and when, as availability changes under it (photos-online-search group
// 7, task 7.3): another identity renders and announces nothing of the old one, a lost source ends a
// query in flight without a no-matches or a late render, and a foreground return starts over from
// page one at the top with nothing stale.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_search_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    await rig.pump(now: DateTime.now);
  }

  DiscoverySnapshot pending([int generation = 3]) => DiscoverySnapshot(
    identity: rig.identity,
    generation: generation,
    status: DiscoveryStatus.pending,
  );

  Finder tile(int n) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == searchAssetUuid(n),
  );

  String fieldText(WidgetTester tester) =>
      tester.widget<EditableText>(find.byType(EditableText)).controller.text;

  group('identity and support', () {
    testWidgets(
      'photos_search_identity_switch_renders_and_announces_nothing_from_the_old_identity',
      (tester) async {
        final semantics = tester.ensureSemantics();
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(tile(0), findsOneWidget);
        expect(find.bySemanticsLabel(RegExp('Photo 0')), findsOneWidget);
        tester.takeAnnouncements();

        // The coordinator now answers for another account.
        rig.publish(
          searchConfirmed(
            DiscoveryIdentity(
              origin: rig.identity.origin,
              accountKey: 'someone-else',
            ),
          ),
        );
        await rig.settle();

        expect(find.byType(StubeMediaGrid), findsNothing);
        expect(find.bySemanticsLabel(RegExp('Photo [0-9]')), findsNothing);
        expect(
          tester.takeAnnouncements(),
          isEmpty,
          reason: 'nothing is announced for the old identity',
        );
        expect(find.text(photosSearchEmptyTitle), findsNothing);
        expect(rig.searches, hasLength(1), reason: 'and nothing is sent');
        semantics.dispose();
      },
    );

    testWidgets(
      'photos_search_refresh_removing_support_during_a_query_clears_without_no_matches_or_late_render',
      (tester) async {
        await open(tester);
        final gate = Completer<void>();
        rig.answer = (request) async {
          await gate.future;
          return searchPage(0, 3);
        };
        await tester.enterText(find.byType(TextField), 'sunset');
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await tester.pump();
        expect(find.text('Searching'), findsOneWidget);

        rig.publish(searchConfirmed(rig.identity, sources: const []));
        await rig.settle();
        expect(
          find.text("Search isn't available on this server right now"),
          findsOneWidget,
        );

        gate.complete();
        await rig.settle();

        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'no late render',
        );
        expect(tile(0), findsNothing);
        expect(
          find.text(photosSearchEmptyTitle),
          findsNothing,
          reason: 'never no matches',
        );
        expect(find.text('Searching'), findsNothing);
        expect(fieldText(tester), 'sunset');
        expect(rig.searches, hasLength(1));
      },
    );
  });

  group('a foreground return', () {
    testWidgets('photos_search_foreground_return_resets_paging_and_scroll', (
      tester,
    ) async {
      await open(tester);
      rig.thumbnail = (_) async => http.Response('', 404);
      rig.answer = (request) async =>
          request.url.queryParameters['cursor'] == null
          ? searchPage(0, 90, next: 'sealed-1')
          : searchPage(90, 95);
      await rig.submit('sunset');
      await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
      await rig.settle();
      double offset() => tester
          .state<ScrollableState>(
            find
                .descendant(
                  of: find.byType(StubeMediaGrid),
                  matching: find.byType(Scrollable),
                )
                .first,
          )
          .position
          .pixels;
      expect(
        offset(),
        greaterThan(0),
        reason: 'the precondition: scrolled down',
      );
      expect(rig.searches, hasLength(2), reason: 'and the next page was read');

      rig.publish(pending());
      await rig.settle();
      expect(find.byType(StubeMediaGrid), findsNothing);
      rig.publish(searchConfirmed(rig.identity));
      rig.foreground.add(null);
      await rig.settle();

      expect(rig.searches, hasLength(3));
      expect(
        rig.searches.last.url.queryParameters['cursor'],
        isNull,
        reason: 'page one',
      );
      expect(offset(), 0, reason: 'at the top');
      final shown = tester
          .widgetList<StubeMediaTile>(find.byType(StubeMediaTile))
          .length;
      expect(shown, lessThan(95), reason: 'only the first page is back');
      expect(tile(94), findsNothing);
    });

    testWidgets('photos_search_foreground_return_discards_stale', (
      tester,
    ) async {
      await open(tester);
      final late = Completer<void>();
      var asked = 0;
      rig.answer = (request) async {
        asked++;
        if (asked == 1) {
          await late.future;
          return searchPage(0, 3);
        }
        return searchPage(10, 12);
      };
      await tester.enterText(find.byType(TextField), 'sunset');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await tester.pump();
      expect(find.text('Searching'), findsOneWidget);

      rig.publish(pending());
      await rig.settle();
      rig.publish(searchConfirmed(rig.identity));
      rig.foreground.add(null);
      await rig.settle();
      expect(tile(10), findsOneWidget, reason: 'the rerun answered');

      late.complete();
      await rig.settle();

      expect(tile(0), findsNothing, reason: 'the late body is discarded');
      expect(tile(10), findsOneWidget);
      expect(tile(11), findsOneWidget);
      expect(rig.searches, hasLength(2));
    });

    testWidgets(
      'photos_search_foreground_revalidation_failure_keeps_cleared_state_with_retry',
      (tester) async {
        await open(tester);
        rig.thumbnail = (_) async => http.Response('', 404);
        await rig.submit('sunset');
        expect(find.byType(StubeMediaGrid), findsOneWidget);

        rig.publish(pending());
        await rig.settle();
        rig.publish(
          DiscoverySnapshot(
            identity: rig.identity,
            generation: 3,
            status: DiscoveryStatus.failed,
            failure: DiscoveryFailureReason.unreachable,
          ),
        );
        await rig.settle();

        expect(
          find.byType(StubeMediaGrid),
          findsNothing,
          reason: 'stays cleared',
        );
        expect(
          find.text("Can't check whether search is available"),
          findsOneWidget,
        );
        expect(find.text('Retry'), findsOneWidget);
        expect(find.text(photosSearchEmptyTitle), findsNothing);
        expect(fieldText(tester), 'sunset');
        expect(rig.searches, hasLength(1));
      },
    );
  });
}

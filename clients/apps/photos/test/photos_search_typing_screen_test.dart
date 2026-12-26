// Search while typing on the screen (photos-online-search): the field searches after a pause, the
// previous results stay under a progress bar while the next answer loads, and a screen reader is
// told once, without a number, when results settle.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';

void main() {
  late SearchRig rig;

  Future<void> open(WidgetTester tester) async {
    rig = await SearchRig.open(tester);
    addTearDown(() => tester.runAsync(rig.dispose));
    await rig.pump();
  }

  Future<void> type(WidgetTester tester, String text) =>
      tester.enterText(find.byType(TextField), text);

  testWidgets('photos_search_typing_shows_results_after_the_pause', (
    tester,
  ) async {
    await open(tester);
    await type(tester, 'sunset');
    expect(rig.searches, isEmpty);
    await rig.settle();
    expect(rig.searches, hasLength(1));
    expect(find.byType(StubeMediaTile), findsNWidgets(3));
    expect(find.text('Results for “sunset”'), findsOneWidget);
  });

  testWidgets(
    'photos_search_the_previous_results_stay_under_a_progress_bar_while_the_typed_text_loads',
    (tester) async {
      final semantics = tester.ensureSemantics();
      await open(tester);
      await rig.submit('sun');
      expect(find.byType(StubeMediaTile), findsNWidgets(3));

      final gate = Completer<http.Response>();
      rig.answer = (_) => gate.future;
      await type(tester, 'sunset');
      await rig.settle();
      expect(rig.searches, hasLength(2));
      expect(
        find.byType(StubeMediaTile),
        findsNWidgets(3),
        reason: 'they stay',
      );
      expect(find.text('Results for “sun”'), findsOneWidget);
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('Updating results')), findsOneWidget);
      expect(
        find.byType(StubeLoading),
        findsNothing,
        reason: 'no spinner page',
      );

      gate.complete(searchPage(5, 7));
      await rig.settle();
      expect(find.byType(LinearProgressIndicator), findsNothing);
      expect(find.byType(StubeMediaTile), findsNWidgets(2));
      expect(find.text('Results for “sunset”'), findsOneWidget);
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_search_going_under_two_characters_clears_the_results_at_once',
    (tester) async {
      await open(tester);
      await rig.submit('sun');
      await type(tester, 's');
      await tester.pump();
      expect(find.byType(StubeMediaTile), findsNothing);
      expect(find.text('Search your photos'), findsOneWidget);
      await rig.settle();
      expect(rig.searches, hasLength(1));
    },
  );

  testWidgets(
    'photos_search_a_screen_reader_hears_that_results_settled_once_and_no_number',
    (tester) async {
      final semantics = tester.ensureSemantics();
      await open(tester);
      await type(tester, 'sunset');
      await rig.settle();
      expect(find.bySemanticsLabel('Results for “sunset”'), findsOneWidget);
      expect(
        find.bySemanticsLabel(RegExp(r'\d+ (results|photos)')),
        findsNothing,
      );

      final gate = Completer<http.Response>();
      rig.answer = (_) => gate.future;
      await type(tester, 'sunsets');
      await rig.settle();
      expect(
        find.bySemanticsLabel('Results for “sunsets”'),
        findsNothing,
        reason: 'nothing is announced while the next answer is on its way',
      );
      gate.complete(searchPage(0, 2));
      await rig.settle();
      expect(find.bySemanticsLabel('Results for “sunsets”'), findsOneWidget);
      semantics.dispose();
    },
  );

  testWidgets(
    'photos_search_two_letters_that_match_nothing_suggest_a_whole_word_or_three_letters',
    (tester) async {
      await open(tester);
      rig.answer = (request) async => request.url.path == '/api/v1/search'
          ? searchPage(0, 0)
          : searchModules(photosEnabled: true);
      await type(tester, 'xq');
      await rig.settle();
      expect(
        find.text('Try a whole word or at least three letters.'),
        findsOneWidget,
      );
      await type(tester, 'xqz');
      await rig.settle();
      expect(find.text(photosSearchEmptyHint), findsOneWidget);
    },
  );
}

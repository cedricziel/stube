import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_edit_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/bundled_font.dart';

const EditReview original = (
  folder: 'folder-id',
  document: (
    id: 'file-id',
    name: 'Trip notes.txt',
    hash: 'baseline',
    version: 3,
  ),
  identity: 'inode',
  hash: 'draft',
);

void main() {
  setUpAll(loadBundledFont);
  late Completer<EditOutcome> result;
  late List<EditReview> sent;
  late ValueChanged<int> progress;
  late int stops, exits;
  setUp(() {
    sent = [];
    stops = exits = 0;
  });

  Future<void> open(
    WidgetTester tester, {
    EditReview review = original,
    String destination = 'Travel',
    double scale = 1,
    bool dark = false,
    StubeLanguage? language,
    String? full,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: dark ? StubeTheme.dark() : StubeTheme.light(),
        builder: (_, child) => StubeLanguageScope(
          language: language ?? StubeLanguage.english,
          child: child!,
        ),
        home: Builder(
          builder: (context) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(scale)),
            child:
                (language == null
                ? StubeUntranslated.new
                : StubeTranslated.new)(
                  child: MacEditPage(
                    consent: (
                      review: review,
                      destination: destination,
                      scope: (
                        account: 'alex',
                        household: 'home',
                        binding: 'dir',
                      ),
                    ),
                    send: (approved, report) {
                      sent.add(approved.review);
                      result = Completer();
                      progress = report;
                      return result.future;
                    },
                    stop: () => stops++,
                    fullScope: () => full,
                    close: () => exits++,
                  ),
                ),
          ),
        ),
      ),
    );
    await tester.pump();
  }

  for (final (language, stays) in [
    (StubeLanguage.german, 'Deine Änderung bleibt auf diesem Mac.'),
    (StubeLanguage.germanFormal, 'Ihre Änderung bleibt auf diesem Mac.'),
  ]) {
    testWidgets('sending_an_edit_is_in_german ${language.tag}', (tester) async {
      await open(tester, language: language);
      expect(find.text('Eigene Dateien / Travel'), findsOneWidget);
      expect(
        find.text('Ersetzt die Datei für alle, die sie öffnen dürfen.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Senden'));
      await tester.pump();
      progress(42);
      await tester.pump();
      expect(
        find.text('Wird gesendet … 42 Byte sind angekommen.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Anhalten'));
      await tester.pump();
      expect(find.textContaining(stays), findsOneWidget);
      expect(find.text('Schließen'), findsOneWidget);
    });
  }

  testWidgets('enter_defaults_to_cancel_without_consent', (tester) async {
    await open(tester);
    expect(find.text('Trip notes.txt'), findsOneWidget);
    expect(find.text('Home / Travel'), findsOneWidget);
    expect(
      find.text('Replaces the file for everyone with access.'),
      findsOneWidget,
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(exits, 1);
    expect(sent, isEmpty);
  });

  testWidgets('keyboard_send_progress_and_stop_do_not_claim_success', (
    tester,
  ) async {
    await open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(sent, [original]);
    progress(42);
    await tester.pump();
    expect(find.textContaining('42 bytes'), findsOneWidget);
    expect(find.text('Send'), findsNothing);
    await tester.tap(find.text('Stop'));
    await tester.pump();
    expect(stops, 1);
    result.complete(EditOutcome.verified);
    await tester.pumpAndSettle();
    expect(find.textContaining('could not confirm'), findsOneWidget);
    expect(find.text('Close'), findsOneWidget);
  });

  testWidgets('changed_identity_requires_fresh_consent', (tester) async {
    await open(tester);
    await tester.tap(find.text('Send'));
    await tester.pump();
    final changed = (
      folder: original.folder,
      document: original.document,
      identity: 'replacement',
      hash: original.hash,
    );
    await open(tester, review: changed);
    expect(stops, 1);
    result.complete(EditOutcome.verified);
    await tester.pumpAndSettle();
    expect(sent, [original]);
    expect(find.text('Send'), findsOneWidget);
    await tester.tap(find.text('Send'));
    await tester.pump();
    expect(sent, [original, changed]);
    await tester.pumpWidget(const SizedBox());
    expect(stops, 2);
  });

  testWidgets('a_new_destination_discards_keyboard_send_focus', (tester) async {
    await open(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    await open(tester, destination: 'Family');
    await tester.pumpAndSettle();
    expect(find.text('Home / Family'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(exits, 1);
    expect(sent, isEmpty);
  });

  for (final (outcome, words) in [
    (EditOutcome.verified, 'matches'),
    (EditOutcome.retained, 'could not confirm'),
    (EditOutcome.laterEdit, 'newer edit'),
    (EditOutcome.review, 'Review both'),
  ]) {
    testWidgets('reports_${outcome.name}_without_automatic_retry', (
      tester,
    ) async {
      await open(tester);
      await tester.tap(find.text('Send'));
      result.complete(outcome);
      await tester.pump();
      await tester.pumpAndSettle();
      expect(find.textContaining(words), findsOneWidget);
      expect(find.text('Send'), findsNothing);
      expect(sent, [original]);
    });
  }

  for (final (language, scope, words) in [
    (
      null,
      'household',
      "Your edit stays on this Mac. This household's storage is full. Ask a "
          'household admin for more space.',
    ),
    (
      null,
      null,
      'Your edit stays on this Mac. There is no space left for this upload. '
          'Ask a household admin.',
    ),
    (
      StubeLanguage.german,
      'instance',
      'Deine Änderung bleibt auf diesem Mac. ',
    ),
  ]) {
    testWidgets('an_edit_without_room_says_why ${language?.tag} $scope', (
      tester,
    ) async {
      await open(tester, language: language, full: scope);
      await tester.tap(find.text(language == null ? 'Send' : 'Senden'));
      result.complete(EditOutcome.noSpace);
      await tester.pumpAndSettle();
      expect(find.textContaining(words), findsOneWidget);
      expect(find.textContaining('could not confirm'), findsNothing);
    });
  }

  testWidgets('narrow_evening_at_double_text_keeps_accessible_actions', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 480);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await open(tester, dark: true, scale: 2);
    await tester.pumpAndSettle();
    final warning = find.text('Replaces the file for everyone with access.');
    final viewport = find.ancestor(
      of: warning,
      matching: find.byType(SingleChildScrollView),
    );
    expect(
      tester.getBottomLeft(warning).dy,
      lessThanOrEqualTo(tester.getBottomLeft(viewport).dy),
    );
    await open(
      tester,
      dark: true,
      scale: 2,
      destination: 'Family holiday documents',
      review: (
        folder: original.folder,
        identity: original.identity,
        hash: original.hash,
        document: (
          id: original.document.id,
          name: 'Family holiday itinerary and trip notes.txt',
          hash: original.document.hash,
          version: original.document.version,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.bySemanticsLabel('Send'), findsOneWidget);
    expect(find.bySemanticsLabel('Cancel'), findsOneWidget);
    expect(
      tester.getBottomLeft(warning).dy,
      greaterThan(tester.getBottomLeft(viewport).dy),
    );
    await tester.drag(viewport, const Offset(0, -600));
    await tester.pumpAndSettle();
    expect(
      tester.getBottomLeft(warning).dy,
      lessThanOrEqualTo(tester.getBottomLeft(viewport).dy),
    );
    expect(
      tester.getTopLeft(warning).dy,
      greaterThanOrEqualTo(tester.getTopLeft(viewport).dy),
    );
    expect(find.text('Send').hitTestable(), findsOneWidget);
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
    await tester.tap(find.text('Cancel'));
    expect(exits, 1);
    expect(sent, isEmpty);
  });
}

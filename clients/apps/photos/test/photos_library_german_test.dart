// The Library in German, with "du" and with "Sie": its list, filters, selection, menu and the
// question for a month, and why it shows no photos. None of it is left in English, on a small
// phone with large text too.

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/texts/library_words_de.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/german_screen.dart';
import 'support/library_capture_fixture.dart';

final _english = RegExp(
  r'\b(select|selected|deselect|retry|items?|photos?|open|share|add|save|next|all|favourites?|motion|minutes?|month|actions|library|loading|sign|yet)\b',
  caseSensitive: false,
);

void main() {
  late Phone phone;

  setUpAll(loadBundledFont);
  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    Future<void> open(WidgetTester tester, LibraryCapture capture) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final fixture = LibraryCaptureFixture(capture);
      addTearDown(fixture.client.close);
      await real(tester, phone.seed);
      await fixture.prepare(tester);
      await tester.pumpWidget(fixture.app(phone, language: language));
      final content = switch (capture) {
        LibraryCapture.empty => StubeEmptyState,
        LibraryCapture.error => StubeProblemView,
        _ => StubeMediaTile,
      };
      await settle(
        tester,
        done: () => find.byType(content).evaluate().isNotEmpty,
      );
    }

    /// Everything the Library shows or a screen reader says there, in German.
    void check(WidgetTester tester, {Finder? within}) {
      final part = within ?? find.byType(PhotosLibraryScreen);
      Iterable<T> all<T extends Widget>() => tester.widgetList<T>(
        find.descendant(of: part, matching: find.byType(T)),
      );
      final said = {
        for (final text in all<RichText>()) text.text.toPlainText(),
        for (final tip in all<Tooltip>()) ?tip.message,
        // What a picture says itself is left out: its tile says it.
        for (final node
            in find
                .descendant(of: part, matching: find.byType(Semantics))
                .evaluate())
          if (node.findAncestorWidgetOfExactType<StubeMediaTile>() == null)
            ?(node.widget as Semantics).properties.label,
      }.where((text) => text.trim().isNotEmpty).toList();
      expect(said, isNotEmpty);
      for (final text in said) {
        expect(text, isNot(matches(_english)));
        if (formal) expect(isInformalOrEnglish(text), isFalse, reason: text);
      }
    }

    testWidgets('the_library_is_in_${language.name}', (tester) async {
      await open(tester, LibraryCapture.library);
      expect(find.text('Alle'), findsOneWidget);
      expect(find.text('Favoriten'), findsOneWidget);
      expect(find.textContaining('Juli 2026'), findsWidgets);
      expect(find.text('8 Objekte'), findsOneWidget);
      check(tester);

      final tile = find.byType(StubeMediaTile).first;
      // The first screen shows the whole title and a part of the first photos.
      final title = find.descendant(
        of: find.byType(AppBar),
        matching: find.text('Mediathek'),
      );
      expect(
        tester.renderObject<RenderParagraph>(title).didExceedMaxLines,
        isFalse,
      );
      final bottom = tester.getRect(find.byType(NavigationBar)).top;
      expect(tester.getRect(tile).top, lessThan(bottom - 48));

      // The chips start where the title does.
      expect(
        tester.getRect(find.widgetWithText(ChoiceChip, 'Alle')).left,
        tester.getRect(title).left,
      );

      // The menu of one photo, then choosing it.
      await tester.ensureVisible(tile);
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(tile, buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      expect(find.text('Öffnen'), findsOneWidget);
      expect(find.text('Zu Album hinzufügen'), findsOneWidget);
      await tester.tap(find.text('Auswählen').last);
      await tester.pumpAndSettle();
      expect(find.text('1 ausgewählt'), findsOneWidget);
      check(tester);
    });

    testWidgets('the_months_are_asked_for_in_${language.name}', (tester) async {
      await open(tester, LibraryCapture.library);
      await tester.tap(find.byIcon(Icons.calendar_month_outlined));
      await tester.pumpAndSettle();
      expect(find.text('Zu einem Monat'), findsOneWidget);
      await tester.tap(find.text('2026').last);
      await tester.pumpAndSettle();
      expect(find.text('Juni 2026'), findsWidgets);
    });

    testWidgets('an_empty_library_is_in_${language.name}', (tester) async {
      await open(tester, LibraryCapture.empty);
      expect(find.text('Noch keine Fotos'), findsOneWidget);
      check(tester);
    });

    testWidgets('a_library_that_was_not_read_is_in_${language.name}', (
      tester,
    ) async {
      await open(tester, LibraryCapture.error);
      expect(find.text('Fotos ist gerade nicht verfügbar'), findsOneWidget);
      check(tester);
    });

    test('every_other_text_is_in_${language.name}', () {
      final says = GermanLibraryWords(formal: formal);
      final texts = [
        says.notOpened,
        says.notOpenedWhy,
        says.turnedOff,
        says.turnedOffMeaning,
        says.signInToView,
        says.signInAgain,
        says.monthGone,
        says.monthOffline,
        says.monthNotAccessible,
        says.monthNotLoaded('Juli 2026', says.monthOffline),
        says.next,
        says.previewClosed,
        says.tooMany(500, video: true),
        says.tooManyToShare,
        says.selected(500, limit: true),
        says.retryTile('4. Juli 2026'),
        for (final fault in LibraryFault.values) ...[
          says.problem(fault).title,
          says.problem(fault).detail,
        ],
        for (final filter in PhotosLibraryFilter.values) says.nothingIn(filter),
      ];
      for (final text in texts) {
        expect(text, isNot(matches(_english)));
        if (formal) expect(isInformalOrEnglish(text), isFalse, reason: text);
      }
    });
  }

  test('a_failure_keeps_its_reason_for_the_screen_to_word', () {
    final failure = photosLibraryFailure(
      const StubeProblem(
        type: 'urn:stube:problem:rate-limited',
        title: 'secret',
        status: 429,
      ),
      request: PhotosLibraryRequest.month,
    ) as PhotosLibraryShowStatus;
    final problem = (failure.status as PhotosLibraryRetryable).problem;
    expect((problem as LibraryProblem).fault, LibraryFault.busy);
    expect(problem.title, 'Too many requests');
  });
}

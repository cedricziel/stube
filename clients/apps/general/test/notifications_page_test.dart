import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/notifications/notifications_controller.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/notices.dart';

const _down = StubeProblem(
  type: 'urn:stube:problem:unavailable',
  title: "Couldn't load notifications",
  status: 503,
);

void main() {
  late FakeNotices notices;
  late NotificationsController controller;
  final opened = <Notice>[];

  setUp(() {
    notices = FakeNotices();
    controller = NotificationsController(notices);
    opened.clear();
  });

  tearDown(() => controller.dispose());

  Future<void> open(
    WidgetTester tester, {
    double textScale = 1,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: NotificationsPage(
          key: UniqueKey(),
          controller: controller,
          onOpen: (notice) async => opened.add(notice),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('opening_the_list_marks_nothing_read', (tester) async {
    notices
      ..items = [notice(2), notice(1, read: true)]
      ..unread = 1;
    await open(tester);
    expect(find.text('2 new photos'), findsOneWidget);
    expect(find.text('Hillside'), findsNWidgets(2));
    expect(
      find.bySemanticsLabel(
        RegExp(r'^Unread\. 2 new photos\. Hillside\. From Bea\. '),
      ),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel(RegExp(r'^1 new photos\. ')), findsOneWidget);
    expect(notices.read, isEmpty);
    expect(controller.unread.value, 1);

    await tester.tap(find.text('2 new photos'));
    expect(opened.map((n) => n.id), ['stube:core:notification:2']);
  });

  testWidgets('the_next_page_is_read_on_request', (tester) async {
    notices
      ..items = [notice(2)]
      ..next = [notice(1)];
    await open(tester);
    expect(find.text('1 new photos'), findsNothing);
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    expect(find.text('2 new photos'), findsOneWidget);
    expect(find.text('1 new photos'), findsOneWidget);
    expect(find.text('Show more'), findsNothing);
  });

  testWidgets('empty_and_offline', (tester) async {
    await open(tester);
    expect(find.text('No notifications'), findsOneWidget);

    notices.items = [notice(1, read: true)];
    await open(tester);
    notices.failure = _down;
    await open(tester);
    expect(find.text('1 new photos'), findsOneWidget);
    // The server refused: nothing here may say the phone is offline.
    expect(
      find.text("Couldn't refresh. This list may be out of date."),
      findsOneWidget,
    );
    expect(find.textContaining('Offline'), findsNothing);
    notices.failure = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.text('Retry'), findsNothing);
  });

  for (final (status, kept) in [(401, true), (403, false), (404, false)]) {
    testWidgets(
      'a_reload_answered_$status ${kept ? 'keeps' : 'removes'}_them',
      (tester) async {
        notices.items = [notice(1, read: true)];
        await open(tester);
        notices.failure = StubeProblem(
          type: 'urn:stube:problem:refused',
          title: 'Refused',
          status: status,
        );
        await open(tester);

        expect(find.text('1 new photos'), kept ? findsOneWidget : findsNothing);
        expect(controller.items, kept ? hasLength(1) : isNull);
      },
    );
  }

  testWidgets('a_failed_next_page_is_the_one_retried', (tester) async {
    notices
      ..items = [notice(2)]
      ..next = [notice(1)]
      ..nextFailure = _down;
    await open(tester);
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't load more notifications."), findsOneWidget);
    notices.nextFailure = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(notices.lists.last.cursor, 'more');
    expect(find.text('2 new photos'), findsOneWidget);
    expect(find.text('1 new photos'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
  });

  testWidgets('a_first_load_that_fails_offers_a_retry', (tester) async {
    notices.failure = _down;
    await open(tester);
    expect(find.text("Couldn't load notifications"), findsOneWidget);
    notices.failure = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.text('No notifications'), findsOneWidget);
  });

  testWidgets('large_text_does_not_overflow', (tester) async {
    notices.items = [notice(2), notice(1)];
    await open(tester, textScale: 2);
    expect(tester.takeException(), isNull);
    expect(find.text('2 new photos'), findsOneWidget);
  });

  Finder dismiss(int n) => find.byTooltip('Dismiss $n new photos, Hillside');

  testWidgets('dismiss_removes_the_row_and_its_count', (tester) async {
    notices
      ..items = [notice(2), notice(1)]
      ..unread = 2;
    await open(tester);
    await tester.tap(dismiss(2));
    await tester.pumpAndSettle();
    expect(notices.dismissed, ['stube:core:notification:2']);
    expect(find.text('2 new photos'), findsNothing);
    expect(find.text('1 new photos'), findsOneWidget);
    expect(controller.unread.value, 1);
    expect(opened, isEmpty);
  });

  testWidgets('a_notice_dismissed_elsewhere_just_leaves', (tester) async {
    notices.items = [notice(1)];
    await open(tester);
    notices
      ..items = []
      ..changeFailure = const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Not found',
        status: 404,
      );
    await tester.tap(dismiss(1));
    await tester.pumpAndSettle();
    expect(find.text('No notifications'), findsOneWidget);
  });

  testWidgets('a_failed_dismiss_keeps_the_row_and_says_so', (tester) async {
    notices
      ..items = [notice(1)]
      ..unread = 1
      ..changeFailure = _down;
    await open(tester);
    await tester.tap(dismiss(1));
    await tester.pumpAndSettle();
    expect(find.text('1 new photos'), findsOneWidget);
    expect(controller.unread.value, 1);
    expect(find.text("Couldn't dismiss the notification."), findsOneWidget);
  });

  testWidgets('dismissing_the_last_shown_keeps_the_rest_reachable', (
    tester,
  ) async {
    notices
      ..items = [notice(2)]
      ..next = [notice(1)];
    await open(tester);
    await tester.tap(dismiss(2));
    await tester.pumpAndSettle();
    expect(find.text('No notifications'), findsNothing);
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    expect(find.text('1 new photos'), findsOneWidget);
  });

  testWidgets('a_page_read_across_a_dismiss_does_not_bring_it_back', (
    tester,
  ) async {
    notices
      ..items = [notice(2), notice(1)]
      ..unread = 2;
    await open(tester);
    final gate = notices.listGate = Completer<void>();
    final loading = controller.load();
    await tester.tap(dismiss(2));
    await tester.pump();
    gate.complete();
    await loading;
    await tester.pumpAndSettle();
    expect(find.text('2 new photos'), findsNothing);
    expect(controller.unread.value, 1);
  });

  testWidgets('mark_all_clears_the_count', (tester) async {
    notices
      ..items = [notice(2), notice(1)]
      ..unread = 2;
    await open(tester);
    await tester.tap(find.text('Mark all read'));
    await tester.pumpAndSettle();
    expect(notices.allRead, 1);
    expect(controller.unread.value, 0);
    expect(find.bySemanticsLabel(RegExp(r'^Unread\. ')), findsNothing);
    expect(find.text('Mark all read'), findsNothing);
  });

  testWidgets('a_failed_mark_all_leaves_them_unread', (tester) async {
    notices
      ..items = [notice(1)]
      ..unread = 1
      ..changeFailure = _down;
    await open(tester);
    await tester.tap(find.text('Mark all read'));
    await tester.pumpAndSettle();
    expect(controller.unread.value, 1);
    expect(find.text("Couldn't mark them read."), findsOneWidget);
    expect(find.text('Mark all read'), findsOneWidget);
  });

  List<String?> said(WidgetTester tester) => [
    for (final text in tester.widgetList<Text>(find.byType(Text))) text.data,
  ];

  testWidgets('the_list_is_in_german', (tester) async {
    notices
      ..items = [notice(2), notice(1, read: true)]
      ..next = [notice(3)]
      ..nextFailure = _down
      ..unread = 1;
    await open(tester, textScale: 2, language: StubeLanguage.german);
    expect(tester.takeException(), isNull);
    expect(said(tester), [
      'Alle als gelesen markieren',
      // What happened is worded by the server, in English.
      '2 new photos',
      'Hillside',
      startsWith('Von Bea · 2. März'),
      '1 new photos',
      'Hillside',
      startsWith('Von Bea · 1. März'),
      'Mehr anzeigen',
      'Mitteilungen',
    ]);
    expect(find.byTooltip('Einstellungen für Mitteilungen'), findsOneWidget);
    expect(
      find.bySemanticsLabel(RegExp(r'^Ungelesen\. 2 new photos\. ')),
      findsOneWidget,
    );

    await tester.ensureVisible(find.text('Mehr anzeigen'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mehr anzeigen'));
    await tester.pumpAndSettle();
    expect(
      find.text('Weitere Mitteilungen konnten nicht geladen werden.'),
      findsOneWidget,
    );
    expect(find.text('Noch einmal versuchen'), findsOneWidget);
    notices.changeFailure = _down;
    final dismissed = find.byTooltip('Entfernen: 2 new photos, Hillside');
    await tester.scrollUntilVisible(
      dismissed,
      -100,
      scrollable: find.byType(Scrollable).last,
    );
    await tester.tap(dismissed);
    await tester.pumpAndSettle();
    expect(
      find.bySemanticsLabel(
        'Fehler: Die Mitteilung konnte nicht entfernt werden.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('an_empty_or_failed_list_is_in_german', (tester) async {
    await open(tester, language: StubeLanguage.germanFormal);
    expect(said(tester), ['Keine Mitteilungen', 'Mitteilungen']);

    controller = NotificationsController(notices..failure = _down);
    await open(tester, language: StubeLanguage.germanFormal);
    expect(said(tester), [
      'Die Mitteilungen konnten nicht geladen werden',
      'Noch einmal versuchen',
      'Mitteilungen',
    ]);
  });
}

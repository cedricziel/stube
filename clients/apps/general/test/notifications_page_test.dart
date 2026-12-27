import 'package:flutter_test/flutter_test.dart';
import 'package:general/notifications/notifications_controller.dart';
import 'package:general/notifications/notifications_page.dart';
import 'package:general/notifications/notifications_source.dart';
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

  Future<void> open(WidgetTester tester, {double textScale = 1}) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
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
}

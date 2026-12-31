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
  title: "Couldn't load notification settings",
  status: 503,
);

void main() {
  late FakeNotices notices;
  late NotificationsController controller;

  setUp(() {
    notices = FakeNotices();
    controller = NotificationsController(notices);
  });

  tearDown(() => controller.dispose());

  Future<void> show(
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
        home: NotificationsPage(controller: controller, onOpen: (_) async {}),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> openSettings(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Notification settings'));
    await tester.pumpAndSettle();
  }

  bool isOn(WidgetTester tester, String title) => tester
      .widget<SwitchListTile>(find.widgetWithText(SwitchListTile, title))
      .value;

  testWidgets('turning_a_category_off_patches_only_it', (tester) async {
    await show(tester);
    await openSettings(tester);
    await tester.tap(find.text('Photo albums'));
    await tester.pumpAndSettle();
    expect(notices.patched, [(id: 'photos-albums', inApp: false)]);
    expect(isOn(tester, 'Photo albums'), isFalse);
    expect(isOn(tester, 'Shared with you'), isTrue);
  });

  testWidgets('a_failed_switch_reverts', (tester) async {
    notices.changeFailure = _down;
    await show(tester);
    await openSettings(tester);
    await tester.tap(find.text('Photo albums'));
    await tester.pumpAndSettle();
    expect(isOn(tester, 'Photo albums'), isTrue);
    expect(find.text("Couldn't change that setting."), findsOneWidget);
  });

  testWidgets('switches_that_cannot_be_read_offer_a_retry', (tester) async {
    await show(tester);
    notices.failure = _down;
    await openSettings(tester);
    expect(find.text("Couldn't load notification settings"), findsOneWidget);
    notices.failure = null;
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.text('Photo albums'), findsOneWidget);
  });

  testWidgets('switches_fit_large_text', (tester) async {
    await show(tester, textScale: 2);
    await openSettings(tester);
    expect(tester.takeException(), isNull);
    expect(find.text('Shared with you'), findsOneWidget);
  });

  testWidgets('closing_the_list_closes_its_switches', (tester) async {
    final navigator = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: navigator,
        theme: StubeTheme.light(),
        home: const Text('tabs'),
      ),
    );
    final list = MaterialPageRoute<void>(
      builder: (_) =>
          NotificationsPage(controller: controller, onOpen: (_) async {}),
    );
    navigator.currentState!.push(list).ignore();
    await tester.pumpAndSettle();
    await openSettings(tester);
    // As on sign-out or a household switch.
    navigator.currentState!.removeRoute(list);
    await tester.pumpAndSettle();
    expect(find.text('tabs'), findsOneWidget);
    expect(find.text('Photo albums'), findsNothing);
  });

  testWidgets('a_switch_that_fails_after_going_back_still_says_so', (
    tester,
  ) async {
    await show(tester);
    await openSettings(tester);
    final gate = notices.patchGate = Completer<void>();
    notices.changeFailure = _down;
    await tester.tap(find.text('Photo albums'));
    await tester.pump();
    await tester.pageBack();
    await tester.pumpAndSettle();
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.text("Couldn't change that setting."), findsOneWidget);
  });

  testWidgets('a_switch_that_fails_after_sign_out_says_nothing', (
    tester,
  ) async {
    final navigator = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: navigator,
        theme: StubeTheme.light(),
        home: const Scaffold(),
      ),
    );
    final list = MaterialPageRoute<void>(
      builder: (_) =>
          NotificationsPage(controller: controller, onOpen: (_) async {}),
    );
    navigator.currentState!.push(list).ignore();
    await tester.pumpAndSettle();
    await openSettings(tester);
    final gate = notices.patchGate = Completer<void>();
    notices.changeFailure = _down;
    await tester.tap(find.text('Photo albums'));
    await tester.pump();
    // As on sign-out or a household switch: the list goes and its account's notices with it.
    navigator.currentState!.removeRoute(list);
    await tester.pumpAndSettle();
    controller.dispose();
    controller = NotificationsController(notices);
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.text("Couldn't change that setting."), findsNothing);
  });

  for (final (language, asked) in [
    (StubeLanguage.german, 'Worüber möchtest du informiert werden?'),
    (StubeLanguage.germanFormal, 'Worüber möchten Sie informiert werden?'),
  ]) {
    testWidgets('the_switches_are_in_${language.name}', (tester) async {
      notices.changeFailure = _down;
      await show(tester, textScale: 2, language: language);
      await tester.tap(find.byTooltip('Einstellungen für Mitteilungen'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.text('Einstellungen für Mitteilungen'), findsOneWidget);
      expect(find.text(asked), findsOneWidget);
      await tester.tap(find.text('Photo albums'));
      await tester.pumpAndSettle();
      expect(
        find.bySemanticsLabel(
          'Fehler: Die Einstellung konnte nicht geändert werden.',
        ),
        findsOneWidget,
      );
    });
  }
}

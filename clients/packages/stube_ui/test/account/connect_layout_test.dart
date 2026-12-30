import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// How the first screen is laid out: its structure, not what it says or does.
void main() {
  Future<void> pumpScreen(
    WidgetTester tester, {
    String? notice,
    String? intro,
    bool back = false,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ServerConnectScreen(
          registry: ServerRegistry.release(
            httpClient: MockClient((_) async => http.Response('', 404)),
            storage: InMemoryServerStorage(),
          ),
          signIn: (server, title, notice, useAnotherAddress) => SignInStep(
            server: server,
            title: title,
            notice: notice,
            onSignIn: () {},
            onUseAnotherAddress: useAnotherAddress,
          ),
          notice: notice,
          intro: intro ?? 'Enter the address of your Stube server.',
          onBack: back ? () {} : null,
        ),
      ),
    );
  }

  Finder connectButton() => find.widgetWithText(FilledButton, 'Connect');

  StubeTokens tokens(WidgetTester tester) =>
      Theme.of(tester.element(connectButton())).extension<StubeTokens>()!;

  /// A phone [width] by [height] dp whose keyboard covers [keyboard] dp of the bottom.
  void phone(
    WidgetTester tester, {
    double width = 320,
    double height = 640,
    double keyboard = 0,
    double textScale = 1,
  }) {
    tester.view.physicalSize = Size(width, height);
    tester.view.devicePixelRatio = 1;
    tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  testWidgets('intro_sentence_is_set_by_the_app', (tester) async {
    await pumpScreen(
      tester,
      intro: 'Enter the address. Your music stays on it.',
    );

    expect(
      find.text('Enter the address. Your music stays on it.'),
      findsOneWidget,
    );
    expect(find.textContaining('photos'), findsNothing);
  });

  testWidgets('connect_fits_320dp_at_2x_text', (tester) async {
    phone(tester, keyboard: 300, textScale: 2);
    await pumpScreen(
      tester,
      back: true,
      notice: 'You were signed out. Sign in again by finding your server.',
    );
    await tester.enterText(find.byType(TextField), 'home.example.org');
    await tester.pump();

    expect(tester.takeException(), isNull, reason: 'no overflow');
    final button = tester.getRect(connectButton());
    expect(button.left, greaterThanOrEqualTo(0));
    expect(button.right, lessThanOrEqualTo(320));
    expect(button.top, greaterThanOrEqualTo(0));
    expect(
      button.bottom,
      lessThanOrEqualTo(640 - 300),
      reason: 'Connect stays above the keyboard',
    );

    await tester.ensureVisible(find.byType(TextField));
    await tester.pump();
    final field = tester.getRect(find.byType(TextField));
    expect(field.bottom, lessThanOrEqualTo(button.top), reason: 'reachable');
    expect(tester.takeException(), isNull);
  });

  testWidgets('the_address_keeps_focus_as_the_keyboard_opens_at_2x', (
    tester,
  ) async {
    phone(tester, textScale: 2);
    await pumpScreen(tester, back: true);
    final field = find.byType(EditableText);
    await tester.ensureVisible(field);
    await tester.pumpAndSettle();
    await tester.tap(field);
    await tester.enterText(field, 'home.example.org');
    final state = tester.state<EditableTextState>(field);

    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await tester.pumpAndSettle();

    expect(tester.state<EditableTextState>(field), same(state));
    expect(state.widget.focusNode.hasFocus, isTrue);
    expect(tester.testTextInput.hasAnyClients, isTrue);
    expect(tester.getRect(field).bottom, lessThanOrEqualTo(640 - 300));
    expect(tester.takeException(), isNull);
  });

  testWidgets('connect_action_is_full_width_and_at_least_48dp', (tester) async {
    phone(tester);
    await pumpScreen(tester);
    final t = tokens(tester);

    final narrow = tester.getSize(connectButton());
    expect(narrow.width, 320 - 2 * t.space6, reason: 'as wide as the content');
    expect(narrow.height, greaterThanOrEqualTo(kMinInteractiveDimension));

    phone(tester, width: 900, height: 700);
    await tester.pump();
    final wide = tester.getSize(connectButton());
    expect(wide.width, t.breakpointCompact, reason: 'no wider than the column');
    expect(wide.height, greaterThanOrEqualTo(kMinInteractiveDimension));
  });

  testWidgets('connect_follows_the_field_on_a_tall_phone', (tester) async {
    phone(tester, width: 390, height: 844);
    await pumpScreen(tester);
    final t = tokens(tester);

    final field = tester.getRect(find.byType(TextField));
    expect(
      tester.getRect(connectButton()).top - field.bottom,
      lessThanOrEqualTo(t.space8),
      reason: 'the button is where the eyes are, not at the far edge',
    );
  });

  testWidgets('connect_stays_put_when_the_keyboard_opens_with_room', (
    tester,
  ) async {
    phone(tester, width: 390, height: 844);
    await pumpScreen(tester);
    final before = tester.getRect(connectButton());

    tester.view.viewInsets = const FakeViewPadding(bottom: 336);
    await tester.pumpAndSettle();

    expect(tester.getRect(connectButton()), before);
  });

  testWidgets('connect_stays_above_the_keyboard_on_a_small_phone_at_2x', (
    tester,
  ) async {
    phone(tester, height: 568, keyboard: 260, textScale: 2);
    await pumpScreen(tester);

    expect(
      tester.getRect(connectButton()).bottom,
      lessThanOrEqualTo(568 - 260),
    );
    expect(connectButton().hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  group('connect_heading_is_a_header_and_first_in_focus_order', () {
    /// The labels of the semantics tree in the order a screen reader moves through it.
    List<String> reading(WidgetTester tester) {
      final labels = <String>[];
      void walk(SemanticsNode node) {
        if (node.label.isNotEmpty) {
          labels.add(node.label);
        }
        for (final child in node.debugListChildrenInOrder(
          DebugSemanticsDumpOrder.traversalOrder,
        )) {
          walk(child);
        }
      }

      walk(
        tester
            .binding
            .renderViews
            .first
            .owner!
            .semanticsOwner!
            .rootSemanticsNode!,
      );
      return labels;
    }

    for (final back in [false, true]) {
      testWidgets('with_back_$back', (tester) async {
        final semantics = tester.ensureSemantics();
        phone(tester);
        await pumpScreen(tester, back: back);

        final heading = tester.getSemantics(find.text('Find your Stube'));
        expect(heading.getSemanticsData().flagsCollection.isHeader, isTrue);
        final order = reading(tester);
        final at = order.indexWhere((l) => l.contains('Find your Stube'));
        expect(at, isNonNegative);
        expect(
          order.indexWhere((l) => l.contains('Server address')),
          greaterThan(at),
          reason: 'the field comes after the heading',
        );
        expect(
          order.indexWhere((l) => l.contains('Connect')),
          greaterThan(at),
          reason: 'the action comes after the heading',
        );
        expect(
          order.take(at).where((l) => l != 'Back'),
          isEmpty,
          reason: 'only Back may come before the heading',
        );
        semantics.dispose();
      });
    }
  });
}

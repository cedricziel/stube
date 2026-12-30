import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

const _refused =
    'No Stube server answered at this address. Check the spelling and try again.';
const _notice = 'You were signed out. Sign in again by finding your server.';

/// The address field and the messages around it: how they look and what they tell a screen
/// reader, not what the screen decides.
void main() {
  late List<Uri> requests;
  late List<String> announcements;

  setUp(() {
    requests = [];
    announcements = [];
  });

  Future<void> pumpScreen(WidgetTester tester, {String? notice}) async {
    tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler<dynamic>(
      SystemChannels.accessibility,
      (message) async {
        final map = message as Map<Object?, Object?>;
        if (map['type'] == 'announce') {
          announcements.add((map['data']! as Map)['message']! as String);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
        SystemChannels.accessibility,
        null,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: ServerConnectScreen(
          registry: ServerRegistry.release(
            httpClient: MockClient((request) async {
              requests.add(request.url);
              return http.Response('', 404);
            }),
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
        ),
      ),
    );
  }

  /// Runs [body] with semantics on and releases them however it ends: the test framework checks
  /// for open handles before any tear-down runs.
  Future<void> withSemantics(
    WidgetTester tester,
    Future<void> Function() body,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      await body();
    } finally {
      handle.dispose();
    }
  }

  Finder field() => find.byType(TextField);
  Finder connectButton() => find.widgetWithText(FilledButton, 'Connect');
  Finder prefix() => find.text('https://');
  Finder icon(String name) => find.byWidgetPredicate(
    (w) => w is StubeIcon && w.name == name,
    description: 'the $name icon',
  );

  Future<void> enter(WidgetTester tester, String address) async {
    await tester.enterText(field(), address);
    await tester.pump();
  }

  Future<void> refuse(WidgetTester tester) async {
    await enter(tester, 'home.example.org');
    await tester.ensureVisible(connectButton());
    await tester.pump();
    await tester.tap(connectButton());
    await tester.pumpAndSettle();
  }

  SemanticsData fieldSemantics(WidgetTester tester) => tester
      .getSemantics(find.bySemanticsLabel('Server address'))
      .getSemanticsData();

  group('the https:// prefix', () {
    testWidgets('prefix_shows_for_a_bare_host', (tester) async {
      await pumpScreen(tester);
      await enter(tester, 'home.example.org');

      expect(prefix(), findsOneWidget);
    });

    testWidgets('prefix_hides_for_a_pasted_https_address', (tester) async {
      await pumpScreen(tester);
      await enter(tester, 'https://home.example.org');

      expect(prefix(), findsNothing, reason: 'never https://https://');
    });

    testWidgets('prefix_hides_for_an_http_debug_address', (tester) async {
      await pumpScreen(tester);
      await enter(tester, 'http://10.0.2.2:8080');

      expect(prefix(), findsNothing, reason: 'never claims https for http');
    });

    testWidgets('prefix_is_shown_but_not_sent', (tester) async {
      await pumpScreen(tester);
      await enter(tester, '  home.example.org  ');
      expect(prefix(), findsOneWidget);

      await tester.tap(connectButton());
      await tester.pumpAndSettle();

      expect(
        requests.first,
        Uri.parse('https://home.example.org/.well-known/stube'),
        reason: 'what was typed, trimmed, and nothing added by the prefix',
      );
    });

    testWidgets('field_value_and_semantics_are_exactly_what_was_typed', (
      tester,
    ) async {
      await withSemantics(tester, () async {
        await pumpScreen(tester);
        await enter(tester, 'home.example.org');
        expect(prefix(), findsOneWidget);

        expect(
          tester.widget<TextField>(field()).controller!.text,
          'home.example.org',
        );
        final data = fieldSemantics(tester);
        expect(data.value, 'home.example.org');
        expect(data.label, 'Server address');
        void walk(SemanticsNode node) {
          final said = [node.label, node.value, node.hint];
          expect(
            said.where((s) => s.contains('https://')),
            isEmpty,
            reason: 'the prefix is decoration, not part of any value',
          );
          node.visitChildren((child) {
            walk(child);
            return true;
          });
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
      });
    });
  });

  group('the messages', () {
    testWidgets('error_block_is_announced_once_and_names_the_field_invalid', (
      tester,
    ) async {
      await withSemantics(tester, () async {
        await pumpScreen(tester);
        expect(
          fieldSemantics(tester).validationResult,
          SemanticsValidationResult.none,
        );
        expect(icon('error'), findsNothing);

        await refuse(tester);

        expect(find.text(_refused), findsOneWidget);
        expect(
          icon('error'),
          findsOneWidget,
          reason: 'an icon, not colour alone',
        );
        expect(announcements, [_refused], reason: 'announced exactly once');
        final data = fieldSemantics(tester);
        expect(data.validationResult, SemanticsValidationResult.invalid);
        expect(data.hint, _refused, reason: 'the field carries the message');
        expect(
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .widget
              .focusNode
              .hasFocus,
          isTrue,
          reason: 'focus is back on the field',
        );

        await enter(tester, 'home.example.org2');
        expect(icon('error'), findsNothing, reason: 'typing clears it');
        expect(
          fieldSemantics(tester).validationResult,
          SemanticsValidationResult.none,
        );
      });
    });

    testWidgets('a_refusal_is_in_one_semantics_node_the_invalid_field', (
      tester,
    ) async {
      await withSemantics(tester, () async {
        await pumpScreen(tester, notice: _notice);

        await refuse(tester);

        final said = <SemanticsNode>[];
        final notices = <SemanticsNode>[];
        void walk(SemanticsNode node) {
          final text = [node.label, node.value, node.hint, node.tooltip];
          if (text.any((t) => t.contains(_refused))) {
            said.add(node);
          }
          if (text.any((t) => t.contains(_notice))) {
            notices.add(node);
          }
          node.visitChildren((child) {
            walk(child);
            return true;
          });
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
        expect(said, hasLength(1), reason: 'the refusal is read from one node');
        final data = said.single.getSemanticsData();
        expect(
          data.label,
          'Server address',
          reason: 'and that node is the field',
        );
        expect(data.hint, _refused);
        expect(data.validationResult, SemanticsValidationResult.invalid);
        expect(find.text(_refused), findsOneWidget, reason: 'still on screen');
        expect(announcements, [
          _refused,
        ], reason: 'one announcement, as before');
        expect(
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .widget
              .focusNode
              .hasFocus,
          isTrue,
          reason: 'focus is on the field',
        );
        expect(notices, hasLength(1), reason: 'the notice keeps its own node');
        expect(
          notices.single.getSemanticsData().flagsCollection.isLiveRegion,
          isTrue,
        );
      });
    });

    testWidgets('the_notice_has_the_same_block_and_stays_a_live_region', (
      tester,
    ) async {
      await withSemantics(tester, () async {
        await pumpScreen(tester, notice: _notice);

        expect(icon('info'), findsOneWidget);
        final node = tester.getSemantics(find.text(_notice));
        expect(node.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
      });
    });

    testWidgets('error_and_notice_fit_320dp_at_2x', (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await pumpScreen(tester, notice: _notice);
      await refuse(tester);

      expect(tester.takeException(), isNull, reason: 'no overflow');
      // In the narrower line under a boxed field, the message may carry a place
      // to break after its dot.
      final refused = find.byWidgetPredicate(
        (w) => w is Text && w.data?.replaceAll('\u200B', '') == _refused,
      );
      for (final shown in [refused, find.text(_notice)]) {
        await tester.ensureVisible(shown);
        await tester.pump();
        final rect = tester.getRect(shown);
        expect(rect.left, greaterThanOrEqualTo(0));
        expect(rect.right, lessThanOrEqualTo(320));
      }
      expect(
        tester.getSize(connectButton()).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
        reason: 'Connect still meets 48 dp with an error showing',
      );
      expect(tester.takeException(), isNull);
    });
  });
}

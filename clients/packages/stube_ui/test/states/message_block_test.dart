import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

const _said =
    "Couldn't reach the server. Check the address and your connection.";

void main() {
  Future<void> pumpBlock(
    WidgetTester tester,
    Widget block, {
    bool dark = false,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: dark ? StubeTheme.dark() : StubeTheme.light(),
      home: Scaffold(body: block),
    ),
  );

  Finder icon(String name) => find.byWidgetPredicate(
    (w) => w is StubeIcon && w.name == name,
    description: 'the $name icon',
  );

  for (final dark in [false, true]) {
    testWidgets('shows_an_icon_and_the_words_${dark ? 'dark' : 'light'}', (
      tester,
    ) async {
      await pumpBlock(
        tester,
        const Column(
          children: <Widget>[
            StubeMessageBlock.info(message: 'Heads up'),
            StubeMessageBlock.error(message: _said),
          ],
        ),
        dark: dark,
      );
      final scheme = Theme.of(tester.element(find.text(_said))).colorScheme;

      expect(icon('info'), findsOneWidget);
      expect(icon('error'), findsOneWidget);
      expect(
        tester.widget<Text>(find.text('Heads up')).style?.color,
        scheme.onSurfaceVariant,
      );
      expect(tester.widget<Text>(find.text(_said)).style?.color, scheme.error);
      expect(
        tester.widget<StubeIcon>(icon('error')).color,
        scheme.error,
        reason: 'the icon and the words agree',
      );
    });
  }

  testWidgets('fits_320dp_at_2x_text', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpBlock(
      tester,
      const StubeMessageBlock.error(message: '$_said $_said'),
    );

    expect(tester.takeException(), isNull, reason: 'no overflow');
    expect(
      tester.getRect(find.text('$_said $_said')).right,
      lessThanOrEqualTo(320),
    );
  });

  testWidgets('takes_no_semantics_decision_of_its_own', (tester) async {
    final handle = tester.ensureSemantics();
    try {
      await pumpBlock(tester, const StubeMessageBlock.error(message: _said));

      final nodes = <SemanticsNode>[];
      void walk(SemanticsNode node) {
        if (node.label.isNotEmpty) {
          nodes.add(node);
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
      expect(nodes.map((n) => n.label), [
        _said,
      ], reason: 'the words, and no icon label');
      final flags = nodes.single.getSemanticsData().flagsCollection;
      expect(flags.isLiveRegion, isFalse);
      expect(flags.isHeader, isFalse);

      await pumpBlock(
        tester,
        const ExcludeSemantics(child: StubeMessageBlock.error(message: _said)),
      );
      expect(find.text(_said), findsOneWidget, reason: 'still on screen');
      expect(
        find.bySemanticsLabel(_said),
        findsNothing,
        reason: 'the caller can silence it',
      );
    } finally {
      handle.dispose();
    }
  });
}

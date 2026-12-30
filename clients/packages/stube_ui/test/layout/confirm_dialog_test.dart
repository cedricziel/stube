import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  testWidgets('it_keeps_the_side_padding_and_the_body_weight_at_large_text', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final answers = <bool>[];

    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeConfirmDialog(
          title: 'Turn off backup?',
          body: const Text('Nothing new is backed up.'),
          confirmLabel: 'Turn off',
          onConfirm: () => answers.add(true),
          onCancel: () => answers.add(false),
        ),
      ),
    );

    final theme = StubeTheme.light();
    final card = tester.getRect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.byType(Material).first,
      ),
    );
    final words = find.text('Nothing new is backed up.');
    // At large text the card takes the phone's width, so a long word is not broken.
    expect(card.width, greaterThanOrEqualTo(280));
    expect(
      tester.getRect(words).left - card.left,
      greaterThanOrEqualTo(theme.extension<StubeTokens>()!.space6),
    );
    expect(
      DefaultTextStyle.of(tester.element(words)).style.fontWeight,
      theme.textTheme.bodyLarge!.fontWeight,
    );
    for (final label in ['Cancel', 'Turn off']) {
      await tester.ensureVisible(find.text(label));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label));
    }
    expect(answers, [false, true]);
    expect(tester.takeException(), isNull);
  });
}

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// An app whose messenger the test holds, as General does for the module bridge.
Future<ScaffoldMessengerState> pumpApp(WidgetTester tester) async {
  final key = GlobalKey<ScaffoldMessengerState>();
  await tester.pumpWidget(
    MaterialApp(
      scaffoldMessengerKey: key,
      theme: StubeTheme.light(),
      home: const Scaffold(body: Text('Files')),
    ),
  );
  return key.currentState!;
}

void main() {
  testWidgets('toast_shows_the_message_and_announces_the_kind', (tester) async {
    final semantics = tester.ensureSemantics();
    final messenger = await pumpApp(tester);

    showStubeToast(
      messenger,
      'report.pdf could not be opened.',
      kind: StubeToastKind.error,
      says: const EnglishTexts(),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(find.text('report.pdf could not be opened.'), findsOneWidget);
    // The kind is spoken, not left to the icon's color.
    expect(
      tester.getSemantics(find.bySemanticsLabel(RegExp('^Error: report'))),
      isSemantics(
        label: 'Error: report.pdf could not be opened.',
        isLiveRegion: true,
      ),
    );
    expect(find.byType(StubeIcon), findsOneWidget);
    semantics.dispose();
  });

  for (final language in [StubeLanguage.german, StubeLanguage.germanFormal]) {
    testWidgets('toast_announces_the_kind_in_${language.name}', (tester) async {
      final semantics = tester.ensureSemantics();
      final messenger = await pumpApp(tester);

      showStubeToast(
        messenger,
        'Das hat nicht geklappt.',
        kind: StubeToastKind.error,
        says: StubeTexts.inLanguage(language),
      );
      await tester.pumpAndSettle();

      expect(
        find.bySemanticsLabel('Fehler: Das hat nicht geklappt.'),
        findsOneWidget,
      );
      semantics.dispose();
    });
  }

  testWidgets('toast_can_be_dismissed', (tester) async {
    final messenger = await pumpApp(tester);
    showStubeToast(messenger, 'Link copied.', says: const EnglishTexts());
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    await tester.tap(find.byIcon(Icons.close));
    await tester.pumpAndSettle();

    expect(find.text('Link copied.'), findsNothing);
  });

  testWidgets('a_newer_toast_replaces_the_one_shown', (tester) async {
    final messenger = await pumpApp(tester);

    showStubeToast(messenger, 'first', says: const EnglishTexts());
    await tester.pump();
    showStubeToast(
      messenger,
      'second',
      kind: StubeToastKind.success,
      says: const EnglishTexts(),
    );
    await tester.pumpAndSettle(const Duration(milliseconds: 100));

    expect(find.text('first'), findsNothing);
    expect(find.text('second'), findsOneWidget);
  });

  testWidgets('an_error_stays_longer_than_other_toasts', (tester) async {
    final messenger = await pumpApp(tester);

    // The timer starts once the toast has slid in.
    showStubeToast(
      messenger,
      'Done',
      kind: StubeToastKind.success,
      says: const EnglishTexts(),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expect(find.text('Done'), findsNothing);

    showStubeToast(
      messenger,
      'Failed',
      kind: StubeToastKind.error,
      says: const EnglishTexts(),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump(const Duration(seconds: 5));
    expect(find.text('Failed'), findsOneWidget);
    await tester.pump(const Duration(seconds: 4));
    await tester.pumpAndSettle();
    expect(find.text('Failed'), findsNothing);
  });

  testWidgets('a_toast_with_an_action_runs_it_and_still_leaves', (
    tester,
  ) async {
    final messenger = await pumpApp(tester);
    var undone = 0;
    void show() => showStubeToast(
      messenger,
      'Cover changed',
      action: (label: 'Undo', onPressed: () => undone++),
      says: const EnglishTexts(),
    );

    show();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(undone, 1);

    // An action must not keep the notice for good.
    show();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pump(const Duration(seconds: 9));
    await tester.pumpAndSettle();
    expect(find.text('Cover changed'), findsNothing);
  });
}

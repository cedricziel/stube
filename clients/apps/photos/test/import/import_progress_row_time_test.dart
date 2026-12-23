import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

void main() {
  final now = DateTime(2026, 12, 23, 15, 30);
  final time = find.byKey(const ValueKey('import-time'));

  Future<void> show(
    WidgetTester tester,
    ImportProgress? p, {
    bool hour24 = false,
  }) async {
    final source = ScriptedSource(p);
    addTearDown(source.close);
    await tester.pumpWidget(
      MediaQuery(
        data: MediaQueryData(alwaysUse24HourFormat: hour24),
        child: MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: ImportProgressRow(
              source: source,
              batchId: 'b1',
              now: () => now,
            ),
          ),
        ),
      ),
    );
  }

  testWidgets('a_running_share_says_when_it_was_shared', (tester) async {
    await show(
      tester,
      at(
        ImportPhase.sending,
        createdAt: now.subtract(const Duration(minutes: 3)),
      ),
    );
    expect(find.text('Shared 3 min ago'), findsOneWidget);
    expect(time, findsOneWidget);
  });

  testWidgets(
    'a_finished_share_says_the_day_and_the_time_in_the_phone_s_format',
    (tester) async {
      final yesterday = DateTime(2026, 12, 22, 14, 5);
      await show(
        tester,
        at(ImportPhase.done, settled: 3, createdAt: yesterday),
      );
      expect(find.text('Shared yesterday at 2:05 PM'), findsOneWidget);
      await show(
        tester,
        at(ImportPhase.done, settled: 3, createdAt: yesterday),
        hour24: true,
      );
      await tester.pump();
      expect(find.text('Shared yesterday at 14:05'), findsOneWidget);
    },
  );

  testWidgets('a_reading_without_a_time_shows_none', (tester) async {
    await show(tester, at(ImportPhase.sending));
    expect(time, findsNothing);
  });
}

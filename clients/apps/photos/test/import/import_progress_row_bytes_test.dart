// The bar of a share follows its bytes (design A16): one large file moves it
// while it uploads, the line under it still counts files, and a share with no
// sizes keeps the bar of its files.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

Future<ScriptedSource> mount(
  WidgetTester tester,
  ImportProgress reading,
) async {
  final source = ScriptedSource(reading);
  addTearDown(source.close);
  await tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: Scaffold(
        body: ImportProgressRow(source: source, batchId: 'b1'),
      ),
    ),
  );
  return source;
}

StubeProgressRow row(WidgetTester tester) =>
    tester.widget<StubeProgressRow>(find.byType(StubeProgressRow));

void main() {
  testWidgets('the bar and the percentage come from the bytes, the counts '
      'line from the files', (tester) async {
    await mount(
      tester,
      at(ImportPhase.sending, total: 1, bytesDone: 50, bytesTotal: 200),
    );

    expect(row(tester).percentage, '25%');
    expect(find.text('0 of 1 added'), findsOneWidget);
  });

  testWidgets('a share with no sizes keeps the bar of its files', (
    tester,
  ) async {
    await mount(tester, at(ImportPhase.sending, total: 4, settled: 1));

    expect(row(tester).percentage, '25%');
  });

  testWidgets('a new byte reading moves the bar', (tester) async {
    final source = await mount(
      tester,
      at(ImportPhase.sending, total: 1, bytesDone: 0, bytesTotal: 100),
    );

    source.changes.add(
      at(ImportPhase.sending, total: 1, bytesDone: 60, bytesTotal: 100),
    );
    await tester.pump();

    expect(row(tester).percentage, '60%');
  });
}

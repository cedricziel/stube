import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

void main() {
  testWidgets('tray_lists_rows_and_hides_when_empty', (tester) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      app(
        const Scaffold(
          body: Column(
            children: <Widget>[
              Expanded(child: Text('Screen')),
              StubeProgressTray(
                label: 'Tasks in progress',
                rows: <Widget>[
                  StubeProgressRow(
                    label: 'Uploading 2 files',
                    done: 1,
                    total: 4,
                  ),
                  StubeProgressRow(label: 'Indexing', done: 0, total: null),
                ],
              ),
            ],
          ),
        ),
      ),
    );

    expect(find.text('Uploading 2 files'), findsOneWidget);
    expect(find.text('25%'), findsOneWidget);
    expect(find.text('Indexing'), findsOneWidget);
    // One group a screen reader can name, with each row still its own node.
    expect(
      tester.getSemantics(
        find
            .descendant(
              of: find.byType(StubeProgressTray),
              matching: find.byType(Column),
            )
            .first,
      ),
      isSemantics(label: 'Tasks in progress'),
    );
    expect(
      tester.getSemantics(find.text('Uploading 2 files')),
      isSemantics(label: 'Uploading 2 files', value: '25%'),
    );
    expect(
      tester.getSemantics(find.text('Indexing')),
      isSemantics(label: 'Indexing'),
    );

    await tester.pumpWidget(
      app(
        const Scaffold(
          body: StubeProgressTray(label: 'Tasks in progress', rows: <Widget>[]),
        ),
      ),
    );

    expect(find.byType(StubeProgressRow), findsNothing);
    expect(tester.getSize(find.byType(StubeProgressTray)), Size.zero);
    semantics.dispose();
  });
}
